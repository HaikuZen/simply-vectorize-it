// Prova l'applicazione compilata in Chromium. Richiede `npm run build`.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { createServer, type Server } from "node:http";
import type { AddressInfo } from "node:net";
import { tmpdir } from "node:os";
import { extname, join } from "node:path";
import { after, before, beforeEach, test } from "node:test";
import { type Browser, chromium, type Page } from "playwright";

const BASE = "/simply-vectorize-it/";
const web = join(import.meta.dirname, "..");
const root = join(web, "..");
const photo = join(root, "bench/corpus/real/re-denari.jpg");
const types: Record<string, string> = {
  ".html": "text/html",
  ".js": "text/javascript",
  ".css": "text/css",
  ".wasm": "application/wasm",
};

let server: Server;
let browser: Browser;
let page: Page;
let origin: string;
let problems: string[];
let outside: string[];

/** BMP a 24 bit: un colore per pixel, senza compressione. */
function bmp(width: number, height: number, color: (x: number, y: number) => number): Buffer {
  const stride = Math.ceil((width * 3) / 4) * 4;
  const file = Buffer.alloc(54 + stride * height);
  file.write("BM");
  file.writeUInt32LE(file.length, 2);
  file.writeUInt32LE(54, 10);
  file.writeUInt32LE(40, 14);
  file.writeInt32LE(width, 18);
  file.writeInt32LE(-height, 22);
  file.writeUInt16LE(1, 26);
  file.writeUInt16LE(24, 28);
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      file.writeUIntLE(color(x, y), 54 + y * stride + x * 3, 3);
    }
  }
  return file;
}

const flag = bmp(60, 40, (x) => (x < 20 ? 0x008c45 : x < 40 ? 0xffffff : 0xcd212a));
const other = bmp(30, 30, (x, y) => ((x - 15) ** 2 + (y - 15) ** 2 < 100 ? 0x203040 : 0xffffff));
/** Rumore ripetibile: molte regioni, quindi qualche secondo di conversione. */
let seed = 1;
const slow = bmp(1500, 1500, () => {
  seed = (Math.imul(seed, 1103515245) + 12345) >>> 0;
  return (seed >>> 16) & 1 ? 0xffffff : 0x000000;
});

const file = (name: string, buffer: Buffer) => ({ name, mimeType: "", buffer });
const open = (name: string, buffer: Buffer) =>
  page.setInputFiles("#file", file(name, buffer));
const status = (pattern: RegExp) =>
  page.waitForFunction(
    ([source]) => new RegExp(source!).test(document.getElementById("status")!.textContent!),
    [pattern.source],
  );
const converted = () => status(/Convertita in/);
const text = (selector: string) => page.locator(selector).innerText();
async function download(): Promise<{ name: string; svg: string }> {
  const waiting = page.waitForEvent("download");
  await page.click("#download");
  const saved = await waiting;
  return { name: saved.suggestedFilename(), svg: readFileSync(await saved.path(), "utf8") };
}

before(async () => {
  assert.ok(existsSync(join(web, "dist/index.html")), "manca dist/: eseguire npm run build");
  server = createServer((request, response) => {
    const path = new URL(request.url!, "http://localhost").pathname;
    // In una sottocartella, come su GitHub Pages.
    const name = path === BASE ? "index.html" : path.slice(BASE.length);
    const full = join(web, "dist", name);
    if (!path.startsWith(BASE) || !existsSync(full)) return void response.writeHead(404).end();
    response.setHeader("Content-Type", types[extname(name)] ?? "text/plain");
    response.end(readFileSync(full));
  });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  origin = `http://127.0.0.1:${(server.address() as AddressInfo).port}${BASE}`;
  browser = await chromium.launch();
});

after(async () => {
  await browser?.close();
  server?.close();
});

