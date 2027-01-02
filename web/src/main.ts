import { Cancelled, Converter } from "./converter.ts";
import { back, type Corners, same, wanted, whole } from "./crop.ts";
import { Cropper } from "./cropper.ts";
import { Editor } from "./editor.ts";
import type { Framed, Opened, Settings } from "./protocol.ts";
import { fileSize, plotted, stats, svgName } from "./stats.ts";
import { center, CROP_MARGIN, fit, pan, type Size, type View, zoom } from "./view.ts";

declare const VERSION: string;

/** Oltre, il file non può essere un'immagine entro i limiti del convertitore. */
const MAX_FILE = 100e6;
/** Spostamento, in pixel, sotto il quale un trascinamento è un tocco. */
const TAP = 5;
/** Attesa dopo l'ultima modifica di un parametro. */
const SETTLE = 200;

function element<T extends HTMLElement>(id: string): T {
  const found = document.getElementById(id);
  if (!found) throw new Error(`manca #${id}`);
  return found as T;
}

const form = element<HTMLFormElement>("settings");
const input = element<HTMLInputElement>("file");
const download = element<HTMLAnchorElement>("download");
const status = element("status");
const source = element("source");
const result = element("result");
const panes = [source, result];

const address = (name: string) => new URL(`${name}?v=${VERSION}`, document.baseURI).href;
const converter = new Converter(address("svi.wasm"), address("worker.js"));

// Stato ----------------------------------------------------------------------

/** L'immagine da convertire, già ritagliata. */
let image: Size | undefined;
/** Quella aperta, con il foglio riconosciuto e il ritaglio applicato. */
let opened: { canvas: HTMLCanvasElement; sheet: Corners | null } | undefined;
let crop: { corners: Corners; turns: number } | undefined;
let view: View = { scale: 1, x: 0, y: 0 };
/** L'inquadratura segue le dimensioni della finestra finché non la si cambia. */
let fitted = true;
/** Da telefono si vede un riquadro alla volta: di solito il risultato. */
let original = false;
let defaults: Settings | undefined;
let fileName = "";
let svgUrl = "";
let timer = 0;
/** Cresce a ogni apertura: le risposte di quelle precedenti si ignorano. */
let session = 0;
let busy = 0;
/** Il risultato mostrato non corrisponde ancora ai parametri attuali. */
let outdated = false;

const number = (value: number, digits = 0) =>
  value.toLocaleString("it", { maximumFractionDigits: digits });

function say(message: string, error = false): void {
  status.textContent = message;
  status.classList.toggle("error", error);
}

/** Mostra l'attività in corso, e non per le operazioni immediate. */
async function working<T>(message: string, task: Promise<T>): Promise<T> {
  busy++;
  const shown = setTimeout(() => {
    say(message);
    element("progress").hidden = false;
    element("cancel").hidden = false;
    for (const child of result.children) child.classList.add("stale");
  }, 150);
  try {
    return await task;
  } finally {
    clearTimeout(shown);
    if (--busy === 0) {
      element("progress").hidden = true;
      element("cancel").hidden = true;
      for (const child of result.children) child.classList.remove("stale");
    }
  }
}

const cropper = new Cropper(element("cropper"));
const editor = new Editor({
  changed() {
    describe();
    clearTimeout(timer);
    void convert();
  },
  selected(veil) {
    for (const old of result.querySelectorAll(".veil")) old.remove();
    if (veil) {
      result.append(veil);
      original = false;
    }
    place();
  },
});

// Apertura -------------------------------------------------------------------

async function open(file: File): Promise<void> {
  const current = ++session;
  clearTimeout(timer);
  try {
    if (file.size > MAX_FILE) throw new Error(`file troppo grande: ${fileSize(file.size)}`);
    const next = await working(
      "Lettura dell’immagine…",
      file.arrayBuffer().then((bytes) => {
        if (current !== session) throw new Cancelled();
        return converter.open(bytes);
      }),
    );
    if (current !== session) return;
    show(next, file.name);
    await convert();
  } catch (error) {
    if (current !== session) return;
    report(error, "Immagine non aperta");
    // L'immagine precedente resta aperta: si completa la conversione sospesa.
    if (outdated) await convert(true);
  }
}

