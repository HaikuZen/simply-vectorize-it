// Messaggi tra la pagina e il worker.

export interface Settings {
  /** `null` lo stima dall'immagine. */
  colors: number | null;
  minArea: number;
  /** Da 0 a 100; `null` lo sceglie dall'immagine. */
  detail: number | null;
  tolerance: number;
  precision: number;
  groupByColor: boolean;
  sealSeams: boolean;
  gradients: boolean;
  /** Foto di un disegno su carta. */
  paper: boolean;
  /** Disegno a sole linee, per un plotter. Le misure sono in millimetri. */
  plotter: boolean;
  plotWidth: number;
  pen: number;
  /** Oltre questa larghezza una linea diventa un contorno. */
  maxLine: number;
  /** `none`, `lines` o `cross`. */
  hatch: string;
  hatchStep: number;
  hatchAngle: number;
}

/** Misure di un disegno per plotter. */
export interface Plot {
  /** Millimetri con la penna abbassata e alzata. */
  drawn: number;
  travel: number;
  strokes: number;
  segments: number;
  pens: number;
}

export interface Framed {
  width: number;
  height: number;
  rgba: Uint8Array<ArrayBuffer>;
}

export interface Opened extends Framed {
  /** Angoli del foglio, se ne riconosce uno: `x` e `y` di ciascuno. */
  sheet: number[] | null;
  defaults: Settings;
}

/** Area da raddrizzare, sull'immagine di partenza. */
export interface Crop {
  /** `x` e `y` dei quattro angoli, in senso orario da quello in alto a sinistra. */
  corners: number[];
  /** Quarti di giro in senso orario, dopo il ritaglio. */
  turns: number;
}

/** Divisione dell'immagine in regioni, numerate da 1. */
export interface Parts {
  /** Lato di un pixel dell'immagine in `labels`: 2 per i tratteggi fitti su carta, altrimenti 1. */
  scale: number;
  /** Regione di ogni pixel, riga per riga. */
  labels: Uint32Array<ArrayBuffer>;
  /** Indice nella palette di ogni regione. */
  colors: Uint16Array<ArrayBuffer>;
  /** Quattro byte RGBA per colore. */
  palette: Uint8Array<ArrayBuffer>;
}

/** Modifiche alla segmentazione. Non si cambiano sul posto. */
export interface Edits {
  /** `null` lascia quella di partenza. */
  readonly palette: Uint8Array<ArrayBuffer> | null;
  /** Nuovo indice nella palette per alcune regioni. */
  readonly regions: ReadonlyMap<number, number>;
}

export interface Converted {
  svg: string;
  milliseconds: number;
  /** Dettaglio usato; `null` se per questa immagine non ha effetto. */
  detail: number | null;
  /** La foto di un foglio, e il foglio è stato trovato. */
  onPaper: boolean;
  /** Presente quando la segmentazione è stata ricalcolata. */
  parts: Parts | undefined;
  /** Per ogni regione, quella disegnata a cui appartiene dopo le modifiche. */
  groups: Uint32Array<ArrayBuffer>;
  /** `null` se il disegno non è per un plotter. */
  plot: Plot | null;
}

export type Request =
  | { kind: "start"; module: WebAssembly.Module }
  | { kind: "open"; id: number; file: ArrayBuffer }
  /** Sostituisce il ritaglio precedente; `null` riprende l'immagine intera. */
  | { kind: "crop"; id: number; crop: Crop | null }
  | { kind: "convert"; id: number; settings: Settings; edits: Edits };

export type Response =
  | { kind: "done"; id: number; result: Opened | Framed | Converted }
  /** `fatal`: il WASM si è interrotto e il worker va sostituito. */
  | { kind: "failed"; id: number; message: string; fatal: boolean };
