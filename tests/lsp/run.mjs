// Run the LSP tests: node tests/lsp/run.mjs [stdio|wasm]
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { root } from "./client.mjs";

const dir = path.join(root, "tests/lsp");
const files = fs
  .readdirSync(dir)
  .filter(name => name.endsWith(".test.mjs"))
  .map(name => path.join(dir, name));

const { status } = spawnSync(process.execPath, ["--test", ...files], {
  stdio: "inherit",
  env: { ...process.env, RHAI_SERVER: process.argv[2] ?? "stdio" },
});
process.exit(status ?? 1);
