// Pannello delle modifiche: colori, selezione, unione e cronologia.
import {
  areas,
  type Color,
  extents,
  hex,
  History,
  nearby,
  NONE,
  opaque,
  parse,
  type Selection,
  Sheet,
  type Swatch,
  toggle,
} from "./edits.ts";
import type { Converted, Edits, Parts } from "./protocol.ts";
import type { Size } from "./view.ts";

/** Ciò che non è selezionato, e il contorno della selezione, in ABGR. */
const VEIL = 0xd0808080;
const OUTLINE = 0xff1e4fe8;

/** Raggio di un polpastrello, in pixel dello schermo. */
const FINGER = 20;
/** Area sullo schermo sotto la quale una forma non si può mirare con un dito. */
const AIMABLE = 24 ** 2;

/** Punto toccato, in pixel dell'immagine. */
export interface Touch {
  x: number;
  y: number;
  /** Pixel dello schermo per pixel dell'immagine. */
  scale: number;
  finger: boolean;
}

interface Hooks {
  /** Le modifiche sono cambiate: serve un nuovo disegno. */
  changed(): void;
  /** La selezione è cambiata: `veil` va messo sopra il risultato. */
  selected(veil: HTMLCanvasElement | undefined): void;
}

const element = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
const panel = element("editor");
const hint = element("hint");
const list = element("swatches");
const actions = element("selection");
const picker = element<HTMLInputElement>("pick-color");
const button = (id: string) => element<HTMLButtonElement>(id);

const describe = (color: Color) =>
  color === 0
    ? "trasparente"
    : hex(color) + (opaque(color) ? "" : `, opacità ${Math.round((color & 255) / 2.55)}%`);

export class Editor {
  #hooks: Hooks;
  #history = new History<Edits>(NONE);
  #parts: Parts | undefined;
  #areas = new Uint32Array();
  /** Gruppi dell'ultimo disegno, e le modifiche a cui corrispondono. */
  #drawn: { groups: Uint32Array; edits: Edits } | undefined;
  #image: Size = { width: 0, height: 0 };
  /** Dimensione delle etichette, a volte doppia di quella dell'immagine. */
  #size: Size = this.#image;
  #selection: Selection | undefined;
  /** Si attende la destinazione dell'unione. */
  #merging = false;
  /** Ogni tocco aggiunge o toglie una forma. */
  #adding = false;
  /** Forme attorno all'ultimo tocco, quella scelta, e la scelta di prima. */
  #near: { regions: number[]; at: number; before: number[] } | undefined;