function show(next: Opened, name: string): void {
  const { sheet } = next;
  const pair = (i: number) => [sheet?.[2 * i] ?? 0, sheet?.[2 * i + 1] ?? 0] as const;
  stopCropping();
  const canvas = present(next);
  opened = { canvas, sheet: sheet && [pair(0), pair(1), pair(2), pair(3)] };
  crop = { corners: whole(next), turns: 0 };
  fileName = name;
  if (!defaults) {
    defaults = next.defaults;
    fill(defaults);
  }
  element("empty").hidden = true;
  element("workspace").hidden = false;
  place();
}

/** Mostra i pixel da convertire, aperti o ritagliati. */
function present({ width, height, rgba }: Framed): HTMLCanvasElement {
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  const pixels = new Uint8ClampedArray(rgba.buffer);
  canvas.getContext("2d")?.putImageData(new ImageData(pixels, width, height), 0, 0);
  source.replaceChildren(canvas);
  forgetResult();
  image = { width, height };
  editor.reset(image);
  describe();
  fitted = true;
  original = false;
  measure(image);
  place();
  return canvas;
}

function measure({ width, height }: Size): void {
  element("source-info").textContent = `${number(width)} × ${number(height)}`;
  element("panes").style.setProperty("--ratio", String(height / width));
}

function forgetResult(): void {
  editor.forget();
  result.replaceChildren();
  element("result-info").textContent = "";
  download.removeAttribute("href");
  download.setAttribute("aria-disabled", "true");
  if (svgUrl) URL.revokeObjectURL(svgUrl);
  svgUrl = "";
}

function report(error: unknown, what: string): void {
  if (error instanceof Cancelled) return;
  console.error(error);
  say(`${what}: ${error instanceof Error ? error.message : String(error)}`, true);
}

// Ritaglio -------------------------------------------------------------------

/** Ciò che si vedeva prima di aprire il ritaglio. */
let before: HTMLCanvasElement | undefined;

const CROP_NOTE = "Trascina i quattro angoli: l’area scelta diventa un rettangolo.";
const SHEET_NOTE = "Foglio riconosciuto: se serve, sposta gli angoli.";

function startCropping(): void {
  if (!opened || !crop || !image) return;
  const all = same(crop.corners, whole(opened.canvas));
  before = source.querySelector("canvas") ?? undefined;
  cropper.start(opened.canvas, (all && opened.sheet) || crop.corners, crop.turns);
  element("crop-note").textContent = all && opened.sheet ? SHEET_NOTE : CROP_NOTE;
  showCropping();
  // Da telefono la foto intera non sta sotto tutti i pulsanti.
  element("crop-bar").scrollIntoView({ block: "start" });
}

function showCropping(): void {
  const { active, canvas, size } = cropper;
  if (active) source.replaceChildren(canvas);
  else if (before) source.replaceChildren(before);
  const shown = active ? size : image;
  if (shown) measure(shown);
  element("panes").classList.toggle("cropping", active);
  element("crop").setAttribute("aria-pressed", String(active));
  element("crop-bar").hidden = !active;
  element<HTMLButtonElement>("original").disabled = active;
  element("side").inert = active;
  refit();
}

function stopCropping(): void {
  if (!cropper.active) return;
  cropper.stop();
  showCropping();
  before = undefined;
}

