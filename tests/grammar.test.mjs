// Tests for the TextMate grammar of the VS Code extension.
import assert from "node:assert/strict";
import fs from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";
import { before, test } from "node:test";
import { fileURLToPath } from "node:url";
import yaml from "js-yaml";

const require = createRequire(import.meta.url);
const { Registry } = require("vscode-textmate");
const oniguruma = require("vscode-oniguruma");
const root = path.join(path.dirname(fileURLToPath(import.meta.url)), "..");

let grammar;
before(async () => {
  const wasm = fs.readFileSync(
    require.resolve("vscode-oniguruma/release/onig.wasm")
  );
  await oniguruma.loadWASM(wasm);

  const source = path.join(root, "editors/vscode/syntax/rhai.tmLanguage.yaml");
  grammar = await new Registry({
    onigLib: Promise.resolve({
      createOnigScanner: patterns => new oniguruma.OnigScanner(patterns),
      createOnigString: s => new oniguruma.OnigString(s),
    }),
    loadGrammar: async () => yaml.load(fs.readFileSync(source, "utf8")),
  }).loadGrammar("source.rhai");
});

/** All tokens with the text and the scopes. */
function tokenize(source) {
  const all = [];
  let state = null;
  for (const line of source.split("\n")) {
    const { tokens, ruleStack } = grammar.tokenizeLine(line, state);
    state = ruleStack;
    for (const { startIndex, endIndex, scopes } of tokens) {
      const text = line.slice(startIndex, endIndex);
      if (text.trim()) {
        all.push({ text: text.trim(), scopes });
      }
    }
  }
  return { all, depth: state?.depth ?? 1 };
}

/** The innermost scope of each expected text, in order. */
function check(source, expected) {
  const { all } = tokenize(source);
  let i = 0;
  for (const [text, scope] of expected) {
    const start = i;
    while (i < all.length && all[i].text !== text) {
      i++;
    }
    assert.ok(
      i < all.length,
      `"${text}" not found in ${JSON.stringify(all.slice(start).map(t => t.text))}`
    );
    const actual = all[i].scopes.join(" ");
    assert.ok(actual.includes(scope), `"${text}" is ${actual}`);
    i++;
  }
}

test("raw strings", () =>
  check('let a = #"x " \\"#; let b = ##"y"# \n z"##; b', [
    ['x " \\', "string.quoted.other.raw"],
    ["let", "storage.type"],
    ['y"#', "string.quoted.other.raw"],
    ["z", "string.quoted.other.raw"],
    ["b", "variable.other.readwrite"],
  ]));

test("strings", () => {
  check("`a ${#{ b: `c ${1}` }.b} d` + 'x' + '\\n' + \"e\\\"\\q\" f", [
    ["a", "string.interpolated"],
    ["b", "variable.other.property"],
    ["c", "string.interpolated"],
    ["1", "constant.numeric"],
    ["b", "variable.other.property"],
    ["d", "string.interpolated"],
    ["x", "string.quoted.single"],
    ["\\n", "constant.character.escape"],
    ["e", "string.quoted.double"],
    ['\\"', "constant.character.escape"],
    ["\\q", "invalid.illegal.escape"],
    ["f", "variable.other.readwrite"],
  ]);
  check('"a \\\n b"; c', [
    ["b", "string.quoted.double"],
    ["c", "variable.other.readwrite"],
  ]);
});

test("functions", () =>
  check(
    `private fn foo(a, b) { }
fn int.double() { this }
fn "My Type".act(x) { }
foo!(1); x.bar(); x?.baz; print(1);
let f = |x, y| x | y | z;`,
    [
      ["private", "storage.modifier"],
      ["fn", "storage.type.function"],
      ["foo", "entity.name.function"],
      ["a", "variable.parameter"],
      ["int", "support.type"],
      ["double", "entity.name.function"],
      ["this", "variable.language.this"],
      ['"My Type"', "entity.name.type"],
      ["act", "entity.name.function"],
      ["x", "variable.parameter"],
      ["foo", "entity.name.function"],
      ["!", "keyword.operator.call"],
      ["bar", "entity.name.function.member"],
      ["baz", "variable.other.property"],
      ["print", "support.function"],
      ["x", "variable.parameter"],
      ["y", "variable.parameter"],
      ["x", "variable.other.readwrite"],
      ["|", "keyword.operator.bitwise"],
      ["y", "variable.other.readwrite"],
    ]
  ));

