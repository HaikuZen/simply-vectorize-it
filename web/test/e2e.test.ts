// Prova l'applicazione compilata. Richiede `npm run build`.
// BROWSER sceglie il motore: chromium (predefinito), firefox o webkit.
// BROWSER_PATH usa un eseguibile già installato.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createServer, type Server } from "node:http";
import type { AddressInfo } from "node:net";
import { tmpdir } from "node:os";
import { extname, join } from "node:path";
import { after, before, beforeEach, test } from "node:test";
import { type Browser, type BrowserContext, chromium, firefox, type Page, webkit } from "playwright";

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

const engines = { chromium, firefox, webkit };
const engine = (process.env.BROWSER ?? "chromium") as keyof typeof engines;
assert.ok(engine in engines, `BROWSER sconosciuto: ${engine}`);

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
  // Firefox numera i file con lo stesso nome già nella sua cartella.
  const name = saved.suggestedFilename().replace(/\(\d+\)(?=\.svg$)/, "");
  return { name, svg: readFileSync(await saved.path(), "utf8") };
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
  const executablePath = process.env.BROWSER_PATH;
  browser = await engines[engine].launch({
    ...(executablePath && { executablePath }),
    // Un Firefox normale si guida in un altro modo da quello di Playwright.
    ...(executablePath && engine === "firefox" && { channel: "moz-firefox" }),
  });
});

after(async () => {
  await browser?.close();
  server?.close();
});

beforeEach(async () => {
  await page?.context().close();
  problems = [];
  outside = [];
  await prepare(await browser.newContext({ hasTouch: true }));
});

async function prepare(context: BrowserContext): Promise<void> {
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
}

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
      // Su un canvas Firefox assottiglia i tratti: serve una vera schermata.
      const shots: string[] = [];
      for (const color of ["#000", "#fff"]) {
        await view.setContent(
          `<body style="margin:0;overflow:hidden;background:${color}">` +
            `<img style="display:block;width:${160 * zoom}px" src="${source}">`,
        );
        await view.evaluate(() => document.images[0]!.decode());
        const clip = { x: 0, y: 0, width: Math.min(160 * zoom, 900), height: Math.min(120 * zoom, 700) };
        shots.push((await view.screenshot({ clip, scale: "css" })).toString("base64"));
      }
      const leak = await view.evaluate(async (shots) => {
        const read = async (shot: string) => {
          const image = new Image();
          image.src = `data:image/png;base64,${shot}`;
          await image.decode();
          const canvas = document.createElement("canvas");
          canvas.width = image.width;
          canvas.height = image.height;
          const context = canvas.getContext("2d")!;
          context.drawImage(image, 0, 0);
          return context.getImageData(0, 0, canvas.width, canvas.height).data;
        };
        const [black, white] = [await read(shots[0]!), await read(shots[1]!)];
        return black.reduce((most, v, i) => Math.max(most, white[i]! - v), 0);
      }, shots);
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