beforeEach(async () => {
  await page?.context().close();
  problems = [];
  outside = [];
  const context = await browser.newContext({ hasTouch: true });
  page = await context.newPage();
  page.setDefaultTimeout(20_000);
  page.on("pageerror", (error) => problems.push(String(error)));
  page.on("console", (message) => {
    if (message.type() === "error") problems.push(message.text());
  });
  page.on("request", (request) => {
    const local = [origin, "blob:", "data:"].some((start) => request.url().startsWith(start));
    if (!local || request.method() !== "GET") outside.push(request.url());
  });
  await page.goto(origin);
});

const clean = () => {
  assert.deepEqual(problems, []);
  assert.deepEqual(outside, []);
};

test("lo sfondo non traspare tra le forme a nessun ingrandimento", async () => {
  // Fasce ondulate che riempiono l'immagine, divise da confini curvi.
  const colors = [0xc03030, 0xe8c040, 0x3080c0, 0xf0f0f0];
  const wave = (x: number, y: number) => y + 9 * Math.sin(x / 11) + 5 * Math.sin((x + y) / 5);
  const bands = bmp(160, 120, (x, y) => colors[Math.floor((wave(x, y) + 20) / 24) % 4]!);
  await open("fasce.bmp", bands);
  await converted();
  const { svg } = await download();
  assert.match(svg, /non-scaling-stroke/);

  const context = await browser.newContext({ viewport: { width: 900, height: 700 } });
  try {
    const view = await context.newPage();
    const source = `data:image/svg+xml;base64,${Buffer.from(svg).toString("base64")}`;
    for (const zoom of [0.25, 0.5, 1, 2, 5, 12]) {
      // Lo stesso disegno su nero e su bianco: dove differisce, si vede lo sfondo.
      const leak = await view.evaluate(
        async ([source, zoom]) => {
          const image = new Image();
          image.src = source;
          await image.decode();
          const [w, h] = [160 * zoom, 120 * zoom];
          const draw = (color: string) => {
            const canvas = new OffscreenCanvas(Math.min(w, 900), Math.min(h, 700));
            const context = canvas.getContext("2d")!;
            context.fillStyle = color;
            context.fillRect(0, 0, w, h);
            context.drawImage(image, 0, 0, w, h);
            return context.getImageData(0, 0, canvas.width, canvas.height).data;
          };
          const [black, white] = [draw("#000"), draw("#fff")];
          return black.reduce((most, v, i) => Math.max(most, white[i]! - v), 0);
        },
        [source, zoom] as const,
      );
      assert.ok(leak < 40, `a ${zoom}× traspare ${leak}/255`);
    }
  } finally {
    await context.close();
  }
  clean();
});

test("apre, converte e scarica lo stesso SVG della riga di comando", async () => {
  await page.setInputFiles("#file", photo);
  await converted();
  const { name, svg } = await download();
  assert.equal(name, "re-denari.svg");

  const folder = mkdtempSync(join(tmpdir(), "svi-"));
  try {
    const out = join(folder, "out.svg");
    const cargo = ["run", "--release", "--locked", "-q", "-p", "svi-cli", "--"];
    execFileSync("cargo", [...cargo, "convert", photo, out], { cwd: root });
    assert.ok(svg === readFileSync(out, "utf8"), "gli SVG sono diversi");
  } finally {
    rmSync(folder, { recursive: true });
  }
  clean();
});

test("i parametri cambiano il risultato e si ripristinano", async () => {
  await open("bandiera.bmp", flag);
  await converted();
  const initial = await download();
  assert.match(await text("#status"), /3 forme.*3 colori/);

  await page.uncheck("[name=auto]");
  await page.locator("[name=colors]").fill("2");
  await status(/2 colori/);
  await page.click("[type=reset]");
  await status(/3 colori/);
  assert.deepEqual(await download(), initial);
  assert.ok(await page.isChecked("[name=auto]"));
  clean();
});