  constructor(hooks: Hooks) {
    this.#hooks = hooks;
    button("undo").addEventListener("click", () => this.#travel("undo"));
    button("redo").addEventListener("click", () => this.#travel("redo"));
    button("discard").addEventListener("click", () => this.#apply(NONE));
    button("merge").addEventListener("click", () => {
      this.#merging = !this.#merging;
      this.#adding = false;
      this.#render();
    });
    button("add").addEventListener("click", () => {
      this.#adding = !this.#adding;
      this.#render();
    });
    button("next").addEventListener("click", () => this.#next());
    button("together").addEventListener("click", () => this.#mergeTogether());
    button("clear").addEventListener("click", () => this.#recolor(0));
    button("deselect").addEventListener("click", () => this.#select(undefined));
    button("whole").addEventListener("click", () => {
      const index = this.#index();
      if (index !== undefined) this.#select({ kind: "color", index });
    });
    // `input` arriverebbe a ogni movimento nel selettore di colore.
    picker.addEventListener("change", () => {
      const index = this.#index();
      if (index !== undefined) this.#recolor(parse(picker.value, this.#sheet!.color(index)));
    });
    window.addEventListener("keydown", (event) => {
      // Mentre si ritaglia il pannello è fermo.
      if (panel.hidden || panel.closest("[inert]") || event.altKey) return;
      const key = event.key.toLowerCase();
      if (event.ctrlKey || event.metaKey) {
        if (key !== "z" && key !== "y") return;
        event.preventDefault();
        this.#travel(key === "y" || event.shiftKey ? "redo" : "undo");
      } else if (key === "escape" && (this.#merging || this.#adding)) {
        this.#merging = false;
        this.#adding = false;
        this.#render();
      } else if (key === "escape") {
        this.#select(undefined);
      }
    });
  }

  get edits(): Edits {
    return this.#history.now;
  }

  get edited(): boolean {
    return this.edits.palette !== null || this.edits.regions.size > 0;
  }

  /** La segmentazione sta per cambiare: selezione e cronologia non valgono più. */
  reset(size: Size): void {
    this.#history = new History(NONE);
    this.#image = size;
    this.#size = size;
    this.#drawn = undefined;
    this.#merging = false;
    this.#select(undefined);
  }

  /** Il risultato non è più mostrato. */
  forget(): void {
    this.#drawn = undefined;
    this.#render();
  }

  update({ parts, groups }: Converted, edits: Edits): void {
    if (parts) {
      this.#parts = parts;
      const { width, height } = this.#image;
      this.#size = { width: width * parts.scale, height: height * parts.scale };
      this.#areas = areas(parts);
    }
    this.#drawn = { groups, edits };
    this.#render();
    this.#veil();
  }

  /** Tocco sull'immagine. */
  pick(touch: Touch): void {
    const { width, height } = this.#size;
    const { finger } = touch;
    // Dai pixel dell'immagine a quelli delle etichette.
    const side = this.#parts?.scale ?? 1;
    const [x, y, scale] = [touch.x * side, touch.y * side, touch.scale / side];
    const inside = x >= 0 && y >= 0 && x < width && y < height;
    if (!this.#ready) return;
    if (!inside) {
      if (!this.#merging && !this.#adding) this.#select(undefined);
      return;
    }
    const { labels } = this.#parts!;
    const { groups } = this.#drawn!;
    const exact = labels[Math.floor(y) * width + Math.floor(x)]!;
    const around = nearby(labels, groups, this.#size, x, y, FINGER / scale);
    const region = finger ? this.#aim(exact, around, scale) : exact;
    if (this.#merging) {
      this.#mergeInto(this.#sheet!.indexOf(region), region);
      return;
    }
    const before = this.#adding ? this.#shapes : [];
    this.#choose(before, region);
    // Subito dopo viene quella che stava proprio sotto il dito.
    const near = [region, exact, ...around];
    const first = (r: number, i: number) => near.findIndex((s) => groups[s] === groups[r]) === i;
    this.#near = { regions: near.filter(first), at: 0, before };
    this.#render();
  }

  /**
   * Forma che un dito voleva toccare: quella sotto il centro se è abbastanza
   * grande, altrimenti la più presente tra quelle che lo sono.
   */
  #aim(exact: number, around: number[], scale: number): number {
    const { groups } = this.#drawn!;
    const sizes = extents(this.#areas, groups);
    const aimable = (region: number) => sizes.get(groups[region]!)! * scale ** 2 >= AIMABLE;
    // Ciò che si unisce non può essere la propria destinazione.
    const members = this.#merging ? this.#members() : undefined;
    const free = around.filter((region) => !members?.[region]);
    if (aimable(exact) && !members?.[exact]) return exact;
    return free.find(aimable) ?? free[0] ?? exact;
  }

  /** Sostituisce la forma appena toccata con un'altra lì attorno. */
  #next(): void {
    const near = this.#near;
    if (!near || !this.#ready) return;
    near.at = (near.at + 1) % near.regions.length;
    this.#choose(near.before, near.regions[near.at]!);
    this.#near = near;
    this.#render();
  }

  #choose(before: number[], region: number): void {
    const regions = toggle(before, region, this.#drawn!.groups);
    const adding = this.#adding;
    this.#select(regions.length > 0 ? { kind: "shapes", regions } : undefined);
    // Togliendo l'ultima forma si continua comunque ad aggiungere.
    this.#adding = adding;
  }

  /** Regioni scelte, una per forma: un'unione ne può riunire più d'una. */
  get #shapes(): number[] {
    if (this.#selection?.kind !== "shapes") return [];
    const seen = new Set<number>();
    const { regions } = this.#selection;
    const groups = this.#drawn?.groups;
    return groups
      ? regions.filter((r) => !seen.has(groups[r]!) && seen.add(groups[r]!))
      : regions;
  }

  /** Il disegno mostrato corrisponde alle modifiche attuali. */
  get #ready(): boolean {
    return this.#parts !== undefined && this.#drawn?.edits === this.edits;
  }

  get #sheet(): Sheet | undefined {
    return this.#parts && new Sheet(this.#parts, this.edits);
  }

  /** Indice nella palette del colore selezionato, se è uno solo. */
  #index(): number | undefined {
    const selection = this.#selection;
    if (!selection) return undefined;
    if (selection.kind === "color") return selection.index;
    const [first, ...others] = this.#shapes;
    return others.length > 0 ? undefined : this.#sheet?.indexOf(first!);
  }

  #select(selection: Selection | undefined): void {
    this.#selection = selection;
    this.#merging &&= selection !== undefined;
    this.#adding = false;
    this.#near = undefined;
    this.#render();
    this.#veil();
  }

  /** `region` manca se la destinazione è un colore del pannello. */
  #mergeInto(target: number, region?: number): void {
    const sheet = this.#sheet;
    const selection = this.#selection;
    if (!sheet || !selection || !this.#ready) return;
    const from =
      selection.kind === "color" ? [selection.index] : this.#shapes.map((r) => sheet.indexOf(r));
    // La destinazione è ciò che è già selezionato: si aspetta un'altra scelta.
    if (from.every((index) => sheet.color(index) === sheet.color(target))) {
      hint.textContent = "Ha già quel colore: scegline un altro.";
      return;
    }
    this.#merging = false;
    if (selection.kind === "color") {
      this.#recolor(sheet.color(target));
    } else {
      const { groups } = this.#drawn!;
      const members = sheet.members(selection, groups);
      this.#apply(
        region === undefined
          ? sheet.paint(members, target)
          : sheet.join(members, region, groups, this.#size.width),
      );
    }
  }

  /** Unisce le forme scelte, con il colore della più estesa. */
  #mergeTogether(): void {
    const sheet = this.#sheet;
    const members = this.#members();
    if (!sheet || !members || !this.#ready) return;
    const { groups } = this.#drawn!;
    const sizes = extents(this.#areas, groups);
    const size = (region: number) => sizes.get(groups[region]!)!;
    const largest = this.#shapes.reduce((a, b) => (size(b) > size(a) ? b : a));
    this.#adding = false;
    this.#apply(sheet.paint(members, sheet.indexOf(largest)));
  }

  #recolor(to: Color): void {
    const sheet = this.#sheet;
    const index = this.#index();
    if (!sheet || index === undefined || !this.#ready || sheet.color(index) === to) return;
    this.#apply(sheet.recolor(sheet.color(index), to));
  }

  #apply(edits: Edits): void {
    this.#history.push(edits);
    this.#near = undefined;
    this.#render();
    this.#hooks.changed();
  }

  #travel(way: "undo" | "redo"): void {
    const before = this.edits;
    this.#history[way]();
    if (this.edits === before) return;
    this.#merging = false;
    this.#near = undefined;
    this.#render();
    this.#hooks.changed();
  }

  #render(): void {
    const sheet = this.#sheet;
    const swatches = sheet?.swatches(this.#areas) ?? [];
    const index = this.#index();
    const color = index === undefined ? undefined : sheet?.color(index);
    const selection = this.#selection;
    const ready = this.#ready;

    const total = this.#size.width * this.#size.height;
    // Si aggiornano i pulsanti che ci sono, per non perdere il fuoco.
    while (list.children.length > swatches.length) list.lastElementChild!.remove();
    swatches.forEach((swatch, i) => this.#swatch(i, swatch, swatch.color === color, total));

    button("undo").disabled = !this.#history.canUndo;
    button("redo").disabled = !this.#history.canRedo;
    button("discard").hidden = !this.edited;
    actions.hidden = selection === undefined && !this.#adding;
    if (!actions.hidden) {
      const whole = selection?.kind === "color";
      const count = this.#shapes.length;
      const many = count !== 1 && !whole;
      element("selected").textContent = many
        ? count === 0
          ? "Nessuna forma"
          : `${count} forme, ${this.#extent()} px`
        : (whole ? "Colore " : "Forma ") +
          describe(color ?? 0) +
          (whole ? "" : `, ${this.#extent()} px`);
      if (color) picker.value = hex(color);
      element("color-field").hidden = !whole;
      button("clear").hidden = !whole || color === 0;
      button("whole").hidden = whole || many;
      button("add").hidden = whole;
      button("add").textContent = this.#adding ? "Fine aggiunta" : "Aggiungi";
      button("add").setAttribute("aria-pressed", String(this.#adding));
      button("together").hidden = count < 2;
      const near = this.#near;
      button("next").hidden = !near || near.regions.length < 2 || this.#merging;
      if (near) button("next").textContent = `Altra forma vicina (${near.at + 1}/${near.regions.length})`;
      for (const control of [picker, ...["clear", "merge", "together", "next"].map(button)]) {
        control.disabled = !ready;
      }
      button("merge").hidden = many && count === 0;
      button("merge").textContent = this.#merging ? "Annulla unione" : "Unisci a…";
      button("merge").setAttribute("aria-pressed", String(this.#merging));
    }
    document.body.classList.toggle("merging", this.#merging);
    hint.textContent = this.#merging
      ? "Scegli la forma o il colore di destinazione. Forme che non si toccano prendono solo lo stesso colore."
      : this.#adding
        ? "Tocca altre forme per aggiungerle, o quelle scelte per toglierle."
        : "Tocca una forma nell’immagine o un colore del pannello.";
  }

  #swatch(i: number, { color, index, area }: Swatch, selected: boolean, total: number): void {
    let item = list.children[i] as HTMLButtonElement | undefined;
    if (!item) {
      item = document.createElement("button");
      item.type = "button";
      item.className = "swatch";
      list.append(item);
    }
    const share = (area / total) * 100;
    const label = `${describe(color)}, ${share < 0.1 ? "meno dello 0,1" : share.toLocaleString("it", { maximumFractionDigits: 1 })}%`;
    item.title = label;
    item.setAttribute("aria-label", label);
    item.setAttribute("aria-pressed", String(selected));
    item.style.setProperty("--swatch", color === 0 ? "transparent" : hex(color) + alpha(color));
    item.onclick = () => {
      if (this.#merging) this.#mergeInto(index);
      else this.#select({ kind: "color", index });
    };
  }

  /** Pixel della forma selezionata. */
  #extent(): string {
    const members = this.#members();
    const count = members?.reduce((sum, inside, i) => sum + inside * this.#areas[i]!, 0) ?? 0;
    return count.toLocaleString("it");
  }

  #members(): Uint8Array | undefined {
    if (!this.#selection || !this.#drawn) return undefined;
    return this.#sheet?.members(this.#selection, this.#drawn.groups);
  }

  /** Copre tutto tranne la selezione, che resta con i suoi colori. */
  #veil(): void {
    const members = this.#members();
    if (!members) {
      this.#hooks.selected(undefined);
      return;
    }
    const { width, height } = this.#size;
    const { labels } = this.#parts!;
    const pixels = new Uint32Array(width * height);
    const inside = (i: number) => members[labels[i]!] === 1;
    for (let i = 0, y = 0; y < height; y++) {
      for (let x = 0; x < width; x++, i++) {
        if (inside(i)) continue;
        const near =
          (x > 0 && inside(i - 1)) ||
          (x < width - 1 && inside(i + 1)) ||
          (y > 0 && inside(i - width)) ||
          (y < height - 1 && inside(i + width));
        pixels[i] = near ? OUTLINE : VEIL;
      }
    }
    const canvas = document.createElement("canvas");
    canvas.width = width;
    canvas.height = height;
    canvas.className = "veil";
    const data = new ImageData(new Uint8ClampedArray(pixels.buffer), width, height);
    canvas.getContext("2d")?.putImageData(data, 0, 0);
    this.#hooks.selected(canvas);
  }
}

const alpha = (color: Color) => (color & 255).toString(16).padStart(2, "0");