async function reframe(corners: Corners, turns: number): Promise<void> {
  if (!opened || !crop) return;
  const size = opened.canvas;
  if (same(corners, crop.corners) && turns === crop.turns) return;
  const current = ++session;
  clearTimeout(timer);
  try {
    const framed = await working("Ritaglio…", converter.crop(wanted(corners, turns, size)));
    if (current !== session) return;
    crop = { corners, turns };
    present(framed);
    await convert();
  } catch (error) {
    if (current !== session) return;
    report(error, "Ritaglio non riuscito");
    if (outdated) await convert(true);
  }
}

element("crop").addEventListener("click", () => {
  if (cropper.active) stopCropping();
  else startCropping();
});
element("crop-cancel").addEventListener("click", stopCropping);
element("crop-whole").addEventListener("click", () => {
  cropper.reset();
  refit();
});
element("crop-apply").addEventListener("click", () => {
  if (!opened) return;
  const { corners, turns } = cropper;
  stopCropping();
  void reframe(back(corners, turns, opened.canvas), turns);
});
element("rotate").addEventListener("click", () => {
  if (cropper.active) {
    cropper.rotate();
    showCropping();
  } else if (crop) {
    void reframe(crop.corners, (crop.turns + 1) % 4);
  }
});
window.addEventListener("keydown", (event) => {
  if (event.key === "Escape") stopCropping();
});

// Conversione ----------------------------------------------------------------

/** Con `quiet` conserva il messaggio già mostrato. */
async function convert(quiet = false): Promise<void> {
  if (!image) return;
  const current = session;
  outdated = true;
  try {
    const edits = editor.edits;
    const converted = await working(
      "Conversione in corso…",
      converter.convert(read(), edits),
    );
    const { svg, milliseconds, detail, onPaper, plot } = converted;
    const blob = new Blob([svg], { type: "image/svg+xml" });
    const url = URL.createObjectURL(blob);
    const next = new Image();
    next.alt = "";
    next.src = url;
    // Il foglio del plotter: le sole linee sui quadretti non si leggono.
    next.classList.toggle("sheet", plot !== null);
    // Il risultato precedente resta visibile finché il nuovo non è pronto.
    await next.decode().catch(() => {});
    if (current !== session) {
      URL.revokeObjectURL(url);
      return;
    }
    outdated = false;
    const old = svgUrl;
    svgUrl = url;
    result.replaceChildren(next);
    editor.update(converted, edits);
    // Togliendo l'automatico si parte dal valore che aveva scelto.
    if (field("autoDetail").checked) field("detail").value = String(detail ?? 0);
    element("detail-note").textContent =
      detail === null ? DETAIL_UNUSED : "Basso per loghi e scritte, alto per volti e illustrazioni.";
    element("paper-note").textContent =
      field("paper").checked && !onPaper ? PAPER_UNUSED : PAPER_NOTE;
    describe();
    place();
    if (old) URL.revokeObjectURL(old);
    download.href = url;
    download.download = svgName(fileName);
    download.removeAttribute("aria-disabled");
    element("result-info").textContent = fileSize(blob.size);
    if (quiet) return;
    const time = `Convertita in ${number(milliseconds / 1000, 2)} s.`;
    if (plot) {
      say(`${plotted(plot)}. ${time}`);
      return;
    }
    const { shapes, nodes, colors, gradients } = stats(svg);
    say(
      `${number(shapes)} forme, ${number(nodes)} nodi, ${number(colors)} colori` +
        (gradients ? `, ${number(gradients)} sfumature. ` : ". ") +
        time,
    );
  } catch (error) {
    if (current !== session || error instanceof Cancelled) return;
    // Un risultato con altri parametri non deve sembrare quello richiesto.
    outdated = false;
    forgetResult();
    report(error, "Conversione non riuscita");
  }
}

element("cancel").addEventListener("click", () => {
  clearTimeout(timer);
  converter.cancel();
  outdated = false;
  say(svgUrl ? "Interrotta: il risultato è quello precedente." : "Interrotta.");
});

// Parametri ------------------------------------------------------------------

const field = (name: string) => form.elements.namedItem(name) as HTMLInputElement;