test("un browser senza le istruzioni necessarie lo dice", async () => {
  const old = await browser.newPage();
  // Un modulo non valido dà lo stesso errore di istruzioni sconosciute.
  await old.route("**/svi.wasm*", (route) =>
    route.fulfill({ contentType: "application/wasm", body: Buffer.from("vecchio") }));
  await old.goto(origin);
  await old.setInputFiles("#file", file("bandiera.bmp", flag));
  await old.waitForFunction(() =>
    /troppo vecchio.*Safari 16\.4/.test(document.body.textContent!));
  await old.close();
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
  // Le sfumature prenderebbero il posto di quasi tutti i colori da contare.
  const shaded = await text("#status");
  await page.uncheck("[name=gradients]");
  await page.waitForFunction(
    (before) => /Convertita/.test(document.getElementById("status")!.textContent!) &&
      document.getElementById("status")!.textContent !== before,
    shaded,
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
  await page.check("[name=gradients]");
  clean();
});

test("la foto di un disegno su carta perde luce e tavolo", async () => {
  // Un foglio più chiaro a sinistra, su un tavolo marrone, con un anello blu.
  const sheet = bmp(240, 200, (x, y) => {
    const light = 1 - x / 600;
    const tone = (c: number) => Math.round(c * light);
    const rgb = (r: number, g: number, b: number) => (tone(r) << 16) | (tone(g) << 8) | tone(b);
    if (x < 14 || y < 14 || x > 225 || y > 185) return rgb(130, 90, 50);
    const ring = Math.abs(Math.hypot(x - 120, y - 100) - 45) < 4;
    return ring ? rgb(40, 60, 140) : rgb(235, 232, 225);
  });
  await open("foglio.bmp", sheet);
  await page.waitForSelector('#download[download="foglio.svg"]');
  await page.check("[name=paper]");
  await status(/^3 forme.*, 2 colori\. /);
  assert.match((await download()).svg, /fill="#fff(fff)?"/);
  assert.ok(await page.isDisabled("[name=gradients]"));
  assert.match(await text("#paper-note"), /pochi inchiostri/);
  await page.uncheck("[name=paper]");
  await status(/(?<!, 2) colori/);
  assert.ok(await page.isEnabled("[name=gradients]"));
  clean();
});

test("un disegno per plotter ha sole linee, come da riga di comando", async () => {
  // `fill` non svuota i campi numerici nel Firefox normale.
  const write = (name: string, value: string) =>
    page.locator(`[name=${name}]`).evaluate((input: HTMLInputElement, value) => {
      input.value = value;
      input.dispatchEvent(new Event("input", { bubbles: true }));
    }, value);
  await open("vela.bmp", flag);
  await page.waitForSelector('#download[download="vela.svg"]');
  assert.ok(await page.isHidden("[name=plotWidth]"));
  await page.check("[name=plotter]");
  // Due fasce da 66,7 × 133,3 mm: il bianco in mezzo è la carta.
  await status(/^0,8 m di linee, .* 2 alzate, 2 penne\. Convertita/);
  assert.ok(await page.isDisabled("[name=gradients]"));
  assert.ok(await page.isDisabled("[name=hatchStep]"));
  await page.selectOption("[name=hatch]", "lines");
  await status(/^\d{2},.* m di linee/);
  await write("plotWidth", "90");
  await write("pen", "0.3");
  await status(/^[1-9],.* m di linee/);
  const { svg } = await download();
  assert.match(svg, /width="90mm" height="60mm"/);
  const folder = mkdtempSync(join(tmpdir(), "svi-"));
  try {
    const [from, to] = [join(folder, "a.bmp"), join(folder, "a.svg")];
    writeFileSync(from, flag);
    const options = ["--plotter", "--hatch", "lines", "--width-mm", "90", "--pen", "0.3"];
    execFileSync(join(root, "target/release/svi"), ["convert", from, to, ...options]);
    assert.equal(svg, readFileSync(to, "utf8"));
  } finally {
    rmSync(folder, { recursive: true });
  }
  // Una fascia resa trasparente non si disegna.
  const shown = (await page.locator("#result img").boundingBox())!;
  await page.mouse.click(shown.x + 0.15 * shown.width, shown.y + 0.5 * shown.height);
  await page.click("#whole");
  await page.click("#clear");
  await status(/ 1 penna\. /);
  await page.click("#undo");
  await status(/ 2 penne\. /);
  // Una misura non ammessa è un errore, non un disegno diverso.
  await write("pen", "");
  await status(/spessore della penna va da 0,05 a 5 mm/);
  assert.equal(problems.splice(0).length, 1);
  await write("pen", "0.5");
  await converted();
  await page.uncheck("[name=plotter]");
  await status(/3 forme/);
  clean();
});

test("un tratteggio fitto si modifica come ogni altro disegno", async () => {
  // Un reticolo fitto e, sotto, una barra piena: le etichette hanno lati doppi.
  const hatched = bmp(240, 200, (x, y) => {
    const wide = x >= 60 && x < 180;
    const crossed = wide && y >= 50 && y < 130 && (x % 4 === 0 || y % 4 === 0);
    return crossed || (wide && y >= 145 && y < 155) ? 0x283c8c : 0xebe8e1;
  });
  await open("reticolo.bmp", hatched);
  await page.waitForSelector('#download[download="reticolo.svg"]');
  const shown = page.locator("#result img");
  const before = await shown.getAttribute("src");
  await page.check("[name=paper]");
  await page.waitForFunction(
    (before) => document.querySelector("#result img")?.getAttribute("src") !== before,
    before,
  );
  assert.match((await download()).svg, /width="240" height="200" viewBox="0 0 480 400"/);
  // Si tocca la barra: il velo copre l'immagine e lascia scoperta solo lei.
  const drawn = (await shown.boundingBox())!;
  await page.mouse.click(drawn.x + 0.5 * drawn.width, drawn.y + 0.75 * drawn.height);
  const veil = page.locator("#result .veil");
  const cover = (await veil.boundingBox())!;
  for (const side of ["x", "y", "width", "height"] as const) {
    assert.ok(Math.abs(cover[side] - drawn[side]) < 1, side);
  }
  const clear = await veil.evaluate((canvas: HTMLCanvasElement) => {
    const { width, height } = canvas;
    const { data } = canvas.getContext("2d")!.getImageData(0, 0, width, height);
    const found = [width, height, 0, 0];
    for (let i = 0; i < width * height; i++) {
      if (data[4 * i + 3] !== 0) continue;
      const [x, y] = [i % width, Math.floor(i / width)];
      found[0] = Math.min(found[0]!, x);
      found[1] = Math.min(found[1]!, y);
      found[2] = Math.max(found[2]!, x + 1);
      found[3] = Math.max(found[3]!, y + 1);
    }
    return found;
  });
  [120, 290, 360, 310].forEach((v, i) => assert.ok(Math.abs(clear[i]! - v) <= 2, String(clear)));
  clean();
});

test("una sfera sfumata è una forma sola", async () => {
  const ball = bmp(120, 120, (x, y) => {
    if (Math.hypot(x - 59.5, y - 59.5) > 50) return 0xffffff;
    const far = Math.hypot(x - 45, y - 40);
    return ((250 - 1.6 * far) << 16) | ((200 - 1.5 * far) << 8) | (90 - 0.5 * far);
  });
  await open("sfera.bmp", ball);
  await status(/^2 forme.*1 sfumature/);
  assert.match((await download()).svg, /<radialGradient/);
  // Si seleziona tutta insieme.
  await tap("#source", 60, 60);
  assert.match(await text("#selected"), /7\.?[89]\d\d px/);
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
  const fingers = await touch();
  await fingers("Start", [pane.x + 100, pane.y + 100], [pane.x + 150, pane.y + 100]);
  await fingers("Move", [pane.x + 75, pane.y + 100], [pane.x + 175, pane.y + 100]);
  await fingers("End");
  await page.waitForFunction((width) => {
    return document.querySelector("#source > *")!.getBoundingClientRect().width > width * 1.8;
  }, start[2]!);
  await same();

  await page.focus("#source");
  await page.keyboard.press("0");
  assert.deepEqual(await same(), start);
  clean();
});

type Fingers = (type: "Start" | "Move" | "End", ...at: [number, number][]) => Promise<void>;

/**
 * Dita sul riquadro del risultato. Solo Chromium le simula davvero; altrove gli
 * stessi eventi arrivano alla pagina da uno script.
 */
async function touch(): Promise<Fingers> {
  if (engine === "chromium") {
    const session = await page.context().newCDPSession(page);
    return async (type, ...at) => {
      const touchPoints = at.map(([x, y], id) => ({ x, y, id }));
      await session.send("Input.dispatchTouchEvent", { type: `touch${type}`, touchPoints });
    };
  }
  let down = 0;
  return async (type, ...at) => {
    if (type === "Start") down = at.length;
    const points = type === "End" ? Array.from({ length: down }, () => [0, 0]) : at;
    await page.locator("#result").evaluate(
      (pane, [name, points]) => {
        // Non si può catturare un puntatore che non esiste.
        pane.setPointerCapture = () => {};
        for (const [pointerId, [clientX, clientY]] of points.entries()) {
          const init = { pointerId, clientX, clientY, pointerType: "touch", bubbles: true };
          pane.dispatchEvent(new PointerEvent(name, init));
        }
      },
      [{ Start: "pointerdown", Move: "pointermove", End: "pointerup" }[type], points] as const,
    );
  };
}

/** Tocco vero, tranne in Firefox che da computer non ne riceve. */
const touched = (selector: string) =>
  engine === "firefox" ? page.click(selector) : page.locator(selector).tap();

/** Tocca il punto dell'immagine indicato, in un riquadro. */
async function tap(pane: string, x: number, y: number, finger = false): Promise<void> {
  const box = (await page.locator(`${pane} > *`).first().boundingBox())!;
  const scale = box.width / Number.parseInt(await text("#source-info"), 10);
  const at = [box.x + x * scale, box.y + y * scale] as const;
  await (finger && engine !== "firefox" ? page.touchscreen.tap(...at) : page.mouse.click(...at));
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

test("accetta file trascinati", async () => {
  await page.evaluate((bytes) => {
    const dataTransfer = new DataTransfer();
    dataTransfer.items.add(new File([Uint8Array.from(bytes)], "trascinata.bmp"));
    const options = { bubbles: true, cancelable: true, dataTransfer };
    document.body.dispatchEvent(new DragEvent("drop", options));
  }, [...other]);
  await page.waitForSelector('#download[download="trascinata.svg"]');
  clean();
});

test("accetta immagini incollate", async () => {
  if (engine !== "chromium") {
    // Senza schermo gli altri motori non passano le immagini degli appunti.
    await page.evaluate((bytes) => {
      const event = new ClipboardEvent("paste", { bubbles: true });
      const files = [new File([Uint8Array.from(bytes)], "incollata.bmp")];
      Object.defineProperty(event, "clipboardData", { value: { files } });
      document.body.dispatchEvent(event);
    }, [...other]);
    await page.waitForSelector('#download[download="incollata.svg"]');
    return clean();
  }
  await page.context().grantPermissions(["clipboard-read", "clipboard-write"]);
  await page.evaluate(() => {
    const canvas = document.createElement("canvas");
    [canvas.width, canvas.height] = [40, 30];
    const context = canvas.getContext("2d")!;
    context.fillRect(10, 10, 10, 10);
    // Copiare richiede un gesto dell'utente.
    document.addEventListener("click", async () => {
      const image = new Promise<Blob>((done) => canvas.toBlob((blob) => done(blob!)));
      await navigator.clipboard.write([new ClipboardItem({ "image/png": image })]);
      document.body.dataset.copied = "";
    });
  });
  await page.click("h1");
  await page.waitForSelector("body[data-copied]");
  await page.keyboard.press("ControlOrMeta+v");
  await converted();
  assert.equal(await text("#source-info"), "40 × 30");
  clean();
});

test("si scelgono più forme, e si uniscono in un passaggio solo", async () => {
  await open("bandiera.bmp", flag);
  await converted();
  const initial = await download();
  await tap("#source", 10, 20);
  await page.click("#add");
  await tap("#source", 50, 20);
  assert.match(await text("#selected"), /2 forme, 1\.?600 px/);
  // Un secondo tocco la toglie.
  await tap("#source", 50, 20);
  assert.match(await text("#selected"), /Forma #008c45, 800 px/);
  await tap("#source", 50, 20);
  await tap("#source", 30, 20);
  assert.match(await text("#selected"), /3 forme, 2\.?400 px/);
  await page.click("#together");
  await status(/1 forme.*1 colori/);
  assert.match(await text("#selected"), /Forma #008c45, 2\.?400 px/);
  await page.click("#undo");
  await status(/3 forme.*3 colori/);
  assert.deepEqual(await download(), initial);

  // Più forme insieme verso una destinazione.
  await page.keyboard.press("Escape");
  await tap("#source", 10, 20);
  await page.click("#add");
  await tap("#source", 50, 20);
  await page.click("#merge");
  await tap("#source", 30, 20);
  await status(/1 forme.*1 colori/);
  assert.match((await download()).svg, /#ffffff/);
  clean();
});

test("un dito sceglie le forme minuscole solo ingrandendo o passandole in rassegna", async () => {
  await open(
    "punto.bmp",
    bmp(300, 300, (x, y) => (Math.max(Math.abs(x - 150), Math.abs(y - 150)) < 3 ? 0xcd212a : 0xffffff)),
  );
  await converted();
  const dot = /Forma #cd212a, 25 px/;
  const fingers = await touch();
  const touchDot = async () => {
    const box = (await page.locator("#result > *").first().boundingBox())!;
    const at: [number, number] = [box.x + box.width * 0.5017, box.y + box.height * 0.5017];
    await fingers("Start", at);
    await fingers("End");
  };
  // Il mouse prende ciò che indica.
  await tap("#result", 150.5, 150.5);
  assert.match(await text("#selected"), dot);
  await page.click("#deselect");

  await touchDot();
  assert.match(await text("#selected"), /Forma #ffffff/);
  assert.equal(await text("#next"), "Altra forma vicina (1/2)");
  await page.click("#next");
  assert.match(await text("#selected"), dot);
  await page.click("#next");
  assert.match(await text("#selected"), /Forma #ffffff/);

  for (let i = 0; i < 5; i++) await page.click("#zoom-in");
  await touchDot();
  assert.match(await text("#selected"), dot);
  clean();
});

test("da telefono si apre, si tocca, si unisce e si scarica", async () => {
  await page.context().close();
  const context = await browser.newContext({
    viewport: { width: 375, height: 600 },
    deviceScaleFactor: 2,
    hasTouch: true,
    // Firefox non simula il resto di un telefono.
    ...(engine !== "firefox" && { isMobile: true }),
  });
  await prepare(context);
  if (engine === "firefox") {
    await open("bandiera.bmp", flag);
  } else {
    const chooser = page.waitForEvent("filechooser");
    await touched("label.button");
    await (await chooser).setFiles(file("bandiera.bmp", flag));
  }
  await converted();
  const wide = await page.evaluate(() => document.documentElement.scrollWidth - innerWidth);
  assert.equal(wide, 0, "la pagina è più larga dello schermo");
  const shown = (await page.locator("#result").boundingBox())!;
  assert.ok(shown.x >= 0 && shown.x + shown.width <= 375, "il riquadro esce dallo schermo");

  // Un riquadro alla volta; una scelta riporta al risultato, dove si vede.
  assert.ok(await page.isHidden("#source"));
  await touched("#original");
  await page.locator("#source").scrollIntoViewIfNeeded();
  assert.ok((await page.isVisible("#source")) && (await page.isHidden("#result")));
  await tap("#source", 50, 20, true);
  assert.ok((await page.isVisible("#result")) && (await page.isHidden("#source")));
  await touched("#deselect");
  await page.locator("#result").scrollIntoViewIfNeeded();

  await tap("#result", 10, 20, true);
  assert.match(await text("#selected"), /Forma #008c45, 800 px/);
  await touched("#merge");
  await page.locator("#result").scrollIntoViewIfNeeded();
  await tap("#result", 50, 20, true);
  await status(/3 forme.*2 colori/);
  await touched("#undo");
  await status(/3 forme.*3 colori/);
  assert.equal((await download()).name, "bandiera.svg");

  if (engine === "chromium") {
    // Un dito scorre la pagina se l'immagine è intera, altrimenti la sposta.
    const fingers = await touch();
    const swipe = async () => {
      const pane = (await page.locator("#result").boundingBox())!;
      // Sopra la barra di stato, che resta in fondo allo schermo.
      const [x, y] = [pane.x + 150, pane.y + 90];
      await fingers("Start", [x, y]);
      for (const step of [20, 40, 60, 80]) await fingers("Move", [x, y - step]);
      await fingers("End");
    };
    await page.evaluate(() => scrollTo(0, 0));
    await swipe();
    await page.waitForFunction(() => scrollY > 30);
    await touched("#zoom-in");
    await page.evaluate(async () => {
      scrollTo(0, 0);
      // Il browser applica il nuovo comportamento del tocco quando ridisegna.
      for (let i = 0; i < 3; i++) await new Promise(requestAnimationFrame);
    });
    const before = (await page.locator("#result > *").first().boundingBox())!;
    await swipe();
    const after = (await page.locator("#result > *").first().boundingBox())!;
    assert.ok(after.y < before.y - 30);
    assert.equal(await page.evaluate(() => scrollY), 0);
  }
  clean();
});

/** Foglio di sbieco su un tavolo, con una macchia d'inchiostro. */
const SHEET = [[70, 40], [270, 30], [300, 220], [30, 200]] as const;
const onSheet = (x: number, y: number) =>
  SHEET.every(([ax, ay], i) => {
    const [bx, by] = SHEET[(i + 1) % 4]!;
    return (bx - ax) * (y + 0.5 - ay) - (by - ay) * (x + 0.5 - ax) > 0;
  });
const sheet = bmp(330, 250, (x, y) => {
  if (!onSheet(x, y)) return 0x8a5a30;
  return (x - 130) ** 2 + (y - 110) ** 2 < 900 ? 0x203080 : 0xf0eee8;
});

const corner = (index: number) => page.locator(".corner").nth(index);
/** Attende il risultato per un'immagine con queste misure. */
const framed = (size: RegExp) =>
  page.waitForFunction(
    ([source]) =>
      new RegExp(source!).test(document.getElementById("source-info")!.textContent!) &&
      document.getElementById("cropper")!.hidden &&
      document.getElementById("download")!.hasAttribute("href"),
    [size.source],
  );
/** Posizione di un angolo sull'immagine intera. */
const cornerAt = (index: number) =>
  page.evaluate((index) => {
    const box = document.querySelectorAll(".corner")[index]!.getBoundingClientRect();
    const canvas = document.querySelector<HTMLCanvasElement>("#source canvas")!;
    const shown = canvas.getBoundingClientRect();
    const scale = canvas.width / shown.width;
    return [
      (box.x + box.width / 2 - shown.x) * scale,
      (box.y + box.height / 2 - shown.y) * scale,
    ] as [number, number];
  }, index);

function close(a: readonly number[], b: readonly number[], most: number): void {
  assert.ok(a.every((v, i) => Math.abs(v - b[i]!) <= most), `${a} invece di ${b}`);
}

test("un foglio di sbieco si ritaglia e si gira come da riga di comando", async () => {
  await open("foglio.bmp", sheet);
  await converted();
  const initial = await download();
  await page.click("#crop");
  for (const [i, at] of SHEET.entries()) close(await cornerAt(i), at, 3);
  await page.click("#rotate");
  // Girata in senso orario, in alto a sinistra c'è l'angolo che era in basso.
  close(await cornerAt(0), [250 - SHEET[3][1], SHEET[3][0]], 3);
  await page.click("#crop-apply");
  await framed(/^(?!330 )/);
  const cut = await download();
  const folder = mkdtempSync(join(tmpdir(), "svi-"));
  try {
    const [input, out] = [join(folder, "in.bmp"), join(folder, "out.svg")];
    writeFileSync(input, sheet);
    const cargo = ["run", "--release", "--locked", "-q", "-p", "svi-cli", "--"];
    const options = ["--crop", "auto", "--rotate", "90"];
    execFileSync("cargo", [...cargo, "convert", ...options, input, out], { cwd: root });
    assert.ok(cut.svg === readFileSync(out, "utf8"), "gli SVG sono diversi");
  } finally {
    rmSync(folder, { recursive: true });
  }

  // Un giro intero, anche interrompendo le conversioni: il worker nuovo ritrova
  // il ritaglio.
  for (let i = 0; i < 4; i++) {
    const before = await text("#source-info");
    await page.click("#rotate");
    await page.waitForFunction(
      (before) => document.getElementById("source-info")!.textContent !== before,
      before,
    );
  }
  await framed(new RegExp(`^${/width="(\d+)"/.exec(cut.svg)![1]} `));
  assert.equal((await download()).svg, cut.svg);

  // Annullare non cambia niente; con tutta l'immagine, dritta, si torna all'inizio.
  await page.click("#crop");
  await page.click("#crop-whole");
  await page.click("#crop-cancel");
  assert.equal((await download()).svg, cut.svg);
  await page.click("#crop");
  await page.click("#crop-whole");
  for (let i = 0; i < 3; i++) await page.click("#rotate");
  await page.click("#crop-apply");
  await framed(/^330 × 250/);
  assert.equal((await download()).svg, initial.svg);

  // Le modifiche valgono per una divisione precisa: finché ci sono non si ritaglia.
  await tap("#source", 130, 110);
  assert.match(await text("#selected"), /#203080/);
  await page.click("#whole");
  await page.fill("#pick-color", "#123456");
  await page.waitForFunction(() => document.querySelector<HTMLButtonElement>("#crop")!.disabled);
  await page.click("#undo");
  await page.waitForFunction(() => !document.querySelector<HTMLButtonElement>("#crop")!.disabled);
  clean();
});

test("gli angoli si spostano con il mouse e con la tastiera", async () => {
  await open("bandiera.bmp", flag);
  await converted();
  await page.click("#crop");
  const scale = (await page.locator("#source canvas").boundingBox())!.width / 60;
  const drag = async (index: number, x: number, y: number) => {
    const box = (await corner(index).boundingBox())!;
    // Non proprio al centro: l'angolo non deve saltare sotto il puntatore.
    const from = [box.x + box.width / 2 + 6, box.y + box.height / 2 - 4] as const;
    await page.mouse.move(...from);
    await page.mouse.down();
    await page.mouse.move(from[0] + x * scale, from[1] + y * scale, { steps: 4 });
    assert.ok(await page.isVisible(".lens"));
    await page.mouse.up();
    assert.ok(await page.isHidden(".lens"));
  };
  await drag(0, 20, 10);
  close(await cornerAt(0), [20, 10], 0.1);
  await drag(1, 30, 10);
  close(await cornerAt(1), [60, 10], 0.1);
  // Non può scavalcare gli altri.
  await corner(0).focus();
  await page.keyboard.press("ArrowLeft");
  await page.keyboard.press("Shift+ArrowLeft");
  await page.keyboard.press("ArrowDown");
  close(await cornerAt(0), [9, 11], 0.1);
  await page.keyboard.press("Escape");
  assert.ok(await page.isHidden("#cropper"));
  assert.equal(await text("#source-info"), "60 × 40");
  clean();
});

test("da telefono ogni angolo si raggiunge e si trascina con il dito", async () => {
  await page.context().close();
  await prepare(
    await browser.newContext({
      viewport: { width: 375, height: 600 },
      hasTouch: true,
      ...(engine !== "firefox" && { isMobile: true }),
    }),
  );
  await open("foglio.bmp", sheet);
  await converted();
  await touched("#crop");
  await touched("#crop-whole");
  const fingers = engine === "chromium" ? await touch() : undefined;
  for (const [i, [x, y]] of SHEET.entries()) {
    const box = (await corner(i).boundingBox())!;
    const from = [box.x + box.width / 2, box.y + box.height / 2] as const;
    // Sta tutto sullo schermo, sopra la barra di stato, e niente lo copre.
    const reached = await page.evaluate(
      ([x, y]) => document.elementFromPoint(x, y)?.className,
      from,
    );
    assert.equal(reached, "corner", `angolo ${i} coperto`);
    const at = await cornerAt(i);
    const scale = (await page.locator("#source canvas").boundingBox())!.width / 330;
    const to = [from[0] + (x - at[0]) * scale, from[1] + (y - at[1]) * scale] as const;
    if (fingers) {
      await fingers("Start", [...from]);
      await fingers("Move", [(from[0] + to[0]) / 2, (from[1] + to[1]) / 2]);
      await fingers("Move", [...to]);
      await fingers("End");
    } else {
      await page.mouse.move(...from);
      await page.mouse.down();
      await page.mouse.move(...to, { steps: 3 });
      await page.mouse.up();
    }
    // Il mouse di Firefox si ferma sui pixel interi dello schermo.
    close(await cornerAt(i), [x, y], 1.5);
  }
  await touched("#crop-apply");
  await framed(/^(?!330 )/);
  assert.ok(!(await download()).svg.includes("#8a5a30"), "resta il tavolo");
  clean();
});
