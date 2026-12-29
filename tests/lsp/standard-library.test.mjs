import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { after, afterEach, before, describe, test } from "node:test";
import { Client, root } from "./client.mjs";

const definitions = path.join(root, "testdata/definitions/standard");
const read = file => fs.readFileSync(path.join(definitions, file), "utf8");

const unresolved = ds => ds.some(d => /cannot resolve/.test(d.message));
const resolved = ds => ds.length === 0;
const labels = items => items.map(i => i.label);

const script = `$1print([1, 2].$2len());
$3type_of(1);
[1].map(|$4x| x.$5to_float());`;

// The definitions of the user do not contain the standard library.
const custom = "module static;\n\nfn custom(x: int) -> int;\n";

describe("standard library", () => {
  /** @type {Client} */
  let client;
  afterEach(() => client.stop());

  for (const [name, files] of [
    ["in a folder without definitions", {}],
    ["next to other definitions", { "custom.d.rhai": custom }],
    ["without a folder", undefined],
  ]) {
    test(name, async () => {
      client = await Client.start(files);
      const document = client.open("main.rhai", script);
      await client.waitForDiagnostics(document.uri, resolved);

      assert.match(await client.hover(document, 1), /fn print\(/);
      assert.match(await client.hover(document, 2), /Number of elements/);
      assert.match(await client.hover(document, 4), /x: int/);

      // Methods and properties can have the same name.
      const items = (await client.at("completion", document, 5)).map(
        i => `${i.kind} ${i.label}`
      );
      assert.ok(items.some(i => i.endsWith(" to_float")));
      assert.equal(new Set(items).size, items.length);

      // There is nothing to fix in files that do not exist.
      assert.deepEqual(
        [...client.diagnostics.keys()].filter(uri => !uri.startsWith("file:")),
        []
      );
    });
  }

  test("generated definitions replace it", async () => {
    client = await Client.start({ "main.rhai": "" });
    const document = client.open("main.rhai", "[].$1len(); print(1);");
    await client.waitForDiagnostics(document.uri, resolved);

    // It is not the complete library, everything else is unresolved now.
    const folder = client.uri("builtin.d.rhai");
    client.open(folder, "module static;\n\nfn is_def_var(name: string) -> bool;");
    client.change("main.rhai", "[].len(); print(1) ;");
    await client.waitForDiagnostics(document.uri, unresolved);

    client.change(folder, "module static;\n\nfn other() -> bool;");
    client.change("main.rhai", "[].len(); print(1);");
    await client.waitForDiagnostics(document.uri, resolved);
  });

  test("methods are not duplicated", { timeout: 20_000 }, async () => {
    client = await Client.start({
      "a.d.rhai": read("__static__.d.rhai"),
      "b.d.rhai": read("__builtin__.d.rhai"),
    });
    // The server chooses the URI of files on the disk, it can differ on Windows.
    while (![...client.diagnostics.keys()].some(u => u.endsWith("/b.d.rhai"))) {
      await new Promise(resolve => setTimeout(resolve, 10));
    }
    const document = client.open("main.rhai", "let x = []; x.$1len();\nx.$2is_empty();");
    const links = await client.at("definition", document, 1);
    assert.deepEqual(
      links.map(l => path.posix.basename(l.targetUri)),
      ["a.d.rhai"]
    );
  });

  test("the setting", async () => {
    client = await Client.start({}, { config: { standardLibrary: false } });
    const document = client.open("main.rhai", script);
    await client.waitForDiagnostics(document.uri, unresolved);

    const change = async (standardLibrary, matches) => {
      client.notify("workspace/didChangeConfiguration", {
        settings: { rhai: { standardLibrary } },
      });
      await client.waitForDiagnostics(document.uri, matches);
    };
    await change(true, resolved);
    await change(false, unresolved);
  });

  test("go to definition", async () => {
    client = await Client.start(
      {},
      { initializationOptions: { standardDefinitions: true } }
    );
    const document = client.open("main.rhai", script);

    for (const [i, pattern] of [
      [1, /^fn print\(/],
      [2, /^fn len\(array: array\)/],
    ]) {
      const [link] = await client.at("definition", document, i);
      assert.match(link.targetUri, /^rhai-standard:\/\/\/__\w+__\.d\.rhai$/);

      const { text } = await client.request("rhai/standardDefinitions", {
        uri: link.targetUri,
      });
      const line = text.split("\n")[link.targetSelectionRange.start.line];
      assert.match(line, pattern);
    }

    assert.equal(
      await client.request("rhai/standardDefinitions", {
        uri: "rhai-standard:///other.rhai",
      }),
      null
    );
  });

  test("clients that cannot open the definitions", async () => {
    client = await Client.start({});
    const document = client.open("main.rhai", script);
    assert.equal(await client.at("definition", document, 1), null);

    const references = await client.at("references", document, 1, {
      context: { includeDeclaration: true },
    });
    assert.deepEqual(
      references.map(r => r.uri),
      [document.uri]
    );
  });

  test("names cannot be changed", async () => {
    client = await Client.start({});
    const document = client.open(
      "main.rhai",
      "$1print(1);\n[].$2len();\nfn $3foo() {}\n$4foo();"
    );

    for (const i of [1, 2]) {
      assert.equal(await client.at("prepareRename", document, i), null);
      assert.equal(
        await client.at("rename", document, i, { newName: "x" }),
        null
      );
    }

    const edit = await client.at("rename", document, 4, { newName: "bar" });
    assert.equal(edit.changes[document.uri].length, 2);
  });
});

describe("methods of imported modules", () => {
  /** @type {Client} */
  let client;
  before(
    async () =>
      (client = await Client.start({
        "lib.rhai": `/// Doubles.
fn int.double() { this * 2 }
fn plain() { 1 }
`,
      }))
  );
  after(() => client.stop());

  test("hover, definition and completion", async () => {
    const document = client.open(
      "main.rhai",
      `5.$1dou;
import "lib" as m;
let $2x = 5.$3double();
fn f(a) { 5.$4double(); m::plain() }`
    );
    await client.waitForDiagnostics(document.uri, resolved);

    assert.match(await client.hover(document, 2), /let x: int/);

    for (const i of [3, 4]) {
      assert.match(await client.hover(document, i), /Doubles\./);
      const [link] = await client.at("definition", document, i);
      assert.equal(path.posix.basename(link.targetUri), "lib.rhai");

      const items = labels(await client.at("completion", document, i));
      assert.ok(items.includes("double"));
      assert.ok(!items.includes("plain"));
    }

    const items = labels(await client.at("completion", document, 1));
    assert.ok(!items.includes("double"));
  });
});
