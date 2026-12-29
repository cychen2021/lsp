import assert from "node:assert/strict";
import { after, afterEach, before, describe, test } from "node:test";
import { Client } from "./client.mjs";

describe("semantic tokens", () => {
  /** @type {Client} */
  let client;
  before(
    async () =>
      (client = await Client.start({
        "operators.d.rhai": "module static;\nop near(int, int) -> bool;",
        "module.rhai": "fn exported() {}\nexport const VALUE = 1;",
      }))
  );
  after(() => client.stop());

  /** Decode tokens to `text:type.modifier`. */
  const decode = ({ data }, text) => {
    const { tokenTypes, tokenModifiers } =
      client.capabilities.semanticTokensProvider.legend;
    const lines = text.split("\n");
    const tokens = [];
    let end = 0;
    let line = 0;
    let character = 0;

    for (let i = 0; i < data.length; i += 5) {
      const [deltaLine, deltaStart, length, type, modifiers] = data.slice(i);
      assert.ok(deltaLine > 0 || character + deltaStart >= end, "overlapping");
      line += deltaLine;
      character = deltaLine > 0 ? deltaStart : character + deltaStart;
      end = character + length;

      tokens.push(
        [
          `${lines[line].slice(character, character + length)}:${tokenTypes[type]}`,
          ...tokenModifiers.filter((_, bit) => modifiers & (1 << bit)),
        ].join(".")
      );
    }
    return tokens;
  };

  const full = async ({ uri, text }) =>
    decode(
      await client.request("textDocument/semanticTokens/full", {
        textDocument: { uri },
      }),
      text
    );

  const check = async (source, expected, name = "tokens.rhai") => {
    const document = client.open(name, source);
    assert.deepEqual(await full(document), expected.trim().split(/\s+/));
  };

  test("functions and parameters", () =>
    check(
      `fn add(a, b) { let c = a; this; add(c, b) }
fn int.double() { }
fn "MyType".act() { }
let closure = |x| x;
closure.call(1);
add!(1);
unknown();
unknown;`,
      `add:function.declaration a:parameter.declaration b:parameter.declaration
      c:variable.declaration a:parameter add:function c:variable b:parameter
      int:type.defaultLibrary double:method.declaration
      "MyType":type act:method.declaration
      closure:function.declaration x:parameter.declaration x:parameter
      closure:function call:method add:function unknown:function`
    ));

  test("properties and methods", () =>
    check(
      `let o = #{ a: 1, "b": 2 };
o.a;
o?.a.len();
o.a . /* comment */ b;
o.a[o.b] += 1;`,
      `o:variable.declaration a:property.declaration
      o:variable a:property
      o:variable a:property len:method
      o:variable a:property b:property
      o:variable a:property o:variable b:property`
    ));

  test("constants, modules and exports", () =>
    check(
      `import "module" as m;
const A = 1;
A;
m::exported();
m::VALUE;
m::sub::unknown();
export A as B;
for (item, i) in [] { item; }
try { } catch (e) { e; }`,
      `m:namespace.declaration
      A:variable.readonly.declaration
      A:variable.readonly
      m:namespace exported:function
      m:namespace VALUE:variable.readonly
      m:namespace sub:namespace unknown:function
      A:variable.readonly B:variable.readonly
      item:variable.declaration i:variable.declaration item:variable
      e:parameter.declaration e:parameter`
    ));

  test("new syntax", () =>
    check(
      `let x = #"raw "string"#;
do { x = 1; } until x == 1;
if 1 !in 0..5 { }
x ?? 1;
1 near 2;
\`a \${x} b\`;`,
      `x:variable.declaration x:variable x:variable x:variable
      near:keyword x:variable`
    ));

  test("definitions", () =>
    check(
      `module static;

type Foo = #{ a: int };
const C: Foo;
let v: string;
fn get prop(this: Foo) -> int;
fn set prop(this: Foo, value: int);
fn index$get$(this: Foo, i: int) -> ;
fn odd(a: range=, b: Plain>>) -> [Foo];
op +(Foo, int) -> Foo;
op ~~>(Foo, int) -> bool;
module sub {
  fn inner();
}`,
      `type:keyword Foo:type.declaration a:property.declaration int:type.defaultLibrary
      C:variable.readonly.declaration Foo:type
      v:variable.declaration string:type.defaultLibrary
      get:keyword prop:property.declaration this:parameter.declaration Foo:type int:type.defaultLibrary
      set:keyword prop:property.declaration this:parameter.declaration Foo:type
      value:parameter.declaration int:type.defaultLibrary
      index$get$:function.declaration this:parameter.declaration Foo:type
      i:parameter.declaration int:type.defaultLibrary
      odd:function.declaration a:parameter.declaration range=:type.defaultLibrary
      b:parameter.declaration Plain>>:type Foo:type
      op:keyword +:operator.declaration Foo:type int:type.defaultLibrary Foo:type
      op:keyword ~~>:operator.declaration Foo:type int:type.defaultLibrary bool:type.defaultLibrary
      sub:namespace.declaration inner:function.declaration`,
      "tokens.d.rhai"
    ));

  test("definitions in doc comments", () =>
    check(
      `/**
\`\`\`rhai-scope
let injected: int;
\`\`\`
*/
fn f() { injected }`,
      `injected:variable.declaration f:function.declaration injected:variable`
    ));

  test("types with multiple lines", () =>
    check(
      'fn "My\\\nType".act() { }',
      `act:method.declaration`
    ));

  test("text that is not ASCII", () =>
    check(
      `let a = "😀ä"; a.b; /* 😀 */ a;`,
      `a:variable.declaration a:variable b:property a:variable`
    ));

  test("incomplete code", async () => {
    for (const source of ["fn", "fn f(a", "let", "x.", "m::", "a.b(", "#{ a:"]) {
      await full(client.open("tokens.rhai", source));
    }
  });

  test("ranges", async () => {
    const document = client.open(
      "tokens.rhai",
      "let a = 1;\nlet bcd = a;\nlet e = a;"
    );
    const range = async (...[startLine, start, endLine, end]) =>
      decode(
        await client.request("textDocument/semanticTokens/range", {
          textDocument: { uri: document.uri },
          range: {
            start: { line: startLine, character: start },
            end: { line: endLine, character: end },
          },
        }),
        document.text
      );

    assert.equal(client.capabilities.semanticTokensProvider.range, true);
    assert.deepEqual(await range(1, 0, 1, 12), [
      "bcd:variable.declaration",
      "a:variable",
    ]);
    // Partially included.
    assert.deepEqual(await range(1, 5, 1, 6), ["bcd:variable.declaration"]);
    assert.deepEqual(await range(1, 7, 1, 9), []);
    assert.deepEqual(await range(0, 0, 100, 0), await full(document));
    assert.deepEqual(await range(50, 0, 100, 0), []);
  });
});

describe("the setting for semantic tokens", () => {
  /** @type {Client} */
  let client;
  afterEach(() => client.stop());

  const config = semanticTokens => ({ syntax: { semanticTokens } });
  const tokens = () => {
    const { uri } = client.open("tokens.rhai", "let a = 1;");
    return client.request("textDocument/semanticTokens/full", {
      textDocument: { uri },
    });
  };

  test("at the start", async () => {
    client = await Client.start({}, { config: config(false) });
    assert.equal(await tokens(), null);
  });

  test("changes", async () => {
    client = await Client.start({}, { config: config(true) });
    assert.ok((await tokens()).data.length > 0);

    // VS Code sends the name of the section, some clients don't.
    for (const settings of [s => ({ rhai: s }), s => s]) {
      for (const enabled of [false, true]) {
        client.notify("workspace/didChangeConfiguration", {
          settings: settings(config(enabled)),
        });
        assert.equal((await tokens()) !== null, enabled);
      }
    }
  });
});