test("il dettaglio si sceglie da solo e si può cambiare", async () => {
  await open("bandiera.bmp", flag);
  await converted();
  assert.match(await text("#detail-note"), /Senza effetto/);

  // Sfumature, trama e contorni scuri: un'immagine dipinta.
  let grain = 7;
  const painted = bmp(200, 200, (x, y) => {
    grain = (Math.imul(grain, 1103515245) + 12345) >>> 0;
    const tone = x % 40 < 5 ? 8 : 120 + 90 * Math.sin(x / 23) * Math.cos(y / 31);
    const level = tone + ((grain >>> 16) % 9) - 4;
    return Math.round(level) * 0x10101;
  });
  await open("dipinto.bmp", painted);
  await page.waitForSelector('#download[download="dipinto.svg"]');
  await page.waitForFunction(
    () => document.querySelector("output[for=detail]")!.textContent === "auto: 70",
  );
  const colors = async () => Number(/(\d+) colori/.exec(await text("#status"))![1]);
  const rich = await colors();
  await page.uncheck("[name=autoDetail]");
  assert.equal(await page.inputValue("[name=detail]"), "70");
  const before = await text("#status");
  await page.locator("[name=detail]").fill("0");
  await page.waitForFunction(
    (before) => /Convertita/.test(document.getElementById("status")!.textContent!) &&
      document.getElementById("status")!.textContent !== before,
    before,
  );
  assert.ok((await colors()) < rich);
  clean();
});

test("le sfumature si possono togliere, e una forma ricolorata le perde", async () => {
  // Un cielo sfumato sopra un prato di un colore solo.
  const level = (y: number) => Math.round(120 + y);
  const sky = bmp(120, 120, (_, y) => (y < 90 ? (level(y) << 16) | (150 << 8) | 220 : 0x208030));
  await open("cielo.bmp", sky);
  await status(/sfumature/);
  const initial = await download();
  const count = (svg: string) => svg.match(/<linearGradient/g)?.length ?? 0;
  assert.equal(count(initial.svg), 1);

  // Il cielo è una forma sola, anche da selezionare e da unire.
  await tap("#source", 60, 45);
  assert.match(await text("#selected"), /10\.?800 px/);
  await page.click("#merge");
  await tap("#source", 60, 110);
  await status(/^1 forme.*1 colori\. Convertita/);
  await page.click("#undo");
  await status(/1 sfumature/);
  assert.deepEqual(await download(), initial);
  // Lo stesso al contrario: il prato si unisce al cielo.
  await tap("#source", 60, 110);
  await page.click("#merge");
  await tap("#source", 60, 45);
  await status(/^1 forme.*1 colori\. Convertita/);
  await page.click("#undo");
  await status(/1 sfumature/);

  await page.uncheck("[name=gradients]");
  await status(/colori\. Convertita/);
  assert.equal(count((await download()).svg), 0);
  assert.ok(Number(/^(\d+) forme/.exec(await text("#status"))![1]) > 5);
  clean();
});