function read(): Settings {
  return {
    colors: field("auto").checked ? null : field("colors").valueAsNumber,
    minArea: field("minArea").valueAsNumber,
    detail: field("autoDetail").checked ? null : field("detail").valueAsNumber,
    tolerance: field("tolerance").valueAsNumber,
    precision: field("precision").valueAsNumber,
    groupByColor: field("groupByColor").checked,
    sealSeams: field("sealSeams").checked,
    gradients: field("gradients").checked,
    paper: field("paper").checked,
    plotter: field("plotter").checked,
    // Un campo vuoto vale NaN: il convertitore dice quali valori sono ammessi.
    plotWidth: field("plotWidth").valueAsNumber,
    pen: field("pen").valueAsNumber,
    maxLine: field("maxLine").valueAsNumber,
    hatchStep: field("hatchStep").valueAsNumber,
    hatchAngle: field("hatchAngle").valueAsNumber,
    hatch: field("hatch").value,
  };
}

function fill(settings: Settings): void {
  field("auto").checked = settings.colors === null;
  if (settings.colors !== null) field("colors").value = String(settings.colors);
  field("minArea").value = String(settings.minArea);
  field("autoDetail").checked = settings.detail === null;
  if (settings.detail !== null) field("detail").value = String(settings.detail);
  field("tolerance").value = String(settings.tolerance);
  field("precision").value = String(settings.precision);
  field("groupByColor").checked = settings.groupByColor;
  field("sealSeams").checked = settings.sealSeams;
  field("gradients").checked = settings.gradients;
  field("paper").checked = settings.paper;
  field("plotter").checked = settings.plotter;
  for (const name of MEASURES) field(name).value = String(settings[name]);
  field("hatch").value = settings.hatch;
  describe();
}

function describe(): void {
  // Le modifiche valgono per una segmentazione precisa.
  const locked = editor.edited;
  for (const id of ["crop", "rotate"]) element<HTMLButtonElement>(id).disabled = locked;
  field("auto").disabled = locked;
  field("minArea").disabled = locked;
  field("colors").disabled = locked || field("auto").checked;
  // Un disegno su carta ha solo inchiostri pieni.
  const paper = field("paper").checked;
  field("paper").disabled = locked;
  const plotter = field("plotter").checked;
  field("plotter").disabled = locked;
  element("plotting").hidden = !plotter;
  const hatched = field("hatch").value !== "none";
  for (const name of ["hatchStep", "hatchAngle"]) field(name).disabled = !hatched;
  field("gradients").disabled = paper || plotter;
  for (const name of ["groupByColor", "sealSeams"]) field(name).disabled = plotter;
  field("autoDetail").disabled = locked || paper;
  field("detail").disabled = locked || paper || field("autoDetail").checked;
  element("locked").hidden = !locked;
  for (const slider of form.querySelectorAll<HTMLInputElement>("input[type=range]")) {
    const unit = slider.name === "minArea" || slider.name === "tolerance" ? " px" : "";
    const auto =
      (slider.name === "colors" && field("auto").checked) ||
      (slider.name === "detail" && field("autoDetail").checked);
    const chosen = slider.name === "detail" && result.childElementCount > 0;
    const text = auto
      ? chosen
        ? `auto: ${slider.value}`
        : "auto"
      : number(slider.valueAsNumber, 1) + unit;
    slider.setAttribute("aria-valuetext", text);
    const output = slider.parentElement?.querySelector("output");
    if (output) output.textContent = text;
  }
}

const DETAIL_UNUSED = "Senza effetto qui: l’immagine non ha artefatti JPEG né trame.";

const PAPER_NOTE = "Toglie luce, ombre e tavolo; restano pochi inchiostri sul bianco.";
const PAPER_UNUSED = "Senza effetto qui: il foglio non si riconosce.";

/** Parametri che cambiano la segmentazione, e non solo il disegno. */
const SEGMENTING = ["auto", "colors", "minArea", "autoDetail", "detail", "paper", "plotter"];

