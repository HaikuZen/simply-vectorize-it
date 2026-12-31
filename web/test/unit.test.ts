import assert from "node:assert/strict";
import { test } from "node:test";
import { stats, svgName } from "../src/stats.ts";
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
    '<svg><rect width="9" height="9" fill="#ffffff"/>' +
    '<path fill="#ff0000" d="M0 0L9 0L9 9Z"/>' +
    '<circle cx="4" cy="4" r="2" fill="#ff0000"/></svg>';
  assert.deepEqual(stats(svg), { shapes: 3, nodes: 10, colors: 2 });
});

test("il file scaricato prende il nome dell'originale", () => {
  assert.equal(svgName("logo.v2.png"), "logo.v2.svg");
  assert.equal(svgName(".png"), "immagine.svg");
});
