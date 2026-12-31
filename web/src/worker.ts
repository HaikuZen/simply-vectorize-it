// Decodifica e converte fuori dal thread della pagina, che resta reattiva.
import { initSync, Picture, Settings as WasmSettings } from "../pkg/svi_wasm.js";
import type { Converted, Opened, Request, Response, Settings } from "./protocol.ts";

const send = (message: Response, transfer: Transferable[] = []) =>
  self.postMessage(message, { transfer });

let picture: Picture | undefined;

function open(file: ArrayBuffer): Opened {
  picture?.free();
  picture = undefined;
  picture = Picture.decode(new Uint8Array(file));
  const settings = new WasmSettings();
  const defaults: Settings = {
    colors: settings.colors ?? null,
    minArea: settings.minArea,
    tolerance: settings.tolerance,
    precision: settings.precision,
    groupByColor: settings.groupByColor,
    sealSeams: settings.sealSeams,
  };
  settings.free();
  const rgba = picture.rgba() as Uint8Array<ArrayBuffer>;
  return { width: picture.width, height: picture.height, rgba, defaults };
}

function convert(wanted: Settings): Converted {
  if (!picture) throw new Error("nessuna immagine aperta");
  const settings = new WasmSettings();
  try {
    settings.colors = wanted.colors ?? undefined;
    settings.minArea = wanted.minArea;
    settings.tolerance = wanted.tolerance;
    settings.precision = wanted.precision;
    settings.groupByColor = wanted.groupByColor;
    settings.sealSeams = wanted.sealSeams;
    const start = performance.now();
    const svg = picture.vectorize(settings);
    return { svg, milliseconds: performance.now() - start };
  } finally {
    settings.free();
  }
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
    } else {
      send({ kind: "done", id, result: convert(data.settings) });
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
