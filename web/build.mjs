// Compila il WASM e l'interfaccia in `dist/`. Con `--serve` avvia un server
// locale; con `--skip-wasm` riusa il WASM già compilato in `pkg/`.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { cpSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { build, context } from "esbuild";

const web = dirname(fileURLToPath(import.meta.url));
const root = dirname(web);
const flags = new Set(process.argv.slice(2));

function run(command, args) {
  try {
    execFileSync(command, args, { cwd: root, stdio: "inherit" });
  } catch (error) {
    if (error.code !== "ENOENT") process.exit(1);
    const version = /name = "wasm-bindgen"\nversion = "(.+)"/.exec(
      readFileSync(join(root, "Cargo.lock"), "utf8"),
    )?.[1];
    console.error(`${command} non trovato. Per installare wasm-bindgen:`);
    console.error(`  cargo install wasm-bindgen-cli --version ${version} --locked`);
    process.exit(1);
  }
}

if (!flags.has("--skip-wasm")) {
  const target = "wasm32-unknown-unknown";
  run("cargo", ["build", "--release", "--locked", "--target", target, "-p", "svi-wasm"]);
  const input = join(process.env.CARGO_TARGET_DIR ?? "target", target, "release/svi_wasm.wasm");
  run("wasm-bindgen", ["--target", "web", "--out-dir", join(web, "pkg"), input]);
}

const dist = join(web, "dist");
rmSync(dist, { recursive: true, force: true });
mkdirSync(dist);
const wasm = readFileSync(join(web, "pkg/svi_wasm_bg.wasm"));
writeFileSync(join(dist, "svi.wasm"), wasm);

// Un'impronta negli indirizzi evita di mescolare file di versioni diverse.
const hash = createHash("sha256").update(wasm);
for (const name of ["main.ts", "worker.ts", "converter.ts", "view.ts", "stats.ts", "style.css"]) {
  hash.update(readFileSync(join(web, "src", name)));
}
const version = hash.digest("hex").slice(0, 10);

const options = {
  absWorkingDir: web,
  entryPoints: ["src/main.ts", "src/worker.ts", "src/style.css"],
  outdir: "dist",
  bundle: true,
  format: "esm",
  target: "es2022",
  minify: !flags.has("--serve"),
  define: { VERSION: JSON.stringify(version) },
  logLevel: "info",
};
const page = readFileSync(join(web, "src/index.html"), "utf8");
writeFileSync(join(dist, "index.html"), page.replaceAll("$VERSION", version));
for (const license of ["LICENSE-MIT", "LICENSE-APACHE"]) {
  cpSync(join(root, license), join(dist, license));
}

if (flags.has("--serve")) {
  const server = await context(options);
  await server.watch();
  const { port } = await server.serve({ servedir: dist, host: "127.0.0.1", port: 8000 });
  console.log(`http://127.0.0.1:${port}/`);
} else {
  await build(options);
}
