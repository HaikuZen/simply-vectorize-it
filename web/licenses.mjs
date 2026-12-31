// Note di licenza da distribuire con il sito: quelle del progetto, delle
// librerie compilate nel WASM e della libreria standard di Rust.
import { execFileSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";

// Tra le licenze a scelta si usa la prima di queste per cui c'è il testo.
const PREFERRED = [/^LICENSE-MIT(\.\w+)?$/i, /^LICENSE(\.\w+)?$/i, /^LICENSE-APACHE(\.\w+)?$/i];

export function writeLicenses(root, dist) {
  const run = (command, ...args) =>
    execFileSync(command, args, { cwd: root, encoding: "utf8", maxBuffer: 1 << 28 }).trim();

  const target = "wasm32-unknown-unknown";
  const edges = "normal,no-proc-macro";
  const tree = ["-p", "svi-wasm", "--target", target, "-e", edges, "--prefix", "none"];
  const used = new Set(
    run("cargo", "tree", "--locked", ...tree, "--no-dedupe", "--format", "{p}")
      .split("\n")
      .map((line) => line.split(" ").slice(0, 2).join(" ")),
  );
  const { packages } = JSON.parse(run("cargo", "metadata", "--locked", "--format-version", "1"));

  const text = (path) => readFileSync(path, "utf8").trim();
  const parts = [
    "Simply Vectorize It! è distribuito, a scelta, con licenza MIT o Apache-2.0.\n" +
      "Seguono i testi delle due licenze e quelli delle librerie incluse. Le note\n" +
      "della libreria standard di Rust sono in rust-library.html.",
    text(join(root, "LICENSE-MIT")),
    text(join(root, "LICENSE-APACHE")),
  ];
  const external = packages
    .filter((p) => p.source && used.has(`${p.name} v${p.version}`))
    .sort((a, b) => (a.id < b.id ? -1 : 1));
  if (external.length === 0) throw new Error("nessuna libreria trovata: note di licenza incomplete");
  for (const { name, version, license, manifest_path } of external) {
    const folder = dirname(manifest_path);
    const files = readdirSync(folder);
    const file = PREFERRED.map((p) => files.find((f) => p.test(f))).find(Boolean);
    if (!file) throw new Error(`${name} ${version}: manca il testo della licenza`);
    const notices = files.filter((f) => /^NOTICE/i.test(f)).map((f) => text(join(folder, f)));
    parts.push([`${name} ${version} (${license})`, text(join(folder, file)), ...notices].join("\n\n"));
  }
  writeFileSync(join(dist, "licenses.txt"), `${parts.join(`\n\n${"=".repeat(72)}\n\n`)}\n`);

  const standard = join(run("rustc", "--print", "sysroot"), "share/doc/rust/COPYRIGHT-library.html");
  if (!existsSync(standard)) throw new Error(`mancano le note della libreria standard: ${standard}`);
  writeFileSync(join(dist, "rust-library.html"), readFileSync(standard));
}
