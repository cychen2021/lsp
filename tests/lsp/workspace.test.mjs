import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { afterEach, describe, test } from "node:test";
import { Client } from "./client.mjs";

describe("workspaces", () => {
  /** @type {Client} */
  let client;
  afterEach(() => client.stop());

  const definition = "module static;\nfn known() -> int;";

  /** Files that were not opened have to be found. */
  const checkDiscovery = async (name = "main.rhai") => {
    const document = client.open(name, "$1known();");
    await client.waitForDiagnostics(document.uri, d => d.length === 0);
    assert.match(await client.hover(document, 1), /fn known\(\) -> int/);
    const [link] = await client.at("definition", document, 1);
    return link.targetUri;
  };

  test("files are discovered", async () => {
    client = await Client.start({ "a/b/types.d.rhai": definition });
    const uri = await checkDiscovery();
    assert.ok(uri.endsWith("/a/b/types.d.rhai"), uri);
  });

  test("special characters in paths", async () => {
    client = await Client.start(
      { "ä #1/100%25 {x}.d.rhai": definition },
      { folder: "a [b] (c) {d} !e #f %20 ü" }
    );
    const uri = await checkDiscovery();
    assert.ok(fs.existsSync(new URL(uri)), uri);
  });

  test(
    "backslashes in folder names",
    { skip: process.platform === "win32" },
    async () => {
      client = await Client.start(
        { "types.d.rhai": definition },
        { folder: "a\\b \\[c]" }
      );
      const uri = await checkDiscovery();
      assert.ok(fs.existsSync(new URL(uri)), uri);
    }
  );

  test("clients that encode more than necessary", async () => {
    client = await Client.start({ "types.d.rhai": definition });
    // VS Code does this: file:///c%3A/...
    const uri = client
      .uri("main.rhai")
      .replace(/^file:\/\/\/([a-z]):/i, (_, d) => `file:///${d.toLowerCase()}%3A`)
      .replace("lsp-", "ls%70-");
    await checkDiscovery(uri);
  });

  test("include and exclude", async () => {
    client = await Client.start({
      "Rhai.toml": `[source]
include = ["src/**/*.rhai", "types/*.rhai"]
exclude = ["src/ignored/**"]`,
      "types/a.d.rhai": definition,
      "src/ignored/b.d.rhai": "module static;\nfn ignored();",
      "other/c.d.rhai": "module static;\nfn ignored();",
    });
    await checkDiscovery();
    const { uri } = client.open("other.rhai", "ignored();");
    const [error] = await client.waitForDiagnostics(uri, d => d.length === 1);
    assert.match(error.message, /cannot resolve/);
  });

  test("imported modules", async () => {
    client = await Client.start({
      "lib/math.rhai": "/// Docs.\nfn square(x) { x * x }",
    });
    const document = client.open(
      "main.rhai",
      'import "lib/math" as math;\nmath::$1square(2);'
    );
    await client.waitForDiagnostics(document.uri, d => d.length === 0);
    const [link] = await client.at("definition", document, 1);
    assert.equal(path.posix.basename(link.targetUri), "math.rhai");
  });

  test("folders with the same prefix are separate", async () => {
    client = await Client.start(
      { "types.d.rhai": definition },
      { folder: "project" }
    );
    const { uri } = client.open(`${client.rootUri}2/main.rhai`, "known();");
    await client.waitForDiagnostics(uri, d => d.length === 1);
    await checkDiscovery();
  });

  test("changes on the disk", async () => {
    client = await Client.start({ "types.d.rhai": definition });
    await checkDiscovery();
    const { uri } = client.open("new.rhai", "added();");
    await client.waitForDiagnostics(uri, d => d.length === 1);

    fs.writeFileSync(
      path.join(client.dir, "new.d.rhai"),
      "module static;\nfn added();"
    );
    client.notify("workspace/didChangeWatchedFiles", {
      changes: [{ uri: client.uri("new.d.rhai"), type: 1 }],
    });
    await client.waitForDiagnostics(uri, d => d.length === 0);
  });

  test("diagnostics are complete, there is no empty list before them", async () => {
    client = await Client.start({});
    const { uri } = client.open("main.rhai", "unknown();");
    await client.waitForDiagnostics(uri, () => true);
    assert.equal(client.diagnostics.get(uri).length, 1);
  });

  test("formatting", async () => {
    client = await Client.start({});
    const document = client.open("main.rhai", 'let  a=#"x"#;\ndo{a+=1}until a!in b');
    const [edit] = await client.request("textDocument/formatting", {
      textDocument: { uri: document.uri },
      options: { tabSize: 2, insertSpaces: true },
    });
    assert.equal(
      edit.newText.trim(),
      'let a = #"x"#;\ndo {\n  a += 1\n} until a !in b'
    );
  });
});
