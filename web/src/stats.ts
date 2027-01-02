// Conteggi sull'SVG prodotto da `svi-core`, con la stessa regola del benchmark:
// un nodo per segmento, quattro per un cerchio.

import type { Plot } from "./protocol.ts";

export interface Stats {
  shapes: number;
  nodes: number;
  /** Colori delle forme che ne hanno uno solo. */
  colors: number;
  gradients: number;
}

/** Numeri che servono a ogni segmento. */
const NUMBERS: Record<string, number> = { L: 2, H: 1, V: 1, C: 6, A: 7 };

export function stats(svg: string): Stats {
  let shapes = 0;
  let nodes = 0;
  for (const [, name, attributes = ""] of svg.matchAll(/<(path|rect|circle|ellipse)\b([^>]*)>/g)) {
    // I tratti sotto le giunture non sono forme visibili.
    if (!attributes.includes(" vector-effect=")) shapes++;
    if (name === "path") {
      const data = / d="([^"]*)"/.exec(attributes)?.[1] ?? "";
      for (const [, letter = "", numbers = ""] of data.matchAll(/([a-z])([^a-z]*)/gi)) {
        // Una lettera vale per tutti i segmenti che la seguono.
        const size = NUMBERS[letter.toUpperCase()];
        if (size) nodes += (numbers.match(/\d*\.?\d+/g)?.length ?? 0) / size;
      }
      // Un tratto aperto ha anche il nodo iniziale.
      if (!data.endsWith("Z")) nodes += data.match(/M/gi)?.length ?? 0;
    } else {
      nodes += name === "rect" && attributes.includes(" rx=") ? 8 : 4;
    }
  }
  const fills = svg.matchAll(/ fill="(#[^"]+)"(?: fill-opacity="([^"]+)")?/g);
  const colors = new Set(Array.from(fills, ([, color, alpha]) => `${color}/${alpha ?? 1}`));
  const gradients = svg.match(/<(linear|radial)Gradient\b/g)?.length ?? 0;
  return { shapes, nodes, colors: colors.size, gradients };
}

/** Quanto lavoro richiede un disegno al plotter. */
export function plotted({ drawn, travel, strokes, pens }: Plot): string {
  const metres = (mm: number) => (mm / 1000).toLocaleString("it", { maximumFractionDigits: 2 });
  const count = (n: number, one: string, many: string) =>
    `${n.toLocaleString("it")} ${n === 1 ? one : many}`;
  return (
    `${metres(drawn)} m di linee, ${metres(travel)} m a penna alzata, ` +
    `${count(strokes, "alzata", "alzate")}, ${count(pens, "penna", "penne")}`
  );
}

/** Nome del file scaricato: quello di partenza con estensione `.svg`. */
export function svgName(name: string): string {
  return `${name.replace(/\.[^.]*$/, "") || "immagine"}.svg`;
}

export function fileSize(bytes: number): string {
  const format = (value: number, digits: number) =>
    value.toLocaleString("it", { maximumFractionDigits: digits });
  if (bytes < 1000) return `${bytes} B`;
  if (bytes < 1e6) return `${format(bytes / 1000, 1)} kB`;
  return `${format(bytes / 1e6, 1)} MB`;
}
