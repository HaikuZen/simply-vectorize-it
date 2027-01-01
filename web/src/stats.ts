// Conteggi sull'SVG prodotto da `svi-core`, con la stessa regola del benchmark:
// un nodo per segmento, quattro per un cerchio.

export interface Stats {
  shapes: number;
  nodes: number;
  /** Colori delle forme che ne hanno uno solo. */
  colors: number;
  gradients: number;
}

export function stats(svg: string): Stats {
  let shapes = 0;
  let nodes = 0;
  for (const [, name, attributes = ""] of svg.matchAll(/<(path|rect|circle|ellipse)\b([^>]*)>/g)) {
    // I tratti sotto le giunture non sono forme visibili.
    if (!attributes.includes(' fill="none"')) shapes++;
    if (name === "path") {
      const data = / d="([^"]*)"/.exec(attributes)?.[1] ?? "";
      nodes += data.match(/[LCA]/g)?.length ?? 0;
      // Un tratto aperto ha anche il nodo iniziale.
      if (!data.endsWith("Z")) nodes += data.match(/M/g)?.length ?? 0;
    } else {
      nodes += name === "rect" && attributes.includes(" rx=") ? 8 : 4;
    }
  }
  const fills = svg.matchAll(/ fill="(#[^"]+)"(?: fill-opacity="([^"]+)")?/g);
  const colors = new Set(Array.from(fills, ([, color, alpha]) => `${color}/${alpha ?? 1}`));
  const gradients = svg.match(/<linearGradient\b/g)?.length ?? 0;
  return { shapes, nodes, colors: colors.size, gradients };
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
