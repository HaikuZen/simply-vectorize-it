// Modifiche alla segmentazione, come funzioni pure: ognuna restituisce un nuovo
// stato, così annullare vuol dire tornare a quello precedente.
import type { Edits, Parts } from "./protocol.ts";

export const NONE: Edits = { palette: null, regions: new Map() };

/** Colore RGBA in un solo numero; i colori invisibili sono tutti zero. */
export type Color = number;

/** Ciò su cui agisce una modifica. */
export type Selection =
  /** Le forme disegnate che contengono queste regioni di partenza, una a testa. */
  | { kind: "shapes"; regions: number[] }
  /** Tutte le regioni che hanno il colore di questo indice della palette. */
  | { kind: "color"; index: number };

export interface Swatch {
  color: Color;
  /** Primo indice della palette con questo colore, tra quelli in uso. */
  index: number;
  /** Pixel coperti. */
  area: number;
}

/** Colori e regioni di partenza insieme alle modifiche. */
export class Sheet {
  readonly parts: Parts;
  readonly edits: Edits;
  readonly #palette: Uint8Array<ArrayBuffer>;

  constructor(parts: Parts, edits: Edits) {
    this.parts = parts;
    this.edits = edits;
    this.#palette = edits.palette ?? parts.palette;
  }

  /** Indice nella palette del colore attuale di una regione. */
  indexOf(region: number): number {
    return this.edits.regions.get(region) ?? this.parts.colors[region] ?? 0;
  }

  color(index: number): Color {
    const [r = 0, g = 0, b = 0, a = 0] = this.#palette.subarray(index * 4, index * 4 + 4);
    return a === 0 ? 0 : ((r << 24) | (g << 16) | (b << 8) | a) >>> 0;
  }

  /** Colori in uso, dal più esteso. `areas` è quella delle regioni di partenza. */
  swatches(areas: Uint32Array): Swatch[] {
    const found = new Map<Color, Swatch>();
    for (let region = 1; region < areas.length; region++) {
      const index = this.indexOf(region);
      const color = this.color(index);
      const swatch = found.get(color) ?? { color, index, area: 0 };
      swatch.index = Math.min(swatch.index, index);
      swatch.area += areas[region]!;
      found.set(color, swatch);
    }
    return [...found.values()].sort((a, b) => b.area - a.area || a.index - b.index);
  }

  /** Per ogni regione di partenza, 1 se fa parte della selezione. */
  members(selection: Selection, groups: Uint32Array): Uint8Array {
    const out = new Uint8Array(this.parts.colors.length);
    const { kind } = selection;
    const color = kind === "color" ? this.color(selection.index) : 0;
    const chosen = new Set(kind === "shapes" ? selection.regions.map((r) => groups[r]) : []);
    for (let region = 1; region < out.length; region++) {
      const inside =
        kind === "color"
          ? this.color(this.indexOf(region)) === color
          : chosen.has(groups[region]);
      out[region] = Number(inside);
    }
    return out;
  }

  /**
   * Unisce la selezione alla forma che contiene `target`. Se si toccano e la
   * destinazione è una sfumatura fatta di più colori, diventa tutta di uno.
   */
  join(members: Uint8Array, target: number, groups: Uint32Array, width: number): Edits {
    const into = this.members({ kind: "shapes", regions: [target] }, groups);
    const both = touching(this.parts.labels, width, members, into)
      ? members.map((inside, region) => inside | into[region]!)
      : members;
    return this.paint(both, this.indexOf(target));
  }

  /** Dà alle regioni indicate il colore di un indice della palette. */
  paint(members: Uint8Array, index: number): Edits {
    const regions = new Map(this.edits.regions);
    members.forEach((inside, region) => {
      if (!inside) return;
      if (this.parts.colors[region] === index) regions.delete(region);
      else regions.set(region, index);
    });
    return { ...this.edits, regions };
  }

