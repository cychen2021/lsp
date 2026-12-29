import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { after, before, describe, test } from "node:test";
import { Client, root } from "./client.mjs";

const definitions = path.join(root, "testdata/definitions/standard");
const files = {
  "types.d.rhai": `module static;

/// Creates a foo.
fn new_foo(x: int) -> Foo;
fn get name(this: Foo) -> string;
fn set value(this: Foo, value: float);
/// Does it.
fn act(this: Foo, x: int, y: string) -> Bar;
fn act(this: Foo) -> int;
fn act(this: Bar) -> bool;
`,
};
for (const file of fs.readdirSync(definitions)) {
  files[`definitions/${file}`] = fs.readFileSync(
    path.join(definitions, file),
    "utf8"
  );
}

const names = items => items.map(i => i.label);
const code = text => `\`\`\`rhai\n${text}\n\`\`\``;

describe("inference and methods", () => {
  /** @type {Client} */
  let client;
  before(async () => (client = await Client.start(files)));
  after(() => client.stop());

  const complete = async (source, index) => {
    const document = client.open("completion.rhai", source);
    const items = await client.at("completion", document, index);
    return items.sort((a, b) =>
      (a.sortText ?? a.label) < (b.sortText ?? b.label) ? -1 : 1
    );
  };

  test("hover on functions with unknown operands", async () => {
    const document = client.open(
      "hover.rhai",
      `fn $1add(a, b) { a + b }
fn $2one() { 1 }
/// Doubles.
fn int.$3double() { this * 2 }
let $4x = one();
$5add(1, 2);
5.$6double();`
    );
    assert.equal(
      await client.hover(document, 1),
      code("fn add(a: ?, b: ?) -> ?")
    );
    assert.equal(await client.hover(document, 2), code("fn one() -> int"));
    assert.equal(await client.hover(document, 4), code("let x: int"));
    assert.equal(
      await client.hover(document, 5),
      code("fn add(a: ?, b: ?) -> ?")
    );
    for (const i of [3, 6]) {
      const text = await client.hover(document, i);
      assert.ok(text.startsWith(code("fn int.double() -> int")), text);
      assert.match(text, /Doubles\./);
    }
  });

  test("hover on methods and properties", async () => {
    const document = client.open(
      "hover.rhai",
      `let arr = [1, 2];
arr.$1len();
let foo = new_foo(1);
foo.$2act(1, "a");
foo.$3act().$4to_float();
foo.$5name;
fn f(x) { x.$6act(); }
let map = #{ a: #{ b: 1.5 } };
map.a.$7b;
foo?.$8name;
foo.$9nope();`
    );
    assert.match(
      await client.hover(document, 1),
      /^```rhai\nfn len\(array: array\) -> int\n```\nNumber of elements/
    );
    assert.equal(
      await client.hover(document, 2),
      code("fn act(this: Foo, x: int, y: string) -> Bar") + "\nDoes it."
    );
    assert.equal(
      await client.hover(document, 3),
      code("fn act(this: Foo) -> int")
    );
    assert.match(await client.hover(document, 4), /fn to_float\(/);
    assert.equal(
      await client.hover(document, 5),
      code("fn get name(this: Foo) -> string")
    );
    const unknown = await client.hover(document, 6);
    assert.match(unknown, /this: Foo\) -> int\n/);
    assert.match(unknown, /this: Bar\) -> bool\n/);
    assert.equal(await client.hover(document, 7), code("b: float"));
    assert.match(await client.hover(document, 8), /get name/);
    assert.equal(await client.hover(document, 9), undefined);
  });

  test("go to definition", async () => {
    const document = client.open(
      "goto.rhai",
      `fn int.double() { this * 2 }
let arr = [];
arr.$1len();
new_foo(1).$2act(1, "a");
5.$3double();
fn f(x) { x.$4act() }
for $5item in arr { $6item; }`
    );
    const targets = async i =>
      (await client.at("definition", document, i)).map(link => [
        path.posix.basename(link.targetUri),
        link.targetSelectionRange.start.line,
      ]);

    const [[file, line]] = await targets(1);
    assert.equal(file, "__static__.d.rhai");
    assert.match(
      files[`definitions/${file}`].split("\n")[line],
      /^fn len\(array: array\)/
    );
    assert.deepEqual(await targets(2), [["types.d.rhai", 7]]);
    assert.deepEqual(await targets(3), [["goto.rhai", 0]]);
    assert.equal((await targets(4)).length, 3);
    assert.deepEqual(await targets(6), [["goto.rhai", 6]]);
  });

  test("references of methods", async () => {
    const document = client.open(
      "references.rhai",
      `fn int.$1twice() { this * 2 }
5.twice();
let x = 1;
x.$2twice();
fn f(a) { a.other() }`
    );
    for (const i of [1, 2]) {
      const locations = await client.at("references", document, i, {
        context: { includeDeclaration: true },
      });
      assert.deepEqual(locations.map(l => l.range.start.line).sort(), [0, 1, 3]);
    }
  });

  test("complete methods of known types", async () => {
    const source = `fn int.on_int() {}
fn uses_this() { this }
fn string.on_string() {}
let foo = new_foo(1);
foo.$1
let arr = [];
arr.pu$2;
"a".$3
let n = 1;
n.$4on_int();
foo.$5();`;
    const foo = await complete(source, 1);
    assert.deepEqual(names(foo).slice(0, 3), ["act", "name", "value"]);
    assert.ok(names(foo).includes("uses_this"));
    assert.ok(!names(foo).includes("on_int"));
    assert.ok(!names(foo).includes("push"));
    assert.equal(foo[0].detail, "fn Foo.act(x: int, y: string) -> Bar (+1)");
    assert.equal(foo[0].insertText, "act($0)");
    assert.equal(foo[1].kind, 10);

    const arr = await complete(source, 2);
    const push = arr.find(i => i.label === "push");
    assert.deepEqual(push.textEdit, {
      range: { start: { line: 6, character: 4 }, end: { line: 6, character: 6 } },
      newText: "push($0)",
    });
    assert.ok(!names(arr).includes("to_upper"));

    const string = names(await complete(source, 3));
    assert.ok(string.includes("to_upper") && string.includes("on_string"));
    assert.ok(!string.includes("push"));

    // There are already parentheses.
    const int = await complete(source, 4);
    const onInt = int.find(i => i.label === "on_int");
    assert.equal(onInt.textEdit.newText, "on_int");
    const parens = await complete(source, 5);
    const act = parens.find(i => i.label === "act");
    assert.equal(act.insertText, undefined);
  });

  test("complete everything for unknown types", async () => {
    const items = await complete(
      `fn int.on_int() {}
fn uses_this() { this }
fn f(x) {
  x.$1
}`,
      1
    );
    const all = names(items);
    for (const name of ["on_int", "act", "push", "to_upper", "name"]) {
      assert.ok(all.includes(name), name);
    }
    // The ones that fit for sure are first.
    assert.ok(all.indexOf("uses_this") < all.indexOf("push"));
    assert.ok(items.find(i => i.label === "push").sortText.startsWith("3"));
  });

  test("complete fields of object maps", async () => {
    const items = await complete("let m = #{ b: 1, a: 'x' };\nm.$1", 1);
    assert.deepEqual(names(items).slice(0, 2), ["a", "b"]);
    assert.ok(names(items).includes("keys"));
  });

  test("other completions", async () => {
    const items = names(await complete("let variable = 1;\nvar$1", 1));
    assert.ok(items.includes("variable") && items.includes("new_foo"));
    assert.ok(!items.includes("value"));
    assert.ok(!items.some(name => name.includes("$")));
  });

  test("completion while the script is incomplete", async () => {
    for (const source of [
      "let foo = new_foo(1); foo.$1",
      "fn f() { let foo = new_foo(1); foo.$1 }",
      "let foo = new_foo(1); if foo.$1 {}",
      "let foo = new_foo(1); bar(foo.$1)",
      "let foo = new_foo(1); foo?.$1",
      "let foo = new_foo(1);\nfoo.$1\nlet b = 1;",
      "let foo = new_foo(1);\nfoo\n  .$1",
      "new_foo(1).na$1",
      "[new_foo(1)][0].$1",
    ]) {
      const items = await complete(source, 1);
      assert.ok(names(items).includes("act"), source);
      assert.ok(!names(items).includes("push"), source);
    }
  });

  test("signature help", async () => {
    const document = client.open(
      "signature.rhai",
      `fn script(a, b) {}
script($11, $2);
let foo = new_foo(1);
foo.act(1, $3"a");
let arr = [];
arr.push(script($4), $5);
let closure = |x| x;
closure$6.call(1);
script(1$7`
    );
    const help = i => client.at("signatureHelp", document, i);
    const active = ({ signatures, activeSignature, activeParameter }) => {
      const { label, parameters } = signatures[activeSignature];
      const range = parameters[activeParameter]?.label;
      return [label, range && label.slice(...range)];
    };

    assert.deepEqual(client.capabilities.signatureHelpProvider, {
      triggerCharacters: ["(", ","],
    });
    const script = "fn script(a: ?, b: ?) -> ()";
    assert.deepEqual(active(await help(1)), [script, "a: ?"]);
    assert.deepEqual(active(await help(2)), [script, "b: ?"]);
    const act = await help(3);
    assert.deepEqual(active(act), [
      "fn Foo.act(x: int, y: string) -> Bar",
      "y: string",
    ]);
    assert.equal(act.signatures.length, 2);
    assert.equal(act.signatures[0].documentation.value, "Does it.");
    assert.deepEqual(active(await help(4)), [script, "a: ?"]);
    assert.match(active(await help(5))[0], /^fn array\.push\(/);
    assert.equal(await help(6), null);
    assert.deepEqual(active(await help(7)), [script, "a: ?"]);
  });

  test("no diagnostics about types", async () => {
    const { uri } = client.open(
      "diagnostics.rhai",
      `let x = 1;
x.does_not_exist();
x.nope;
x.len(1, 2, 3);
x + "a" - [];
new_foo("a", "b");
let len = x.len();
len(x);`
    );
    await client.waitForDiagnostics(uri, d => d.length === 0);
  });

  test("unsaved changes are kept", async () => {
    const open = client.open("types.d.rhai", "module static;\nfn unsaved();");
    client.notify("workspace/didChangeWatchedFiles", {
      changes: [{ uri: open.uri, type: 2 }],
    });
    const document = client.open("unsaved.rhai", "$1unsaved();");
    assert.equal(await client.hover(document, 1), code("fn unsaved() -> ()"));

    // The changes are discarded.
    client.notify("textDocument/didClose", { textDocument: { uri: open.uri } });
    const again = client.open("saved.rhai", "$1new_foo();");
    await client.waitForDiagnostics(again.uri, d => d.length === 0);
    assert.match(await client.hover(again, 1), /new_foo/);
    assert.equal(await client.hover(document, 1), undefined);

    // The types of the remaining documents must not refer to deleted ones.
    client.notify("workspace/didChangeWatchedFiles", {
      changes: [{ uri: open.uri, type: 3 }],
    });
    await client.waitForDiagnostics(again.uri, d => d.length === 1);
    assert.equal(await client.hover(again, 1), undefined);
  });
});
