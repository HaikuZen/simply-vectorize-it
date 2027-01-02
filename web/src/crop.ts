// Area da ritagliare: quattro angoli e quarti di giro, senza toccare la pagina.
import type { Crop } from "./protocol.ts";
import type { Size } from "./view.ts";

export type Point = readonly [x: number, y: number];
/** In senso orario da quello in alto a sinistra. */
export type Corners = readonly [Point, Point, Point, Point];

/** Sporgenza minima di un angolo, in pixel: di meno non sarebbe un'area. */
const MIN_BEND = 2;

export const whole = ({ width, height }: Size): Corners => [
  [0, 0],
  [width, 0],
  [width, height],
  [0, height],
];

export const same = (a: Corners, b: Corners): boolean =>
  a.every((p, i) => p[0] === b[i]![0] && p[1] === b[i]![1]);

/** Dice se i quattro angoli formano un'area senza rientranze né incroci. */
export function convex(corners: Corners): boolean {
  return corners.every((a, i) => {
    const b = corners[(i + 1) % 4]!;
    const c = corners[(i + 2) % 4]!;
    const turn = (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0]);
    return turn > MIN_BEND * Math.hypot(c[0] - a[0], c[1] - a[1]);
  });
}

/** Sposta un angolo restando sull'immagine; se l'area si rovina lo lascia dov'è. */
export function move(corners: Corners, index: number, to: Point, size: Size): Corners {
  const at: Point = [
    Math.min(Math.max(to[0], 0), size.width),
    Math.min(Math.max(to[1], 0), size.height),
  ];
  const moved = corners.map((p, i) => (i === index ? at : p)) as unknown as Corners;
  return convex(moved) ? moved : corners;
}

/** Gli stessi angoli dopo un quarto di giro in senso orario dell'immagine. */
export function rotate([a, b, c, d]: Corners, { height }: Size): Corners {
  const turned = ([x, y]: Point): Point => [height - y, x];
  return [turned(d), turned(a), turned(b), turned(c)];
}

export const swap = ({ width, height }: Size): Size => ({ width: height, height: width });

/** Dall'immagine intera a come si vede dopo i giri, e `back` al contrario. */
export function turned(corners: Corners, turns: number, size: Size): Corners {
  for (let i = 0; i < turns; i++) {
    corners = rotate(corners, size);
    size = swap(size);
  }
  return corners;
}

export function back(corners: Corners, turns: number, size: Size): Corners {
  return turned(corners, (4 - turns) % 4, turns % 2 ? swap(size) : size);
}

/** `null` se resta tutta l'immagine, dritta. */
export function wanted(corners: Corners, turns: number, size: Size): Crop | null {
  if (turns === 0 && same(corners, whole(size))) return null;
  return { corners: corners.flat(), turns };
}
