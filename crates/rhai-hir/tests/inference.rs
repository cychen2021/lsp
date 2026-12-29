use rhai_hir::{symbol::ReferenceTarget, symbol::SymbolKind, Hir, Symbol};
use rhai_rowan::parser::Parser;

const STANDARD: &str = include_str!("../../../testdata/definitions/standard/__static__.d.rhai");
const BUILTIN: &str = include_str!("../../../testdata/definitions/standard/__builtin__.d.rhai");
const OPERATORS: &str =
    include_str!("../../../testdata/definitions/standard/__builtin-operators__.d.rhai");

fn hir(script: &str, definitions: &[&str]) -> Hir {
    let mut hir = Hir::new();

    for (i, src) in definitions.iter().enumerate() {
        let parse = Parser::new(src).parse_def();
        assert!(parse.errors.is_empty(), "{:?}", parse.errors);
        hir.add_source(
            &format!("test:///{i}.d.rhai").parse().unwrap(),
            &parse.into_syntax(),
        );
    }

    let parse = Parser::new(script).parse_script();
    assert!(parse.errors.is_empty(), "{:?}", parse.errors);
    hir.add_source(&"test:///root.rhai".parse().unwrap(), &parse.into_syntax());
    hir.resolve_all();
    // The result must not depend on the previous one.
    hir.resolve_all();
    hir
}

fn find(hir: &Hir, name: &str) -> Symbol {
    let source = hir
        .source_of(&"test:///root.rhai".parse().unwrap())
        .unwrap();
    hir.symbols()
        .find(|(_, data)| {
            data.source.source == Some(source)
                && matches!(&data.kind, SymbolKind::Fn(_) | SymbolKind::Decl(_))
                && data.name(hir) == Some(name)
        })
        .unwrap_or_else(|| panic!("{name} was not found"))
        .0
}

fn type_of(hir: &Hir, name: &str) -> String {
    hir[find(hir, name)].ty.fmt(hir).to_string()
}

/// Check the types of variables.
#[track_caller]
fn check(definitions: &[&str], script: &str, expected: &[(&str, &str)]) {
    let hir = hir(script, definitions);
    for (name, ty) in expected {
        assert_eq!(type_of(&hir, name), *ty, "type of {name}");
    }
}

#[test]
fn unknown_operands() {
    let script = "
fn add(a, b) { a + b }
fn add_one(a) { a + 1 }
fn compare(a, b) { a < b }
fn negate(a) { -a }
let x = add(1, 2);
let y = 1 + 2;
let z = 1 + 2.5;
let s = \"a\" + 1;
";

    check(
        &[STANDARD, BUILTIN, OPERATORS],
        script,
        &[
            ("add", "fn (a: ?, b: ?) -> ?"),
            ("add_one", "fn (a: ?) -> ?"),
            ("compare", "fn (a: ?, b: ?) -> bool"),
            ("negate", "fn (a: ?) -> ?"),
            ("x", "?"),
            ("y", "int"),
            ("z", "float"),
            ("s", "string"),
        ],
    );

    // Without any definitions.
    check(
        &[],
        script,
        &[
            ("add", "fn (a: ?, b: ?) -> ?"),
            ("y", "int"),
            ("z", "float"),
        ],
    );
}

