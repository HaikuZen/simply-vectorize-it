import assert from "node:assert/strict";
import { test } from "node:test";
import { back, convex, move, swap, turned, wanted, whole } from "../src/crop.ts";
import { areas, extents, History, nearby, NONE, parse, Sheet, toggle } from "../src/edits.ts";
import { plotted, stats, svgName } from "../src/stats.ts";
import { fit, MAX_SCALE, pan, zoom } from "../src/view.ts";

const pane = { width: 400, height: 300 };
const image = { width: 200, height: 100 };

test("l'immagine adattata è intera e centrata", () => {
  const view = fit(pane, image);
  assert.equal(view.scale, 368 / 200);
  assert.equal(view.x, 16);
  assert.equal(view.y + (image.height * view.scale) / 2, 150);
});

test("lo zoom tiene fermo il punto indicato", () => {
  const before = fit(pane, image);
  const after = zoom(before, 2, 120, 140, pane, image);
  assert.equal(after.scale, before.scale * 2);
  assert.ok(Math.abs((120 - after.x) / after.scale - (120 - before.x) / before.scale) < 1e-9);
  assert.ok(Math.abs((140 - after.y) / after.scale - (140 - before.y) / before.scale) < 1e-9);
});

test("zoom e spostamento restano entro i limiti", () => {
  const view = fit(pane, image);
  assert.equal(zoom(view, 1e9, 0, 0, pane, image).scale, MAX_SCALE);
  assert.equal(zoom(view, 1e-9, 0, 0, pane, image).scale, 0.5);
  for (const far of [-1e6, 1e6]) {
    const moved = pan(view, far, far, pane, image);
    assert.ok(moved.x < pane.width && moved.x + image.width * moved.scale > 0);
    assert.ok(moved.y < pane.height && moved.y + image.height * moved.scale > 0);
  }
});

test("le statistiche contano forme, nodi e colori", () => {
  const svg =
    '<svg><defs><linearGradient id="g1"><stop stop-color="#000000"/></linearGradient><radialGradient id="g2"/></defs>' +
    '<rect width="9" height="9" fill="#ffffff"/>' +
    '<path fill="#ff0000" d="M0 0L9 0L9 9Z"/>' +
    '<circle cx="4" cy="4" r="2" fill="url(#g1)"/></svg>';
  assert.deepEqual(stats(svg), { shapes: 3, nodes: 10, colors: 2, gradients: 2 });
});

test("un comando può valere per più segmenti, e un tratto sotto le giunture non è una forma", () => {
  const svg =
    '<path fill="#ff0000" d="M1 1h-.5V.5.25l.5.5-1-.5 2 2c1 1.5.5 2-3 .5A5 5 0 0 1 2 .5 5 5 0 0 1 1 1Z"/>' +
    '<g fill="none"><path stroke="#ff0000" vector-effect="non-scaling-stroke" d="M0 0h3m1 1v2"/></g>';
  assert.deepEqual(stats(svg), { shapes: 1, nodes: 13, colors: 1, gradients: 0 });
});

test("il file scaricato prende il nome dell'originale", () => {
  assert.equal(svgName("logo.v2.png"), "logo.v2.svg");
  assert.equal(svgName(".png"), "immagine.svg");
});

/** Quattro regioni su una riga: rosso, blu, rosso, trasparente. */
const parts = {
  scale: 1,
  labels: Uint32Array.of(1, 1, 1, 2, 2, 3, 4),
  colors: Uint16Array.of(0, 0, 1, 0, 2),
  palette: Uint8Array.of(255, 0, 0, 255, 0, 0, 255, 255, 9, 9, 9, 0),
};
const RED = 0xff0000ff;
const BLUE = 0x0000ffff;

test("i colori in uso sono in ordine di estensione", () => {
  const swatches = new Sheet(parts, NONE).swatches(areas(parts));
  assert.deepEqual(swatches, [
    { color: RED, index: 0, area: 4 },
    { color: BLUE, index: 1, area: 2 },
    { color: 0, index: 2, area: 1 },
  ]);
});

test("la selezione segue le regioni unite o il colore", () => {
  const sheet = new Sheet(parts, NONE);
  const groups = Uint32Array.of(0, 1, 1, 2, 3);
  assert.deepEqual([...sheet.members({ kind: "shapes", regions: [2] }, groups)], [0, 1, 1, 0, 0]);
  assert.deepEqual([...sheet.members({ kind: "color", index: 0 }, groups)], [0, 1, 0, 1, 0]);
});

test("si trovano le forme sotto un polpastrello, dalla più presente", () => {
  const groups = Uint32Array.of(0, 1, 1, 2, 3);
  const size = { width: 7, height: 1 };
  const at = (x: number, radius: number) => nearby(parts.labels, groups, size, x, 0.5, radius);
  // Le regioni 1 e 2 sono disegnate insieme: ne basta una.
  assert.deepEqual(at(4.5, 0.6), [2]);
  assert.deepEqual(at(4.5, 2.1), [1, 3, 4]);
  assert.deepEqual(at(0, 100), [1, 3, 4]);
  assert.deepEqual([...extents(areas(parts), groups)], [[0, 0], [1, 5], [2, 1], [3, 1]]);
});

