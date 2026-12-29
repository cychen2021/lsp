import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { build } from "esbuild";
import yaml from "js-yaml";

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.join(here, "../..");
const dist = path.join(here, "dist");

fs.rmSync(dist, { recursive: true, force: true });

fs.writeFileSync(
  path.join(here, "syntax/rhai.tmLanguage.json"),
  JSON.stringify(
    yaml.load(
      fs.readFileSync(path.join(here, "syntax/rhai.tmLanguage.yaml"), "utf8")
    ),
    null,
    2
  ) + "\n"
);

await build({
  absWorkingDir: here,
  entryPoints: ["src/extension.ts", "src/server.ts"],
  outdir: "dist",
  bundle: true,
  minify: true,
  platform: "node",
  format: "cjs",
  target: "node18",
  external: ["vscode"],
});

// The server loads it from its own directory.
const wasm = "rhai_wasm_bg.wasm";
fs.copyFileSync(path.join(root, "js/lsp/dist", wasm), path.join(dist, wasm));