#[test]
fn return_types() {
    check(
        &[],
        "
fn last() { let a = 1; let b = \"a\"; b }
fn semicolon() { 1; }
fn nothing() { let a = 1; }
fn empty() {}
fn early(a) { if a { return 1; } \"a\" }
fn early_same(a) { if a { return 1; } 2 }
fn early_void(a) { if a { return; } 2 }
fn no_else(a) { if a { 1 } }
fn with_else(a) { if a { 1 } else if a == 2 { 1.5 } else { 2 } }
fn throws(a) { if a { throw 1; } else { 2 } }
fn closure() { let f = |a| { return 1; }; 2.5 }
fn switches(a) { switch a { 1 => 1, _ => 2 } }
fn no_default(a) { switch a { 1 => 1 } }
fn loops() { loop { break 1; } }
fn whiles() { while true { } }
fn assigns() { let a = 1; a = 2 }
fn tries() { try { 1 } catch (e) { 2 } }
fn recursive(n) { if n <= 1 { 1 } else { recursive(n - 1) } }
",
        &[
            ("last", "fn () -> string"),
            ("semicolon", "fn () -> int"),
            ("nothing", "fn () -> ()"),
            ("empty", "fn () -> ()"),
            ("early", "fn (a: ?) -> string | int"),
            ("early_same", "fn (a: ?) -> int"),
            ("early_void", "fn (a: ?) -> int | ()"),
            ("no_else", "fn (a: ?) -> int | ()"),
            ("with_else", "fn (a: ?) -> int | float"),
            ("throws", "fn (a: ?) -> int"),
            ("closure", "fn () -> float"),
            ("switches", "fn (a: ?) -> int"),
            ("no_default", "fn (a: ?) -> int | ()"),
            ("loops", "fn () -> int"),
            ("whiles", "fn () -> ()"),
            ("assigns", "fn () -> ()"),
            ("tries", "fn () -> int"),
            ("recursive", "fn (n: ?) -> ?"),
        ],
    );
}

#[test]
fn variables() {
    check(
        &[],
        "
let i = 0;
i = i + 1;
let changed = 1;
changed = \"a\";
let sum = 0;
sum += 1.5;
let late;
late = 5;
let unknown = 1;
fn f(a) { let local = 1; local = a; local }
let array = [1, 2];
let mixed = [1, \"a\"];
let empty = [];
let first = array[0];
let object = #{ a: 1, b: #{ c: \"d\" } };
let nested = object.b.c;
let by_name = object[\"a\"];
let chars = \"abc\"[0];
let slice = \"abc\"[0..1];
let range = 0..10;
for (item, index) in array { let x = item; let y = index; }
for number in 0..=5 { let z = number; }
let fallback = late ?? \"a\";
let maybe = object?.a;
",
        &[
            ("i", "int"),
            ("changed", "int | string"),
            ("sum", "int | float"),
            ("late", "() | int"),
            ("local", "?"),
            ("array", "[int]"),
            ("mixed", "[int | string]"),
            ("empty", "array"),
            ("first", "int"),
            ("nested", "string"),
            ("by_name", "int"),
            ("chars", "char"),
            ("slice", "string"),
            ("range", "range"),
            ("x", "int"),
            ("y", "int"),
            ("z", "int"),
            ("fallback", "int | string"),
            ("maybe", "int"),
        ],
    );
}

#[test]
fn methods() {
    let hir = hir(
        "
fn int.double() { this * 2 }
fn untyped(a) { this + a }
let arr = [1, 2, 3];
let len = arr.len();
let text = \"abc\";
let text_len = text.len;
let upper = text.to_upper();
let doubled = 5.double();
let chained = text.to_upper().len();
let plain = len(arr);
let popped = arr.pop();
let certain = unknown.len();
let nope = arr.does_not_exist();
",
        &[STANDARD, BUILTIN, OPERATORS],
    );

    for (name, ty) in [
        ("len", "int"),
        ("text_len", "int"),
        ("upper", "string"),
        ("double", "fn () -> int"),
        ("doubled", "int"),
        ("chained", "int"),
        ("plain", "int"),
        ("popped", "?"),
        ("certain", "int"),
        ("nope", "?"),
    ] {
        assert_eq!(type_of(&hir, name), ty, "type of {name}");
    }

    // (name of the variable that has the call as its value, type of the receiver)
    for (name, receiver) in [("len", "array"), ("upper", "string"), ("plain", "array")] {
        let value = hir[find(&hir, name)].kind.as_decl().unwrap().value.unwrap();
        let callee = hir[value].kind.as_call().unwrap().lhs.unwrap();
        let reference = match &hir[callee].kind {
            SymbolKind::Binary(b) => b.rhs.unwrap(),
            _ => callee,
        };
        let target = match hir[reference].target() {
            Some(ReferenceTarget::Symbol(s)) => s,
            _ => panic!("no target for {name}"),
        };
        let (_, ty) = hir.params(target).next().unwrap();
        assert_eq!(ty.fmt(&hir).to_string(), receiver);
        assert!(hir[target]
            .kind
            .as_fn()
            .unwrap()
            .references
            .contains(&reference));
    }
}

#[test]
fn custom_types() {
    check(
        &["
module static;

type Alias = Foo;

fn new_foo(x: int) -> Foo;
fn get name(this: Foo) -> string;
fn set value(this: Foo, value: float);
fn index$get$(this: Foo, index: int) -> Bar;
fn bar(this: Foo) -> Bar;
fn bar(this: Bar) -> int;
fn overloaded(a: int) -> int;
fn overloaded(a: string) -> string;
fn overloaded(a: int, b: int) -> Foo;
fn aliased() -> Alias;
fn result(a: int) -> Result<Foo, Box<EvalAltResult>>;
op +(Foo, int) -> Bar;
op -(Foo) -> Bar;
"],
        "
let foo = new_foo(1);
let name = foo.name;
let value = foo.value;
let bar = foo.bar();
let bar_bar = foo.bar().bar();
let indexed = foo[0];
let one = overloaded(1);
let two = overloaded(\"a\");
let three = overloaded(1, 2);
fn f(a) { let any = overloaded(a); let any_bar = a.bar(); }
let sum = foo + 1;
let negative = -foo;
let from_alias = aliased().bar();
let from_result = result(1).bar();
",
        &[
            ("foo", "Foo"),
            ("name", "string"),
            ("value", "float"),
            ("bar", "Bar"),
            ("bar_bar", "int"),
            ("indexed", "Bar"),
            ("one", "int"),
            ("two", "string"),
            ("three", "Foo"),
            ("any", "?"),
            ("any_bar", "?"),
            ("sum", "Bar"),
            ("negative", "Bar"),
            ("from_alias", "Bar"),
            ("from_result", "Bar"),
        ],
    );
}

/// The priorities are the same as in Rhai.
#[test]
fn script_functions_first() {
    check(
        &["module static;
fn len(a: array) -> int;
fn size(a: array) -> int;
fn size(a: string) -> string;
fn count(a: array) -> int;"],
        "
fn len() { \"script\" }
fn size(a) { 1.5 }
fn int.count() { 'a' }
fn count() { true }
let array = [1];
let len = array.len();
let len_fn = len(array);
let size_fn = size(array);
let size = array.size();
let count = 1.count();
let other_count = array.count();
fn f(a) { let unknown_count = a.count(); }
let map = #{ len: 1, size: |a| 1.5 };
let field = map.size(1);
",
        &[
            ("len_fn", "int"),
            ("size_fn", "float"),
            ("other_count", "bool"),
            ("unknown_count", "?"),
            ("field", "float"),
        ],
    );
}

/// Properties are not variables or functions.
#[test]
fn accessors_are_not_functions() {
    let hir = hir(
        "let a = name;",
        &["module static; fn get name(this: Foo) -> string;"],
    );
    assert_eq!(hir.errors().len(), 1);
}

#[test]
fn removed_definitions() {
    let mut hir = hir(
        "let foo = new_foo(); let array = [foo];",
        &["module static; type Foo = int; fn new_foo() -> Foo;"],
    );
    assert_eq!(type_of(&hir, "array"), "[Foo]");

    let source = hir.source_of(&"test:///0.d.rhai".parse().unwrap()).unwrap();
    hir.remove_source(source);
    assert_eq!(type_of(&hir, "array"), "?");
    hir.resolve_all();
    assert_eq!(type_of(&hir, "array"), "array");
}

#[test]
fn recursive_aliases() {
    let mut hir = Hir::new();
    hir.add_source(
        &"file:///a.d.rhai".parse().unwrap(),
        &Parser::new(
            "module static; type A = B; type B = A; fn a() -> A; fn b() -> B; fn c(x: A); fn c(x: B);",
        )
        .parse_def()
        .into_syntax(),
    );
    hir.add_source(
        &"file:///a.rhai".parse().unwrap(),
        &Parser::new(
            "let x = if true { a() } else { b() }; let y = [a(), b()]; c(a()); a() == b();",
        )
        .parse_script()
        .into_syntax(),
    );
    hir.resolve_all();
}

/// The same as what the functions of Rhai pass to closures.
#[test]
fn closure_parameters() {
    check(
        &[STANDARD, BUILTIN, OPERATORS],
        "
let ints = [1, 2];
let mapped = ints.map(|ma| ma + 1);
let chars = ['a'];
chars.map(|a, a_i| a);
let nested = [[1.5]].map(|b| b.map(|c| c));
let filtered = ints.filter(|| { let d = this; true });
ints.filter(|idx| { let e = this; true });
chars.for_each(|f| { let g = this; });
chars.reduce(|h, j, k| h + j, 0);
['a'].sort(|l, m| l < m);
map(ints, |n| n);
[1.5].zip(['a'], |o, p, q| o);
#{ x: 1, y: \"a\" }.filter(|r, s| true);
#{ x: 1.5 }.filter(|t| { let u = this; true });
#{}.filter(|v, w| true);
let assigned = [1];
assigned = assigned.map(|x| x);
let variable = |y| y;
ints.map(ints, |z| z);
fn f(array) { array.map(|aa, ab| aa); }
",
        &[
            ("ma", "int"),
            ("a", "char"),
            ("a_i", "int"),
            ("mapped", "array"),
            ("b", "[float]"),
            ("c", "float"),
            ("d", "int"),
            ("e", "?"),
            ("f", "int"),
            ("g", "char"),
            ("h", "?"),
            ("j", "char"),
            ("k", "int"),
            ("l", "char"),
            ("m", "char"),
            ("n", "int"),
            ("o", "float"),
            ("p", "char"),
            ("q", "int"),
            ("r", "string"),
            ("s", "int | string"),
            ("t", "string"),
            ("u", "float"),
            ("v", "string"),
            ("w", "?"),
            ("x", "int"),
            ("y", "?"),
            ("z", "?"),
            ("aa", "?"),
            ("ab", "?"),
        ],
    );

    // Functions of scripts have priority.
    check(
        &[STANDARD],
        "
fn map(f) { f.call(\"a\") }
[1].map(|a| a);
",
        &[("a", "?")],
    );
}