test("statements", () =>
  check(
    `do { x += 1; } until x !in 0..=5;
if a in b { } else { }
import "m" as m;
m::x; global::Y;
const A = 0xff_ff; let i = 1_000; 1.5e3; 1.foo();
export A as B;
switch x { 1 => 2, _ => 3 }
try { } catch (e) { throw e; }`,
    [
      ["do", "keyword.control.loop"],
      ["+=", "keyword.operator.assignment.compound"],
      ["until", "keyword.control.loop"],
      ["!in", "keyword.operator.logical.in"],
      ["0", "constant.numeric"],
      ["..=", "keyword.operator.range"],
      ["in", "keyword.operator.logical.in"],
      ["else", "keyword.control.conditional"],
      ["import", "keyword.control.import"],
      ["as", "keyword.control.as"],
      ["m", "entity.name.namespace"],
      ["m", "entity.name.namespace"],
      ["global", "variable.language.global"],
      ["A", "variable.other.constant"],
      ["0xff_ff", "constant.numeric.hex"],
      ["1_000", "constant.numeric.decimal"],
      ["1.5e3", "constant.numeric.float"],
      ["1", "constant.numeric.decimal"],
      ["foo", "entity.name.function.member"],
      ["export", "keyword.control.import"],
      ["=>", "keyword.operator.arrow"],
      ["catch", "keyword.control.trycatch"],
    ]
  ));

test("comments", () =>
  check("/* a /* b */ c */ d\n/// e\n//// f\n/** g */ h /**/ i", [
    ["c", "comment.block"],
    ["d", "variable.other.readwrite"],
    ["e", "comment.line.documentation"],
    ["// f", "comment.line.double-slash"],
    ["g", "comment.block.documentation"],
    ["h", "variable.other.readwrite"],
    ["i", "variable.other.readwrite"],
  ]));

test("definitions", () =>
  check(
    `module static;
type Foo = #{ a: int };
const C: Foo;
fn get prop(this: Foo) -> string;
fn get(x: range=, y: [Bar]) -> ;
op +(Foo, int) -> bool;
module sub { fn inner(); }`,
    [
      ["module", "storage.type.module"],
      ["static", "storage.modifier.static"],
      ["type", "storage.type"],
      ["Foo", "entity.name.type"],
      ["a", "variable.other.property"],
      ["int", "support.type"],
      ["Foo", "entity.name.type"],
      ["get", "storage.modifier.accessor"],
      ["prop", "entity.name.function"],
      ["this", "variable.language.this"],
      ["string", "support.type"],
      ["get", "entity.name.function"],
      ["range=", "support.type"],
      ["Bar", "entity.name.type"],
      ["op", "storage.type.operator"],
      ["+", "keyword.operator"],
      ["Foo", "entity.name.type"],
      ["bool", "support.type"],
      ["sub", "entity.name.namespace"],
      ["inner", "entity.name.function"],
    ]
  ));

test("`op` is only a keyword in definitions", () => {
  check("let r = op + (1 + x);\nlet s = [op * (2)]; a = op - (y);", [
    ["op", "variable.other.readwrite"],
    ["+", "keyword.operator.arithmetic"],
    ["1", "constant.numeric"],
    ["x", "variable.other.readwrite"],
    ["op", "variable.other.readwrite"],
    ["2", "constant.numeric"],
    ["op", "variable.other.readwrite"],
    ["y", "variable.other.readwrite"],
  ]);
  // The same at the start of a line, but there is a space before the parenthesis.
  check("let op = 1;\nop + (1 + x);\nop = (2);\n{ op * (y) }", [
    ["op", "variable.other.readwrite"],
    ["op", "variable.other.readwrite"],
    ["+", "keyword.operator.arithmetic"],
    ["x", "variable.other.readwrite"],
    ["op", "variable.other.readwrite"],
    ["=", "keyword.operator.assignment"],
    ["op", "variable.other.readwrite"],
    ["y", "variable.other.readwrite"],
  ]);
  check("op + (A, B) -> C;", [
    ["op", "storage.type.operator"],
    ["A", "entity.name.type"],
    ["B", "entity.name.type"],
    ["C", "entity.name.type"],
  ]);
  check("module a { op -(A) -> B; op near(C, D); }\n/** x */ op +(E);\n  op *(F);", [
    ["op", "storage.type.operator"],
    ["-", "keyword.operator"],
    ["A", "entity.name.type"],
    ["op", "storage.type.operator"],
    ["near", "keyword.operator"],
    ["D", "entity.name.type"],
    ["op", "storage.type.operator"],
    ["E", "entity.name.type"],
    ["op", "storage.type.operator"],
    ["F", "entity.name.type"],
  ]);
});

// If something is not closed, the rest of the file has the wrong color.
test("nothing is left open in the test data", () => {
  const files = fs
    .readdirSync(path.join(root, "testdata"), { recursive: true })
    .filter(name => name.endsWith(".rhai"));
  assert.ok(files.length > 50, `${files.length} files`);

  for (const name of files) {
    const source = fs.readFileSync(path.join(root, "testdata", name), "utf8");
    const { all } = tokenize(`${source}\n;MARKER;`);
    const marker = all.find(t => t.text === "MARKER");
    assert.deepEqual(
      marker?.scopes,
      ["source.rhai", "variable.other.readwrite.rhai"],
      name
    );
  }
});