  /** Cambia un colore ovunque; i colori resi uguali diventano uno solo. */
  recolor(from: Color, to: Color): Edits {
    const palette = this.#palette.slice();
    for (let index = 0; index * 4 < palette.length; index++) {
      if (this.color(index) !== from) continue;
      palette.set([to >>> 24, (to >>> 16) & 255, (to >>> 8) & 255, to & 255], index * 4);
    }
    return { ...this.edits, palette };
  }
}

/** Una regione del primo insieme ha un lato in comune con una del secondo. */
function touching(
  labels: Uint32Array,
  width: number,
  a: Uint8Array,
  b: Uint8Array,
): boolean {
  const meet = (i: number, j: number) => {
    const [p, q] = [labels[i]!, labels[j]!];
    return p !== q && ((a[p]! && b[q]!) || (a[q]! && b[p]!));
  };
  return labels.some((_, i) => (i % width > 0 && meet(i, i - 1)) || (i >= width && meet(i, i - width)));
}

/**
 * Forme che coprono almeno un pixel del cerchio, una regione di partenza a
 * testa, dalla più presente. Misure in pixel dell'immagine.
 */
export function nearby(
  labels: Uint32Array,
  groups: Uint32Array,
  { width, height }: { width: number; height: number },
  x: number,
  y: number,
  radius: number,
): number[] {
  const found = new Map<number, { region: number; pixels: number }>();
  const last = { x: Math.min(x + radius, width - 1), y: Math.min(y + radius, height - 1) };
  for (let row = Math.max(Math.floor(y - radius), 0); row <= last.y; row++) {
    for (let column = Math.max(Math.floor(x - radius), 0); column <= last.x; column++) {
      if (Math.hypot(column + 0.5 - x, row + 0.5 - y) > radius) continue;
      const region = labels[row * width + column]!;
      const shape = found.get(groups[region]!);
      if (shape) shape.pixels++;
      else found.set(groups[region]!, { region, pixels: 1 });
    }
  }
  return [...found.values()]
    .sort((a, b) => b.pixels - a.pixels || a.region - b.region)
    .map(({ region }) => region);
}

/** Aggiunge una forma alla scelta, o la toglie se c'è già. */
export function toggle(regions: number[], region: number, groups: Uint32Array): number[] {
  const others = regions.filter((other) => groups[other] !== groups[region]);
  return others.length < regions.length ? others : [...regions, region];
}

/** Pixel di ogni forma disegnata, all'indice del suo gruppo. */
export function extents(areas: Uint32Array, groups: Uint32Array): Map<number, number> {
  const out = new Map<number, number>();
  groups.forEach((group, region) => out.set(group, (out.get(group) ?? 0) + areas[region]!));
  return out;
}

/** Pixel di ogni regione di partenza. */
export function areas({ labels, colors }: Parts): Uint32Array<ArrayBuffer> {
  const out = new Uint32Array(colors.length);
  for (const label of labels) out[label]!++;
  return out;
}

export const opaque = (color: Color) => (color & 255) === 255;

/** `#rrggbb`, senza la trasparenza. */
export const hex = (color: Color) => `#${(color >>> 8).toString(16).padStart(6, "0")}`;

/** Colore scelto dall'utente, con l'opacità di prima se era visibile. */
export function parse(value: string, before: Color): Color {
  return ((Number.parseInt(value.slice(1), 16) << 8) | (before & 255 || 255)) >>> 0;
}

/** Cronologia lineare: una modifica cancella quelle annullate. */
export class History<T> {
  #states: T[];
  #at = 0;

  constructor(first: T) {
    this.#states = [first];
  }

  get now(): T {
    return this.#states[this.#at]!;
  }

  get canUndo(): boolean {
    return this.#at > 0;
  }

  get canRedo(): boolean {
    return this.#at < this.#states.length - 1;
  }

  push(state: T): void {
    this.#states.splice(++this.#at, Infinity, state);
  }

  undo(): void {
    if (this.canUndo) this.#at--;
  }

  redo(): void {
    if (this.canRedo) this.#at++;
  }
}