test("una forma si aggiunge alla scelta e si toglie", () => {
  const groups = Uint32Array.of(0, 1, 1, 2, 3);
  assert.deepEqual(toggle([1], 3, groups), [1, 3]);
  assert.deepEqual(toggle([1, 3], 2, groups), [3]);
  const both = new Sheet(parts, NONE).members({ kind: "shapes", regions: [2, 4] }, groups);
  assert.deepEqual([...both], [0, 1, 1, 0, 1]);
});

test("ricolorare una regione e tornare indietro non lascia modifiche", () => {
  const only = Uint8Array.of(0, 0, 0, 1, 0);
  const painted = new Sheet(parts, NONE).paint(only, 1);
  assert.deepEqual([...painted.regions], [[3, 1]]);
  assert.equal(new Sheet(parts, painted).swatches(areas(parts))[1]!.area, 3);
  assert.equal(new Sheet(parts, painted).paint(only, 0).regions.size, 0);
  assert.equal(NONE.regions.size, 0);
});

test("unirsi a una sfumatura di più colori la rende di uno solo, se si toccano", () => {
  // Le regioni 1 e 2 sono disegnate insieme; la 3 le tocca, la 4 no.
  const groups = Uint32Array.of(0, 1, 1, 2, 3);
  const sheet = new Sheet(parts, NONE);
  const join = (region: number) =>
    sheet.join(Uint8Array.from(groups, (_, r) => Number(r === region)), 1, groups, 7).regions;
  assert.deepEqual([...join(3)], [[2, 0]]);
  assert.deepEqual([...join(4)], [[4, 0]]);
});

test("due colori resi uguali diventano uno, e cambiano insieme", () => {
  const joined = new Sheet(parts, NONE).recolor(RED, BLUE);
  const sheet = new Sheet(parts, joined);
  assert.deepEqual(
    sheet.swatches(areas(parts)).map((s) => s.color),
    [BLUE, 0],
  );
  const green = parse("#00ff00", BLUE);
  const again = new Sheet(parts, sheet.recolor(BLUE, green));
  assert.deepEqual([again.color(0), again.color(1)], [green, green]);
  // La palette di partenza non cambia.
  assert.equal(new Sheet(parts, NONE).color(0), RED);
});

test("un colore scelto conserva l'opacità, e diventa visibile se non lo era", () => {
  assert.equal(parse("#102030", 0xffffff80), 0x10203080);
  assert.equal(parse("#102030", 0), 0x102030ff);
});

test("la cronologia va avanti e indietro, e una modifica cancella il seguito", () => {
  const history = new History(0);
  history.undo();
  history.push(1);
  history.push(2);
  history.undo();
  assert.deepEqual([history.now, history.canUndo, history.canRedo], [1, true, true]);
  history.push(3);
  history.redo();
  assert.deepEqual([history.now, history.canRedo], [3, false]);
});

test("gli angoli seguono i giri e tornano al loro posto", () => {
  const size = { width: 200, height: 100 };
  const corners = [[10, 5], [150, 0], [190, 80], [0, 100]] as const;
  assert.deepEqual(turned(whole(size), 1, size), whole(swap(size)));
  assert.deepEqual(turned(corners, 1, size), [[0, 0], [95, 10], [100, 150], [20, 190]]);
  for (const turns of [0, 1, 2, 3]) {
    assert.deepEqual(back(turned(corners, turns, size), turns, size), corners);
  }
});

test("un angolo resta sull'immagine e non rovina l'area", () => {
  const size = { width: 200, height: 100 };
  const all = whole(size);
  assert.deepEqual(move(all, 0, [-30, 12], size)[0], [0, 12]);
  assert.deepEqual(move(all, 2, [500, 90], size)[2], [200, 90]);
  // Oltre la diagonale tra i due vicini, o sopra un altro angolo.
  assert.equal(move(all, 0, [150, 80], size), all);
  assert.equal(move(all, 0, [200, 0], size), all);
  assert.ok(convex(all));
  assert.ok(!convex([all[0], all[3], all[2], all[1]]));
});

test("l'immagine intera e dritta non è un ritaglio", () => {
  const size = { width: 200, height: 100 };
  assert.equal(wanted(whole(size), 0, size), null);
  assert.deepEqual(wanted(whole(size), 1, size), {
    corners: [0, 0, 200, 0, 200, 100, 0, 100],
    turns: 1,
  });
});

test("il lavoro del plotter si legge in metri", () => {
  const plot = { drawn: 12345, travel: 90, strokes: 1, segments: 9, pens: 3 };
  assert.equal(plotted(plot), "12,35 m di linee, 0,09 m a penna alzata, 1 alzata, 3 penne");
});