test("zoom e spostamento valgono per entrambi i riquadri", async () => {
  await open("bandiera.bmp", flag);
  await converted();
  const boxes = () =>
    page.evaluate(() =>
      ["#source", "#result"].map((id) => {
        const pane = document.querySelector(id)!.getBoundingClientRect();
        const box = document.querySelector(`${id} > *`)!.getBoundingClientRect();
        return [box.x - pane.x, box.y - pane.y, box.width, box.height].map(Math.round);
      }),
    );
  const same = async () => {
    const [a, b] = await boxes();
    assert.deepEqual(a, b);
    return a!;
  };
  const start = await same();
  await page.click("#zoom-in");
  const larger = await same();
  assert.ok(larger[2]! > start[2]! * 1.4);

  const pane = (await page.locator("#result").boundingBox())!;
  await page.mouse.move(pane.x + 100, pane.y + 100);
  await page.mouse.down();
  await page.mouse.move(pane.x + 130, pane.y + 80, { steps: 3 });
  await page.mouse.up();
  const moved = await same();
  assert.deepEqual([moved[0]! - larger[0]!, moved[1]! - larger[1]!], [30, -20]);

  await page.mouse.wheel(0, -200);
  await page.waitForFunction((width) => {
    return document.querySelector("#source > *")!.getBoundingClientRect().width > width + 5;
  }, moved[2]!);
  await same();

  await page.click("#zoom-fit");
  assert.deepEqual(await same(), start);

  // Due dita che si allontanano.
  const touch = await page.context().newCDPSession(page);
  const fingers = (type: string, ...xs: number[]) =>
    touch.send("Input.dispatchTouchEvent", {
      type: type as "touchStart",
      touchPoints: xs.map((x, id) => ({ x: pane.x + x, y: pane.y + 100, id })),
    });
  await fingers("touchStart", 100, 150);
  await fingers("touchMove", 75, 175);
  await fingers("touchEnd");
  await page.waitForFunction((width) => {
    return document.querySelector("#source > *")!.getBoundingClientRect().width > width * 1.8;
  }, start[2]!);
  await same();

  await page.focus("#source");
  await page.keyboard.press("0");
  assert.deepEqual(await same(), start);
  clean();
});

/** Tocca il punto dell'immagine indicato, in un riquadro. */
async function tap(pane: string, x: number, y: number): Promise<void> {
  const box = (await page.locator(`${pane} > *`).first().boundingBox())!;
  const scale = box.width / Number.parseInt(await text("#source-info"), 10);
  await page.mouse.click(box.x + x * scale, box.y + y * scale);
}

