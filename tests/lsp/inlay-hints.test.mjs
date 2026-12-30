import assert from "node:assert/strict";
import { afterEach, describe, test } from "node:test";
import { Client } from "./client.mjs";

const all = {
  variableTypes: true,
  closureParameterTypes: true,
  returnTypes: true,
  parameterNames: true,
  chainedCalls: true,
};
const none = Object.fromEntries(Object.keys(all).map(key => [key, false]));

describe("inlay hints", () => {
  /** @type {Client} */
  let client;
  afterEach(() => client.stop());

  const start = (inlayHints, files = {}, options = {}) =>
    Client.start(files, { config: { inlayHints }, ...options }).then(
      c => (client = c)
    );

  const request = (document, range) => {
    const lines = document.text.split("\n");
    return client.request("textDocument/inlayHint", {
      textDocument: { uri: document.uri },
      range: range ?? {
        start: { line: 0, character: 0 },
        end: { line: lines.length - 1, character: lines.at(-1).length },
      },
    });
  };

  /** The source with all hints between `«` and `»`, the way they are displayed. */
  const show = (text, hints) => {
    const lines = text.split("\n");
    for (const hint of [...hints].reverse()) {
      const { line, character } = hint.position;
      const label =
        (hint.paddingLeft ? " " : "") +
        hint.label +
        (hint.paddingRight ? " " : "");
      lines[line] =
        lines[line].slice(0, character) +
        `«${label}»` +
        lines[line].slice(character);
    }
    return lines.join("\n");
  };

  /** The hints are in the expected text, the source is the text without them. */
  const check = async expected => {
    const document = client.open("main.rhai", expected.replace(/«[^»]*»/g, ""));
    // Wait until the files and the configuration are loaded.
    await client.waitForDiagnostics(document.uri, () => true);
    assert.equal(show(document.text, await request(document)), expected);
  };

  test("types of variables", async () => {
    await start({ ...none, variableTypes: true });
    await check(`let text«: string» = "a";
const A«: int» = 1;
let /* a */ b«: [float]» = [1.5];
for (item«: float», i«: int») in b { let c«: float» = item; }
let changed«: int | string» = 1;
changed = "a";
let emoji«: string» = "😀"; let after«: char» = 'a';
fn foo(a) { let d«: bool» = !a; let unknown = a; }
let closure = |x| x;
b.map(|x| x);`);
  });

  test("types of closure parameters", async () => {
    await start({ ...none, closureParameterTypes: true });
    await check(`let a = ['a'].map(|x«: char», i«: int»| x);
let b = |x| x;
fn foo(x) { x }`);
  });

  test("return types", async () => {
    await start({ ...none, returnTypes: true });
    await check(`fn one()« -> int» { 1 }
fn two(a, b) /* c */ { a }
fn int.double()« -> int»{ 1 }
fn nothing(a)« -> ()» { let b = a; }
private fn text( a )« -> string» { "a" }`);
  });

  test("names of parameters", async () => {
    await start({ ...none, parameterNames: true });
    await check(`fn foo(first, second) { }
fn set_value(value) { }
fn int.add(other) { this + other }
foo(«first: »1, /* a */ «second: »2 + 3);
let first = 1; let x = #{ my_second: 1 };
foo(first, x.my_second);
foo(«first: »first + 1, «second: »first);
foo(1);
set_value(1);
1.add(«other: »2);
"abc".sub_string(«start: »1, «len: »2);
[1].map(|x| x);
bar(1);
x.y(1);`);
  });

  test("chained calls", async () => {
    await start({ ...none, chainedCalls: true });
    await check(`let a = [1];
a
  .len()« int»
  .to_string()« string» // comment
  .to_float()
  .floor();
[1]« [int]»
  .len();
a.len().to_string();
a.len()« int»
  .to_string().len();
a.x
  .y();`);
  });

  test("long types", async () => {
    await start({ ...none, variableTypes: true });
    const document = client.open(
      "main.rhai",
      "let a = #{ first: 1, second: 'a', third: 1.5, fourth: 1 };"
    );
    await client.waitForDiagnostics(document.uri, () => true);
    const [hint] = await request(document);
    assert.equal(hint.label, ": #{first: int, second: char, t…");
    assert.equal(
      hint.tooltip,
      "#{first: int, second: char, third: float, fourth: int}"
    );
  });

  test("only the range that is requested", async () => {
    await start(all);
    const document = client.open("main.rhai", "let a = 1;\nlet b = 1;\nlet c = 1;");
    const hints = await request(document, {
      start: { line: 1, character: 0 },
      end: { line: 1, character: 10 },
    });
    assert.deepEqual(
      hints.map(h => h.position),
      [{ line: 1, character: 5 }]
    );
  });

  test("defaults and changes of the settings", async () => {
    await start(undefined);
    const source = "fn f(a, b)« -> int» { 1 }\nlet x«: int» = [1].len();";
    await check(source + "\nf(1, 2);\n[1]\n  .map(|x«: int»| 1);");

    client.notify("workspace/didChangeConfiguration", {
      settings: { rhai: { inlayHints: { variableTypes: false } } },
    });
    await check(source.replace("«: int»", ""));
  });

  test("definitions have no hints", async () => {
    await start(all);
    const document = client.open(
      "a.d.rhai",
      "module static;\n\nfn foo(a: int) -> int;\nlet b: int;"
    );
    assert.equal(await request(document), null);
  });

  test("they are requested again after changes", { timeout: 20_000 }, async () => {
    await start(all, {}, {
      capabilities: { workspace: { inlayHint: { refreshSupport: true } } },
    });
    const document = client.open("main.rhai", 'import "lib" as m;\nlet a = m::f();');
    client.open("lib.rhai", "fn f() { 1 }");
    const method = "workspace/inlayHint/refresh";
    const refreshed = async () => {
      while (!client.serverRequests.includes(method)) {
        await new Promise(resolve => setTimeout(resolve, 10));
      }
      client.serverRequests.length = 0;
    };
    await refreshed();
    assert.equal(
      show(document.text, await request(document)),
      'import "lib" as m;\nlet a«: int» = m::f();'
    );

    client.change("lib.rhai", 'fn f() { "a" }');
    await refreshed();
    assert.equal((await request(document))[0].label, ": string");

    client.notify("workspace/didChangeConfiguration", {
      settings: { rhai: { inlayHints: none } },
    });
    await refreshed();
    assert.deepEqual(await request(document), []);
  });

  test("clients that cannot request them again", async () => {
    await start(all);
    const document = client.open("main.rhai", "let a = 1;");
    await client.waitForDiagnostics(document.uri, () => true);
    // This is sent by the server after a second.
    await new Promise(resolve => setTimeout(resolve, 1500));
    assert.deepEqual(client.serverRequests, []);
  });
});
