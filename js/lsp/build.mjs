// Builds the language server to WebAssembly and the wrapper around it.
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { build } from "esbuild";

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.join(here, "../..");
const crate = path.join(root, "crates/rhai-wasm");
const target = path.join(root, "target/wasm-release");
const exe = process.platform === "win32" ? ".exe" : "";

function run(command, args, options = {}) {
  console.log(`> ${command} ${args.join(" ")}`);
  execFileSync(command, args, { stdio: "inherit", cwd: here, ...options });
}

/** The version of the CLI must be the same as the version of the library. */
function wasmBindgen() {
  const lock = fs.readFileSync(path.join(crate, "Cargo.lock"), "utf8");
  const version = /name = "wasm-bindgen"\r?\nversion = "([^"]+)"/.exec(lock)[1];

  const isInstalled = command => {
    try {
      const output = execFileSync(command, ["--version"], {
        encoding: "utf8",
        stdio: ["ignore", "pipe", "ignore"],
      });
      return output.trim() === `wasm-bindgen ${version}`;
    } catch {
      return false;
    }
  };

  const tools = path.join(root, "target/tools");
  const local = path.join(tools, "bin", `wasm-bindgen${exe}`);

  if (isInstalled("wasm-bindgen")) {
    return "wasm-bindgen";
  }

  if (!isInstalled(local)) {
    run("cargo", [
      "install",
      "wasm-bindgen-cli",
      "--locked",
      "--force",
      `--version=${version}`,
      `--root=${tools}`,
    ]);
  }

  return local;
}

const cli = wasmBindgen();

// Debug builds are far too slow, so there is no option for them.
run(
  "cargo",
  [
    "build",
    "--release",
    "--locked",
    "--target=wasm32-unknown-unknown",
    `--target-dir=${target}`,
  ],
  { cwd: crate }
);

const pkg = path.join(here, "pkg");
const dist = path.join(here, "dist");
fs.rmSync(pkg, { recursive: true, force: true });
fs.rmSync(dist, { recursive: true, force: true });

run(cli, [
  path.join(target, "wasm32-unknown-unknown/release/rhai_wasm.wasm"),
  "--target=nodejs",
  `--out-dir=${pkg}`,
]);

run(process.execPath, [
  path.join(root, "node_modules/typescript/bin/tsc"),
  "--noEmit",
  "false",
  "--emitDeclarationOnly",
]);

await build({
  absWorkingDir: here,
  entryPoints: ["src/index.ts"],
  outdir: "dist",
  bundle: true,
  minify: true,
  platform: "node",
  format: "cjs",
  target: "node18",
});

// It is loaded from the directory of the script.
const wasm = "rhai_wasm_bg.wasm";
fs.copyFileSync(path.join(pkg, wasm), path.join(dist, wasm));