/** Misure del disegno per plotter. */
const MEASURES = ["plotWidth", "pen", "maxLine", "hatchStep", "hatchAngle"] as const;

form.addEventListener("input", ({ target }) => {
  if (image && SEGMENTING.includes((target as HTMLInputElement).name)) editor.reset(image);
  describe();
  clearTimeout(timer);
  outdated = true;
  timer = window.setTimeout(() => void convert(), SETTLE);
});
form.addEventListener("reset", (event) => {
  event.preventDefault();
  if (!defaults) return;
  const { colors, minArea, detail, paper, plotter } = editor.edited ? read() : defaults;
  if (image && !editor.edited) editor.reset(image);
  fill({ ...defaults, colors, minArea, detail, paper, plotter });
  clearTimeout(timer);
  void convert();
});
form.addEventListener("submit", (event) => event.preventDefault());

// Inquadratura ---------------------------------------------------------------

function paneSize(): Size {
  // Da telefono uno dei due è nascosto.
  const { clientWidth: width, clientHeight: height } = source.clientWidth ? source : result;
  return { width, height };
}

/** Nel ritaglio si vede l'immagine intera, non la parte da convertire. */
const visible = () => (cropper.active ? cropper.size : image);

function place(): void {
  const image = visible();
  if (!image) return;
  // Finché non c'è un risultato si vede l'immagine aperta.
  const first = original || !svgUrl || cropper.active;
  element("panes").classList.toggle("original", first);
  element("original").setAttribute("aria-pressed", String(first));
  if (fitted) view = fit(paneSize(), image, cropper.active ? CROP_MARGIN : undefined);
  for (const child of panes.flatMap((pane) => [...pane.children] as HTMLElement[])) {
    child.style.width = `${image.width * view.scale}px`;
    child.style.height = `${image.height * view.scale}px`;
    child.style.transform = `translate(${view.x}px, ${view.y}px)`;
    child.classList.toggle("pixelated", view.scale > 1 && child instanceof HTMLCanvasElement);
  }
  if (cropper.active) cropper.place(view);
  // Un'immagine intera non ha dove spostarsi: un dito scorre la pagina.
  for (const pane of panes) pane.classList.toggle("fitted", fitted);
  element("scale").textContent = `${number(view.scale * 100, view.scale < 0.1 ? 1 : 0)}%`;
}

function change(next: (pane: Size, image: Size) => View): void {
  const image = visible();
  if (!image) return;
  view = next(paneSize(), image);
  fitted = false;
  place();
}

function zoomBy(factor: number, x?: number, y?: number): void {
  change((pane, image) =>
    zoom(view, factor, x ?? pane.width / 2, y ?? pane.height / 2, pane, image),
  );
}

function refit(): void {
  fitted = true;
  place();
}

element("zoom-in").addEventListener("click", () => zoomBy(1.5));
element("zoom-out").addEventListener("click", () => zoomBy(1 / 1.5));
element("zoom-fit").addEventListener("click", refit);
element("zoom-actual").addEventListener("click", () =>
  change((pane, image) => center(pane, image, 1)),
);
element("original").addEventListener("click", () => {
  original = !original;
  place();
});
const observer = new ResizeObserver(place);
for (const pane of panes) observer.observe(pane);

