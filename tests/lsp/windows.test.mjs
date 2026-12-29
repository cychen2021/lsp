// The WebAssembly server with Windows paths. This works on every platform,
// the files are in a temporary directory that is used as `C:\Users\me`.
//
// The tests of the actual servers also run on Windows in CI.
import assert from "node:assert/strict";
import fs from "node:fs";
import { createRequire } from "node:module";
import os from "node:os";
import path from "node:path";
import { after, before, describe, test } from "node:test";
import { Client, root } from "./client.mjs";

describe("Windows paths", { skip: process.env.RHAI_SERVER !== "wasm" }, () => {
  const definition = "module static;\nfn known() -> int;";
  let dir;
  let start;
  /** @type {Client} */
  let client;
  const accessed = new Set();

  before(async () => {
    const { build } = await import("esbuild");
    dir = fs.mkdtempSync(path.join(os.tmpdir(), "rhai-windows-"));

    for (const [name, content] of Object.entries({
      "my project (1)/types/known.d.rhai": definition,
      "my project (1)/types/ignored/a.d.rhai": "module static;\nfn ignored();",
      "my project (1)/lib/math.rhai": "fn square(x) { x * x }",
      "my project (1)/Rhai.toml":
        '[source]\ninclude = ["**/*.rhai"]\nexclude = ["types/ignored/*"]',
      "share/project/types.d.rhai": definition,
    })) {
      const file = path.join(dir, name);
      fs.mkdirSync(path.dirname(file), { recursive: true });
      fs.writeFileSync(file, content);
    }

    // The same code as in the server of the extension.
    await build({
      stdin: {
        contents: `export { createEnvironment } from "./environment";
          export { RhaiLsp } from "@rhaiscript/lsp";`,
        resolveDir: path.join(root, "editors/vscode/src"),
      },
      outfile: path.join(dir, "server.cjs"),
      bundle: true,
      platform: "node",
      format: "cjs",
    });
    const wasm = "rhai_wasm_bg.wasm";
    fs.copyFileSync(
      path.join(root, "editors/vscode/dist", wasm),
      path.join(dir, wasm)
    );

    const map = p => {
      const name = String(p).replaceAll("\\", "/");
      accessed.add(name);
      const match = /(?:[cC]:\/Users\/me|\/\/?server)(?:\/(.*))?$/.exec(name);
      return path.join(dir, match ? match[1] ?? "" : "does-not-exist");
    };
    const windowsFs = Object.fromEntries(
      Object.entries(fs)
        .filter(([, f]) => typeof f === "function")
        .map(([name, f]) => [name, (p, ...args) => f(map(p), ...args)])
    );
    windowsFs.promises = {
      readFile: p => fs.promises.readFile(map(p)),
    };

    const { createEnvironment, RhaiLsp } = createRequire(import.meta.url)(
      path.join(dir, "server.cjs")
    );
    start = async onMessage => {
      const lsp = await RhaiLsp.initialize(
        {
          ...createEnvironment("win32", windowsFs),
          envVar: name => (name === "RUST_LOG" ? "off" : undefined),
        },
        // It must not be called again while it is sending a message.
        { onMessage: message => setImmediate(onMessage, message) }
      );
      return { send: message => lsp.send(message), stop() {} };
    };
  });
  after(() => fs.rmSync(dir, { recursive: true, force: true }));

  const check = async (rootUri, documentUri, expected) => {
    client = await Client.start(undefined, { start, rootUri });
    const document = client.open(documentUri, "$1known();");
    await client.waitForDiagnostics(document.uri, d => d.length === 0);
    assert.match(await client.hover(document, 1), /fn known\(\) -> int/);
    const [link] = await client.at("definition", document, 1);
    assert.equal(decodeURIComponent(link.targetUri).toLowerCase(), expected);
  };

  const project = "my%20project%20%281%29";
  const expected =
    "file:///c:/users/me/my project (1)/types/known.d.rhai";

  test("URLs of VS Code", async () => {
    const uri = `file:///c%3A/Users/me/${project}`;
    await check(uri, `${uri}/main.rhai`, expected);
    assert.ok([...accessed].some(p => p.includes("C:/") || p.includes("c:/")));

    const document = client.open(
      "main.rhai",
      'import "lib/math" as math;\nmath::$1square(2);'
    );
    await client.waitForDiagnostics(document.uri, d => d.length === 0);

    const ignored = client.open("ignored.rhai", "ignored();");
    await client.waitForDiagnostics(ignored.uri, d => d.length === 1);
  });

  test("URLs with different drive letters", () =>
    check(
      `file:///C:/Users/me/${project}`,
      `file:///c%3A/Users/me/${project}/main.rhai`,
      expected
    ));

  test("network paths", () =>
    check(
      "file://server/share/project",
      "file://server/share/project/main.rhai",
      "file://server/share/project/types.d.rhai"
    ));
});
