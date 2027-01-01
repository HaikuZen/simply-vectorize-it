// Pannello delle modifiche: colori, selezione, unione e cronologia.
import {
  areas,
  type Color,
  hex,
  History,
  NONE,
  opaque,
  parse,
  type Selection,
  Sheet,
  type Swatch,
} from "./edits.ts";
import type { Converted, Edits, Parts } from "./protocol.ts";
import type { Size } from "./view.ts";

/** Ciò che non è selezionato, e il contorno della selezione, in ABGR. */
const VEIL = 0xd0808080;
const OUTLINE = 0xff1e4fe8;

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
  #size: Size = { width: 0, height: 0 };
  #selection: Selection | undefined;
  /** Si attende la destinazione dell'unione. */
  #merging = false;

  constructor(hooks: Hooks) {
    this.#hooks = hooks;
    button("undo").addEventListener("click", () => this.#travel("undo"));
    button("redo").addEventListener("click", () => this.#travel("redo"));
    button("discard").addEventListener("click", () => this.#apply(NONE));
    button("merge").addEventListener("click", () => {
      this.#merging = !this.#merging;
      this.#render();
    });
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
      if (panel.hidden || event.altKey) return;
      const key = event.key.toLowerCase();
      if (event.ctrlKey || event.metaKey) {
        if (key !== "z" && key !== "y") return;
        event.preventDefault();
        this.#travel(key === "y" || event.shiftKey ? "redo" : "undo");
      } else if (key === "escape" && this.#merging) {
        this.#merging = false;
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
      this.#areas = areas(parts);
    }
    this.#drawn = { groups, edits };
    this.#render();
    this.#veil();
  }

  /** Tocco su un pixel dell'immagine. */
  pick(x: number, y: number): void {
    const { width, height } = this.#size;
    const inside = x >= 0 && y >= 0 && x < width && y < height;
    if (!this.#ready) return;
    if (!inside) {
      if (!this.#merging) this.#select(undefined);
      return;
    }
    const region = this.#parts!.labels[Math.floor(y) * width + Math.floor(x)]!;
    if (this.#merging) this.#mergeInto(this.#sheet!.indexOf(region), region);
    else this.#select({ kind: "region", region });
  }

  /** Il disegno mostrato corrisponde alle modifiche attuali. */
  get #ready(): boolean {
    return this.#parts !== undefined && this.#drawn?.edits === this.edits;
  }

  get #sheet(): Sheet | undefined {
    return this.#parts && new Sheet(this.#parts, this.edits);
  }

  /** Indice nella palette del colore selezionato. */
  #index(): number | undefined {
    const selection = this.#selection;
    if (!selection) return undefined;
    return selection.kind === "color" ? selection.index : this.#sheet?.indexOf(selection.region);
  }

  #select(selection: Selection | undefined): void {
    this.#selection = selection;
    this.#merging &&= selection !== undefined;
    this.#render();
    this.#veil();
  }

  /** `region` manca se la destinazione è un colore del pannello. */
  #mergeInto(target: number, region?: number): void {
    const sheet = this.#sheet;
    const from = this.#index();
    if (!sheet || from === undefined || !this.#ready) return;
    // La destinazione è ciò che è già selezionato: si aspetta un'altra scelta.
    if (sheet.color(from) === sheet.color(target)) {
      hint.textContent = "Ha già quel colore: scegline un altro.";
      return;
    }
    this.#merging = false;
    if (this.#selection!.kind === "color") {
      this.#recolor(sheet.color(target));
    } else {
      const { groups } = this.#drawn!;
      const members = sheet.members(this.#selection!, groups);
      this.#apply(
        region === undefined
          ? sheet.paint(members, target)
          : sheet.join(members, region, groups, this.#size.width),
      );
    }
  }

  #recolor(to: Color): void {
    const sheet = this.#sheet;
    const index = this.#index();
    if (!sheet || index === undefined || !this.#ready || sheet.color(index) === to) return;
    this.#apply(sheet.recolor(sheet.color(index), to));
  }

  #apply(edits: Edits): void {
    this.#history.push(edits);
    this.#render();
    this.#hooks.changed();
  }

  #travel(way: "undo" | "redo"): void {
    const before = this.edits;
    this.#history[way]();
    if (this.edits === before) return;
    this.#merging = false;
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
    actions.hidden = selection === undefined;
    if (selection && color !== undefined) {
      const whole = selection.kind === "color";
      element("selected").textContent =
        (whole ? "Colore " : "Forma ") + describe(color) + (whole ? "" : `, ${this.#extent()} px`);
      if (color !== 0) picker.value = hex(color);
      element("color-field").hidden = !whole;
      button("clear").hidden = !whole || color === 0;
      button("whole").hidden = whole;
      for (const control of [picker, button("clear"), button("merge")]) control.disabled = !ready;
      button("merge").textContent = this.#merging ? "Annulla unione" : "Unisci a…";
      button("merge").setAttribute("aria-pressed", String(this.#merging));
    }
    document.body.classList.toggle("merging", this.#merging);
    hint.textContent = this.#merging
      ? "Scegli la forma o il colore di destinazione. Forme che non si toccano prendono solo lo stesso colore."
      : "Tocca una forma nell’immagine o un colore qui sotto.";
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
