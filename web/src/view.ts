// Inquadratura condivisa dai due riquadri: scala e posizione dell'immagine.

export interface Size {
  width: number;
  height: number;
}

export interface View {
  /** Pixel CSS per pixel dell'immagine. */
  scale: number;
  /** Angolo in alto a sinistra dell'immagine, nel riquadro. */
  x: number;
  y: number;
}

export const MAX_SCALE = 64;
const MARGIN = 16;
/** Attorno a un'immagine da ritagliare: lascia spazio agli angoli. */
export const CROP_MARGIN = 28;

/** L'immagine intera al centro, ingrandita solo se è piccola. */
export function fit(pane: Size, image: Size, margin = MARGIN): View {
  const room = (side: number) => Math.max(side - 2 * margin, 1);
  const scale = Math.min(
    room(pane.width) / image.width,
    room(pane.height) / image.height,
    MAX_SCALE,
  );
  return center(pane, image, scale);
}

export function center(pane: Size, image: Size, scale: number): View {
  return {
    scale,
    x: (pane.width - image.width * scale) / 2,
    y: (pane.height - image.height * scale) / 2,
  };
}

/** Cambia scala tenendo fermo il punto `(x, y)` del riquadro. */
export function zoom(
  view: View,
  factor: number,
  x: number,
  y: number,
  pane: Size,
  image: Size,
): View {
  const least = Math.min(fit(pane, image).scale, 1) / 2;
  const scale = Math.min(Math.max(view.scale * factor, least), MAX_SCALE);
  const k = scale / view.scale;
  return keepVisible({ scale, x: x - (x - view.x) * k, y: y - (y - view.y) * k }, pane, image);
}

export function pan(view: View, dx: number, dy: number, pane: Size, image: Size): View {
  return keepVisible({ ...view, x: view.x + dx, y: view.y + dy }, pane, image);
}

/** Impedisce che l'immagine esca del tutto dal riquadro. */
function keepVisible(view: View, pane: Size, image: Size): View {
  const clamp = (at: number, room: number, side: number) => {
    const least = Math.min(48, side, room);
    return Math.min(Math.max(at, least - side), room - least);
  };
  return {
    scale: view.scale,
    x: clamp(view.x, pane.width, image.width * view.scale),
    y: clamp(view.y, pane.height, image.height * view.scale),
  };
}