for (const pane of panes) {
  /** Dita o puntatori premuti, con la posizione nel riquadro. */
  const pointers = new Map<number, { x: number; y: number }>();
  const position = (event: MouseEvent) => {
    const box = pane.getBoundingClientRect();
    return { x: event.clientX - box.left, y: event.clientY - box.top };
  };
  /** Punto premuto, finché può essere un tocco e non un trascinamento. */
  let tap: { x: number; y: number } | undefined;
  const pick = ({ x, y }: { x: number; y: number }, finger = false) => {
    if (cropper.active) return;
    const { scale } = view;
    editor.pick({ x: (x - view.x) / scale, y: (y - view.y) / scale, scale, finger });
  };
  const middle = () => {
    const [a, b = a] = [...pointers.values()];
    if (!a || !b) return { x: 0, y: 0, spread: 0 };
    return { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2, spread: Math.hypot(a.x - b.x, a.y - b.y) };
  };
  pane.addEventListener("pointerdown", (event) => {
    if (event.button !== 0 || pointers.size === 2) return;
    pane.setPointerCapture(event.pointerId);
    pointers.set(event.pointerId, position(event));
    tap = pointers.size === 1 ? position(event) : undefined;
  });
  pane.addEventListener("pointermove", (event) => {
    if (!pointers.has(event.pointerId)) return;
    const at = position(event);
    // La mano trema: piccoli spostamenti non muovono l'immagine.
    if (tap && Math.hypot(at.x - tap.x, at.y - tap.y) < TAP) return;
    tap = undefined;
    const before = middle();
    pointers.set(event.pointerId, position(event));
    const after = middle();
    change((size, image) => pan(view, after.x - before.x, after.y - before.y, size, image));
    if (before.spread > 0 && after.spread > 0) {
      zoomBy(after.spread / before.spread, after.x, after.y);
    }
  });
  for (const end of ["pointerup", "pointercancel"] as const) {
    pane.addEventListener(end, (event) => {
      if (pointers.delete(event.pointerId) && tap && end === "pointerup") {
        pick(tap, event.pointerType === "touch");
      }
      tap = undefined;
    });
  }
  pane.addEventListener(
    "wheel",
    (event) => {
      event.preventDefault();
      const { x, y } = position(event);
      const pixels = event.deltaY * (event.deltaMode === WheelEvent.DOM_DELTA_PIXEL ? 1 : 30);
      // Il gesto a due dita sul trackpad arriva come rotella con Ctrl.
      zoomBy(Math.exp(-pixels * (event.ctrlKey ? 0.01 : 0.002)), x, y);
    },
    { passive: false },
  );
  pane.addEventListener("keydown", (event) => {
    if (event.ctrlKey || event.metaKey || event.altKey) return;
    const step = 40;
    const moves: Record<string, () => void> = {
      ArrowLeft: () => change((s, i) => pan(view, step, 0, s, i)),
      ArrowRight: () => change((s, i) => pan(view, -step, 0, s, i)),
      ArrowUp: () => change((s, i) => pan(view, 0, step, s, i)),
      ArrowDown: () => change((s, i) => pan(view, 0, -step, s, i)),
      "+": () => zoomBy(1.5),
      "-": () => zoomBy(1 / 1.5),
      "0": refit,
      Enter: () => {
        const { width, height } = paneSize();
        pick({ x: width / 2, y: height / 2 });
      },
    };
    const move = moves[event.key];
    if (!move) return;
    event.preventDefault();
    move();
  });
}

// Ingresso dei file ----------------------------------------------------------

input.addEventListener("change", () => {
  const file = input.files?.[0];
  // Così si può riaprire lo stesso file dopo averlo modificato.
  input.value = "";
  if (file) void open(file);
});

const hasFiles = (event: DragEvent) => event.dataTransfer?.types.includes("Files") ?? false;
window.addEventListener("dragover", (event) => {
  if (!hasFiles(event)) return;
  event.preventDefault();
  document.body.classList.add("dragging");
});
window.addEventListener("dragleave", (event) => {
  if (!event.relatedTarget) document.body.classList.remove("dragging");
});
window.addEventListener("drop", (event) => {
  document.body.classList.remove("dragging");
  if (!hasFiles(event)) return;
  event.preventDefault();
  const file = event.dataTransfer?.files[0];
  if (file) void open(file);
});
window.addEventListener("paste", (event) => {
  const file = event.clipboardData?.files[0];
  if (file) void open(file);
});
