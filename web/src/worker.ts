// Decodifica e converte fuori dal thread della pagina, che resta reattiva.
import { initSync, Parts, Picture, Settings as WasmSettings } from "../pkg/svi_wasm.js";
import type {
  Converted,
  Crop,
  Edits,
  Framed,
  Opened,
  Parts as SentParts,
  Plot,
  Request,
  Response,
  Settings,
} from "./protocol.ts";

const send = (message: Response, transfer: Transferable[] = []) =>
  self.postMessage(message, { transfer });

/** L'immagine aperta, e la parte da convertire se è ritagliata. */
let original: Picture | undefined;
let part: Picture | undefined;
/** Segmentazione dell'ultima conversione, con i parametri da cui dipende. */
let parts: Parts | undefined;
let partsKey = "";

function forgetParts(): void {
  parts?.free();
  parts = undefined;
}

function open(file: ArrayBuffer): Opened {
  forgetParts();
  part?.free();
  original?.free();
  part = original = undefined;
  original = Picture.decode(new Uint8Array(file));
  const settings = new WasmSettings();
  const defaults: Settings = {
    colors: settings.colors ?? null,
    minArea: settings.minArea,
    detail: settings.detail ?? null,
    tolerance: settings.tolerance,
    precision: settings.precision,
    groupByColor: settings.groupByColor,
    sealSeams: settings.sealSeams,
    gradients: settings.gradients,
    paper: settings.paper,
    plotter: settings.plotter,
    plotWidth: settings.plotWidth,
    pen: settings.pen,
    maxLine: settings.maxLine,
    hatch: settings.hatch,
    hatchStep: settings.hatchStep,
    hatchAngle: settings.hatchAngle,
  };
  settings.free();
  const sheet = original.sheet();
  return { ...framed(original), sheet: sheet ? [...sheet] : null, defaults };
}

function framed(picture: Picture): Framed {
  const rgba = picture.rgba() as Uint8Array<ArrayBuffer>;
  return { width: picture.width, height: picture.height, rgba };
}

function crop(wanted: Crop | null): Framed {
  if (!original) throw new Error("nessuna immagine aperta");
  // Se il ritaglio non è valido resta quello precedente.
  const next = wanted
    ? original.crop(Float64Array.from(wanted.corners), wanted.turns)
    : undefined;
  forgetParts();
  part?.free();
  part = next;
  return framed(next ?? original);
}

function convert(wanted: Settings, edits: Edits): Converted {
  const picture = part ?? original;
  if (!picture) throw new Error("nessuna immagine aperta");
  const settings = new WasmSettings();
  try {
    settings.colors = wanted.colors ?? undefined;
    settings.minArea = wanted.minArea;
    settings.detail = wanted.detail ?? undefined;
    settings.tolerance = wanted.tolerance;
    settings.precision = wanted.precision;
    settings.groupByColor = wanted.groupByColor;
    settings.sealSeams = wanted.sealSeams;
    settings.gradients = wanted.gradients;
    settings.paper = wanted.paper;
    settings.plotter = wanted.plotter;
    settings.plotWidth = wanted.plotWidth;
    settings.pen = wanted.pen;
    settings.maxLine = wanted.maxLine;
    settings.hatch = wanted.hatch;
    settings.hatchStep = wanted.hatchStep;
    settings.hatchAngle = wanted.hatchAngle;
    const start = performance.now();
    const { colors, minArea, paper, plotter } = wanted;
    const key = [colors, minArea, wanted.detail, paper, plotter].join("/");
    const fresh = !parts || key !== partsKey;
    if (!parts || fresh) {
      forgetParts();
      parts = picture.segment(settings);
      partsKey = key;
    }
    const sketch = parts.draw(
      settings,
      edits.palette ?? parts.palette(),
      Uint32Array.from(edits.regions.keys()),
      Uint16Array.from(edits.regions.values()),
    );
    const svg = sketch.svg();
    const groups = sketch.groups() as Converted["groups"];
    const plot = measures(sketch.plot());
    sketch.free();
    const milliseconds = performance.now() - start;
    const sent = fresh
      ? ({
          scale: parts.scale(),
          labels: parts.labels(),
          colors: parts.colors(),
          palette: parts.palette(),
        } as SentParts)
      : undefined;
    const detail = parts.detail() ?? null;
    return { svg, milliseconds, detail, onPaper: parts.onPaper(), parts: sent, groups, plot };
  } finally {
    settings.free();
  }
}

function measures(values: Float64Array | undefined): Plot | null {
  if (!values) return null;
  const [drawn = 0, travel = 0, strokes = 0, segments = 0, pens = 0] = values;
  return { drawn, travel, strokes, segments, pens };
}

self.addEventListener("message", ({ data }: MessageEvent<Request>) => {
  if (data.kind === "start") {
    initSync({ module: data.module });
    return;
  }
  const { id } = data;
  try {
    if (data.kind === "open") {
      const result = open(data.file);
      send({ kind: "done", id, result }, [result.rgba.buffer]);
    } else if (data.kind === "crop") {
      const result = crop(data.crop);
      send({ kind: "done", id, result }, [result.rgba.buffer]);
    } else {
      const result = convert(data.settings, data.edits);
      const { parts } = result;
      const arrays = parts ? [parts.labels, parts.colors, parts.palette] : [];
      const buffers = [result.groups, ...arrays].map((a) => a.buffer);
      send({ kind: "done", id, result }, buffers);
    }
  } catch (error) {
    // Un arresto del WASM, di solito per memoria esaurita, lascia lo stato
    // inservibile; gli errori previsti arrivano invece come `Error`.
    const fatal = error instanceof WebAssembly.RuntimeError || error instanceof RangeError;
    const message = fatal
      ? "la conversione si è interrotta, forse per memoria insufficiente"
      : error instanceof Error
        ? error.message
        : String(error);
    send({ kind: "failed", id, message, fatal });
  }
});
