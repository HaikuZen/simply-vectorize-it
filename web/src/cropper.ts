// Scelta dell'area da ritagliare: quattro angoli da trascinare sull'immagine.
import { type Corners, move, type Point, rotate, swap, turned, whole } from "./crop.ts";
import type { Size, View } from "./view.ts";

const NAMES = ["in alto a sinistra", "in alto a destra", "in basso a destra", "in basso a sinistra"];
/** Lato della lente, in pixel CSS, e quanto ingrandisce rispetto al riquadro. */
const LENS = 120;
const POWER = 2.5;

export class Cropper {
  #layer: HTMLElement;
  #shade: SVGPathElement;
  #edge: SVGPathElement;
  #handles: HTMLButtonElement[];
  #lens: HTMLCanvasElement;
  #original: HTMLCanvasElement | undefined;
  #shown = document.createElement("canvas");
  #corners: Corners = whole({ width: 1, height: 1 });
  #turns = 0;
  #view: View = { scale: 1, x: 0, y: 0 };

  constructor(layer: HTMLElement) {
    this.#layer = layer;
    [this.#shade, this.#edge] = layer.querySelectorAll("path") as unknown as [
      SVGPathElement,
      SVGPathElement,
    ];
    this.#lens = layer.querySelector("canvas")!;
    this.#handles = NAMES.map((name, index) => {
      const handle = document.createElement("button");
      handle.type = "button";
      handle.className = "corner";
      handle.setAttribute("aria-label", `Angolo ${name}. Frecce per spostarlo`);
      this.#listen(handle, index);
      return handle;
    });
    layer.append(...this.#handles);
  }

  /** L'immagine intera da mostrare, già girata. */
  get canvas(): HTMLCanvasElement {
    return this.#shown;
  }

  get size(): Size {
    return { width: this.#shown.width, height: this.#shown.height };
  }

  /** Angoli sull'immagine girata, e quarti di giro. */
  get corners(): Corners {
    return this.#corners;
  }

  get turns(): number {
    return this.#turns;
  }

  get active(): boolean {
    return !this.#layer.hidden;
  }

  /** `corners` sono quelli sull'immagine di partenza. */
  start(original: HTMLCanvasElement, corners: Corners, turns: number): void {
    this.#original = original;
    this.#turns = turns;
    this.#corners = turned(corners, turns, original);
    this.#paint();
    this.#layer.hidden = false;
    this.#lens.hidden = true;
  }

  stop(): void {
    this.#layer.hidden = true;
    this.#original = undefined;
    this.#shown = document.createElement("canvas");
  }

  rotate(): void {
    this.#corners = rotate(this.#corners, this.size);
    this.#turns = (this.#turns + 1) % 4;
    this.#paint();
  }

  reset(): void {
    this.#corners = whole(this.size);
    this.place(this.#view);
  }

  /** Segue l'inquadratura. */
  place(view: View): void {
    this.#view = view;
    const points = this.#corners.map((p) => this.#toPane(p));
    const line = `M${points.map((p) => p.join(" ")).join("L")}Z`;
    this.#shade.setAttribute("d", `M-9999-9999H99999V99999H-9999Z${line}`);
    this.#edge.setAttribute("d", line);
    for (const [i, [x, y]] of points.entries()) {
      this.#handles[i]!.style.transform = `translate(${x}px, ${y}px)`;
    }
  }

  #toPane([x, y]: Point): Point {
    const { scale, x: left, y: top } = this.#view;
    return [left + x * scale, top + y * scale];
  }

  #paint(): void {
    const original = this.#original;
    if (!original) return;
    let size: Size = original;
    for (let i = 0; i < this.#turns; i++) size = swap(size);
    const canvas = document.createElement("canvas");
    canvas.width = size.width;
    canvas.height = size.height;
    const context = canvas.getContext("2d");
    context?.translate(size.width / 2, size.height / 2);
    context?.rotate((this.#turns * Math.PI) / 2);
    context?.drawImage(original, -original.width / 2, -original.height / 2);
    this.#shown = canvas;
  }

  #move(index: number, to: Point): void {
    this.#corners = move(this.#corners, index, to, this.size);
    this.place(this.#view);
  }

  #listen(handle: HTMLButtonElement, index: number): void {
    /** Dal dito all'angolo: l'angolo non salta sotto il dito. */
    let offset: Point | undefined;
    // Altrimenti il browser può vedere nel trascinamento uno scorrimento, e il
    // tocco che segue subito dopo servirebbe solo a fermarlo.
    handle.addEventListener("touchstart", (event) => event.preventDefault(), { passive: false });
    handle.addEventListener("pointerdown", (event) => {
      if (event.button !== 0 || offset) return;
      handle.setPointerCapture(event.pointerId);
      const [x, y] = this.#toPane(this.#corners[index]!);
      offset = [x - event.clientX, y - event.clientY];
      this.#magnify(index);
    });
    handle.addEventListener("pointermove", (event) => {
      if (!offset) return;
      const { scale, x, y } = this.#view;
      const at = [event.clientX + offset[0], event.clientY + offset[1]] as const;
      this.#move(index, [(at[0] - x) / scale, (at[1] - y) / scale]);
      this.#magnify(index);
    });
    for (const end of ["pointerup", "pointercancel"] as const) {
      handle.addEventListener(end, () => {
        offset = undefined;
        this.#lens.hidden = true;
      });
    }
    handle.addEventListener("keydown", (event) => {
      if (event.ctrlKey || event.metaKey || event.altKey) return;
      const step = event.shiftKey ? 10 : 1;
      const moves: Record<string, Point> = {
        ArrowLeft: [-step, 0],
        ArrowRight: [step, 0],
        ArrowUp: [0, -step],
        ArrowDown: [0, step],
      };
      const by = moves[event.key];
      if (!by) return;
      event.preventDefault();
      const [x, y] = this.#corners[index]!;
      this.#move(index, [x + by[0], y + by[1]]);
    });
  }

  /** Il dito copre l'angolo: lo mostra ingrandito dalla parte opposta. */
  #magnify(index: number): void {
    const lens = this.#lens;
    const context = lens.getContext("2d");
    if (!context) return;
    const density = Math.max(1, Math.min(window.devicePixelRatio, 3));
    lens.width = lens.height = Math.round(LENS * density);
    const scale = Math.max(this.#view.scale * POWER, 1) * density;
    const [x, y] = this.#corners[index]!;
    const center = lens.width / 2;
    context.fillStyle = "#888";
    context.fillRect(0, 0, lens.width, lens.height);
    context.setTransform(scale, 0, 0, scale, center - x * scale, center - y * scale);
    context.imageSmoothingEnabled = scale < 4;
    context.drawImage(this.#shown, 0, 0);
    context.beginPath();
    this.#corners.forEach(([x, y], i) => (i ? context.lineTo(x, y) : context.moveTo(x, y)));
    context.closePath();
    for (const [color, width] of [["#fff", 3], ["#17696a", 1.5]] as const) {
      context.strokeStyle = color;
      context.lineWidth = (width * density) / scale;
      context.stroke();
    }
    const [left] = this.#toPane([x, y]);
    lens.classList.toggle("right", left < this.#layer.clientWidth / 2);
    lens.hidden = false;
  }
}