test("si uniscono forme e colori, con annulla e ripeti", async () => {
  await open("bandiera.bmp", flag);
  await converted();
  const initial = await download();
  assert.equal(await page.locator(".swatch").count(), 3);

  // Forma con forma: il verde prende il rosso, ma non lo tocca.
  await tap("#source", 10, 20);
  assert.match(await text("#selected"), /Forma #008c45, 800 px/);
  assert.equal(await page.locator("#result .veil").count(), 1);
  await page.click("#merge");
  await tap("#result", 50, 20);
  await status(/3 forme.*2 colori/);
  assert.ok(!(await download()).svg.includes("#008c45"));

  // Poi il bianco: resta una forma sola.
  await tap("#result", 30, 20);
  await page.click("#merge");
  await page.click(".swatch >> nth=0");
  await status(/1 forme.*1 colori/);
  assert.match(await text("#selected"), /2\.?400 px/);

  await page.keyboard.press("Control+z");
  await status(/3 forme.*2 colori/);
  await page.click("#undo");
  await status(/3 forme.*3 colori/);
  assert.deepEqual(await download(), initial);
  assert.ok(await page.isDisabled("#undo"));
  await page.keyboard.press("Control+Shift+z");
  await status(/3 forme.*2 colori/);
  clean();
});

test("si cambia un colore, si rende trasparente e si eliminano le modifiche", async () => {
  await open("bandiera.bmp", flag);
  await converted();
  const initial = await download();
  await page.click(".swatch[aria-label^='#ffffff']");
  assert.ok(await page.isVisible("#pick-color"));
  await page.fill("#pick-color", "#123456");
  await page.waitForSelector(".swatch[aria-label^='#123456'][aria-pressed=true]");
  await page.waitForSelector("#clear:enabled");
  assert.match((await download()).svg, /#123456/);

  await page.click("#clear");
  await status(/2 forme.*2 colori/);
  assert.doesNotMatch((await download()).svg, /#123456|#ffffff/);

  // I parametri del disegno restano liberi, quelli della segmentazione no.
  assert.ok(await page.isDisabled("[name=minArea]"));
  await page.locator("[name=tolerance]").fill("2");
  await converted();
  assert.ok(await page.isVisible("#locked"));
  await page.click("[type=reset]");
  await status(/2 forme.*2 colori/);
  await page.click("#discard");
  await status(/3 forme.*3 colori/);
  assert.deepEqual(await download(), initial);
  assert.ok(await page.isEnabled("[name=minArea]"));

  // Una nuova immagine comincia senza modifiche né cronologia.
  await open("cerchio.bmp", other);
  await page.waitForSelector('#download[download="cerchio.svg"]');
  assert.ok(await page.isDisabled("#undo"));
  assert.equal(await page.locator(".veil").count(), 0);
  clean();
});

test("si seleziona da tastiera, e trascinare non seleziona", async () => {
  await open("cerchio.bmp", other);
  await converted();
  const pane = (await page.locator("#result").boundingBox())!;
  await page.mouse.move(pane.x + 100, pane.y + 100);
  await page.mouse.down();
  await page.mouse.move(pane.x + 140, pane.y + 100, { steps: 4 });
  await page.mouse.up();
  assert.ok(await page.isHidden("#selection"));
  await page.focus("#result");
  await page.keyboard.press("0");
  await page.keyboard.press("Enter");
  assert.match(await text("#selected"), /Forma #203040/);
  await page.keyboard.press("Escape");
  assert.ok(await page.isHidden("#selection"));
  clean();
});

test("un file non valido dà un errore e lascia aperta l'immagine precedente", async () => {
  await open("rotto.png", Buffer.from("non sono un'immagine"));
  await status(/Immagine non aperta/);
  assert.ok(await page.isVisible("#empty"));

  await open("bandiera.bmp", flag);
  await converted();
  await open("troncato.bmp", flag.subarray(0, 200));
  await status(/Immagine non aperta/);
  assert.equal(await text("#source-info"), "60 × 40");
  await page.uncheck("[name=auto]");
  await converted();
  assert.deepEqual(outside, []);
});

test("le note di licenza sono raggiungibili", async () => {
  const link = await page.getAttribute("footer a", "href");
  for (const name of [link!, "rust-library.html"]) {
    const response = await page.request.get(new URL(name, origin).href);
    assert.equal(response.status(), 200);
    assert.match(await response.text(), /Permission is hereby granted/);
  }
});

test("un'immagine oltre i limiti è rifiutata", async () => {
  await open("lunga.bmp", bmp(8193, 1, () => 0));
  await status(/Immagine non aperta/);
  assert.ok(await page.isVisible("#empty"));
});

test("una conversione lunga non blocca la pagina e si interrompe", async () => {
  await open("rumore.bmp", slow);
  await page.waitForSelector("#cancel:visible");
  await page.click("#zoom-in");
  await page.click("#cancel");
  await status(/Interrotta/);
  assert.ok(await page.isHidden("#progress"));
  assert.equal(await page.getAttribute("#download", "href"), null);

  // Una nuova immagine durante la conversione la sostituisce.
  await page.click("[type=reset]");
  await page.waitForSelector("#cancel:visible");
  await open("cerchio.bmp", other);
  await converted();
  assert.equal(await text("#source-info"), "30 × 30");
  assert.match((await download()).svg, /<circle/);
  clean();
});

test("accetta file trascinati e incollati", async () => {
  for (const [kind, name] of [
    ["drop", "trascinata.bmp"],
    ["paste", "incollata.bmp"],
  ] as const) {
    await page.evaluate(
      ([kind, name, bytes]) => {
        const data = new DataTransfer();
        data.items.add(new File([Uint8Array.from(bytes)], name));
        const options = { bubbles: true, cancelable: true };
        document.body.dispatchEvent(
          kind === "drop"
            ? new DragEvent(kind, { ...options, dataTransfer: data })
            : new ClipboardEvent(kind, { ...options, clipboardData: data }),
        );
      },
      [kind, name, [...other]] as const,
    );
    await page.waitForSelector(`#download[download="${name.replace("bmp", "svg")}"]`);
  }
  clean();
});
