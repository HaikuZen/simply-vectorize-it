// Messaggi tra la pagina e il worker.

export interface Settings {
  /** `null` lo stima dall'immagine. */
  colors: number | null;
  minArea: number;
  tolerance: number;
  precision: number;
  groupByColor: boolean;
  sealSeams: boolean;
}

export interface Opened {
  width: number;
  height: number;
  rgba: Uint8Array<ArrayBuffer>;
  defaults: Settings;
}

export interface Converted {
  svg: string;
  milliseconds: number;
}

export type Request =
  | { kind: "start"; module: WebAssembly.Module }
  | { kind: "open"; id: number; file: ArrayBuffer }
  | { kind: "convert"; id: number; settings: Settings };

export type Response =
  | { kind: "done"; id: number; result: Opened | Converted }
  /** `fatal`: il WASM si è interrotto e il worker va sostituito. */
  | { kind: "failed"; id: number; message: string; fatal: boolean };
