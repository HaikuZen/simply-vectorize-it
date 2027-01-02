// Ciclo di vita del worker. Una conversione in WASM non si può fermare
// dall'interno: per interromperla si sostituisce il worker.
import type { Converted, Crop, Edits, Framed, Opened, Request, Response, Settings } from "./protocol.ts";

/** La richiesta è stata annullata o sostituita da una più recente. */
export class Cancelled extends Error {}

interface Pending {
  id: number;
  resolve(result: Opened | Framed | Converted): void;
  reject(error: Error): void;
}

export class Converter {
  #module: Promise<WebAssembly.Module>;
  #script: string;
  #worker: Worker | undefined;
  #pending: Pending | undefined;
  #file: ArrayBuffer | undefined;
  #crop: Crop | null = null;
  /** Il worker attuale ha già decodificato e ritagliato `#file`. */
  #loaded = false;
  #next = 0;
  #turn = 0;

  constructor(wasm: string, script: string) {
    this.#script = script;
    this.#module = compile(wasm);
    // L'errore emerge alla prima richiesta, non come promessa non gestita.
    this.#module.catch(() => {});
  }

  /** Decodifica un file, che diventa quello delle conversioni successive. */
  async open(file: ArrayBuffer): Promise<Opened> {
    this.cancel();
    // Se il nuovo file non è valido resta quello precedente, da rileggere.
    this.#loaded = false;
    const opened = await this.#open(file, this.#turn);
    this.#file = file;
    this.#crop = null;
    this.#loaded = true;
    return opened;
  }

  /** Ritaglia l'ultimo file aperto: vale per le conversioni successive. */
  async crop(crop: Crop | null): Promise<Framed> {
    this.cancel();
    const turn = this.#turn;
    await this.#load(turn);
    const framed = await this.#call<Framed>((id) => ({ kind: "crop", id, crop }), turn);
    this.#crop = crop;
    return framed;
  }

  /** Converte l'ultimo file aperto, annullando la conversione in corso. */
  async convert(settings: Settings, edits: Edits): Promise<Converted> {
    this.cancel();
    const turn = this.#turn;
    await this.#load(turn);
    return this.#call<Converted>((id) => ({ kind: "convert", id, settings, edits }), turn);
  }

  cancel(): void {
    this.#turn++;
    if (this.#pending) this.#stop(new Cancelled());
  }

  #open(file: ArrayBuffer, turn: number): Promise<Opened> {
    return this.#call<Opened>((id) => ({ kind: "open", id, file }), turn);
  }

  /** Un worker nuovo non conosce ancora l'immagine né il suo ritaglio. */
  async #load(turn: number): Promise<void> {
    if (!this.#file) throw new Error("nessuna immagine aperta");
    if (this.#loaded) return;
    await this.#open(this.#file, turn);
    const crop = this.#crop;
    if (crop) await this.#call<Framed>((id) => ({ kind: "crop", id, crop }), turn);
    this.#loaded = true;
  }

  async #call<T extends Opened | Framed | Converted>(
    request: (id: number) => Request,
    turn: number,
  ): Promise<T> {
    const module = await this.#module;
    // Nell'attesa può essere arrivata una richiesta più recente.
    if (turn !== this.#turn) throw new Cancelled();
    const worker = (this.#worker ??= this.#start(module));
    const id = this.#next++;
    return new Promise((resolve, reject) => {
      this.#pending = { id, resolve: resolve as Pending["resolve"], reject };
      worker.postMessage(request(id));
    });
  }

  #start(module: WebAssembly.Module): Worker {
    const worker = new Worker(this.#script, { type: "module" });
    worker.addEventListener("message", ({ data }: MessageEvent<Response>) => {
      const pending = this.#pending;
      if (worker !== this.#worker || pending?.id !== data.id) return;
      if (data.kind === "done") {
        this.#pending = undefined;
        pending.resolve(data.result);
      } else if (data.fatal) {
        this.#stop(new Error(data.message));
      } else {
        this.#pending = undefined;
        pending.reject(new Error(data.message));
      }
    });
    worker.addEventListener("error", (event) => {
      event.preventDefault();
      if (worker === this.#worker) this.#stop(new Error("il convertitore non si è avviato"));
    });
    worker.postMessage({ kind: "start", module } satisfies Request);
    return worker;
  }

  #stop(reason: Error): void {
    this.#worker?.terminate();
    this.#worker = undefined;
    this.#loaded = false;
    const pending = this.#pending;
    this.#pending = undefined;
    pending?.reject(reason);
  }
}

async function compile(url: string): Promise<WebAssembly.Module> {
  const response = await fetch(url);
  if (!response.ok) throw new Error(`impossibile caricare il convertitore (${response.status})`);
  // Non tutti i server dichiarano il tipo richiesto da `compileStreaming`.
  try {
    return await WebAssembly.compile(await response.arrayBuffer());
  } catch (error) {
    // Mancano le istruzioni vettoriali.
    if (!(error instanceof WebAssembly.CompileError)) throw error;
    throw new Error("il browser è troppo vecchio: servono Chrome 91, Firefox 114 o Safari 16.4");
  }
}
