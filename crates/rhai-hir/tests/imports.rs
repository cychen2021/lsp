use rhai_hir::Hir;
use rhai_rowan::parser::Parser;

#[test]
fn test_relative_import() {
    let root_src = r#"
import "./module.rhai" as m;

m::x;
"#;

    let module_src = r#"
export const x = 1;
"#;

    let mut hir = Hir::new();

    hir.add_source(
        &"test:///root.rhai".parse().unwrap(),
        &Parser::new(root_src).parse_script().into_syntax(),
    );
    hir.add_source(
        &"test:///module.rhai".parse().unwrap(),
        &Parser::new(module_src).parse_script().into_syntax(),
    );

    hir.resolve_all();

    assert!(hir.errors().is_empty());
}

#[test]
fn test_import_sub_modules() {
    let root_src = r#"
import "./foo.rhai" as foo;

foo::bar::baz;
"#;

    let foo_src = r#"
import "./bar.rhai" as bar;
"#;

    let bar_src = r#"
export const baz = 1;
"#;

    let mut hir = Hir::new();

    hir.add_source(
        &"test:///root.rhai".parse().unwrap(),
        &Parser::new(root_src).parse_script().into_syntax(),
    );
    hir.add_source(
        &"test:///foo.rhai".parse().unwrap(),
        &Parser::new(foo_src).parse_script().into_syntax(),
    );
    hir.add_source(
        &"test:///bar.rhai".parse().unwrap(),
        &Parser::new(bar_src).parse_script().into_syntax(),
    );

    hir.resolve_all();

    assert!(hir.errors().is_empty());
}

#[test]
fn test_missing_modules() {
    let root_src = r#"
import "./foo.rhai" as foo;

"#;

    let mut hir = Hir::new();

    hir.add_source(
        &"test:///root.rhai".parse().unwrap(),
        &Parser::new(root_src).parse_script().into_syntax(),
    );

    hir.resolve_all();

    assert_eq!(hir.missing_modules().len(), 1);
}

/// Only methods with a type can be called without the name of the module.
#[test]
fn test_imported_methods() {
    let sources = [
        ("inner", "fn int.nested() { 1.5 } fn int.both() { 1.5 }"),
        (
            "outer",
            "import \"inner\" as i;
fn int.typed() { \"a\" }
fn int.both() { \"a\" }
fn int.own() { \"a\" }
fn int.untyped_own() { \"a\" }
fn array.len() { \"a\" }
private fn int.hidden() { 1 }
fn untyped() { 1 }
fn param(a) { 1 }",
        ),
        ("late", "fn int.late() { 1 } fn int.typed() { 1 }"),
        (
            "main",
            "
let before = 5.typed();
import \"outer\" as m;
fn int.own() { 'a' }
fn untyped_own() { 'a' }
let typed = 5.typed();
let nested = 5.nested();
let both = 5.both();
let own = 5.own();
let untyped_own = 5.untyped_own();
let native = [1].len();
let hidden = 5.hidden();
let untyped = 5.untyped();
let param = 5.param();
{ import \"late\" as l; let inside = 5.late(); let last = 5.typed(); }
let outside = 5.late();
fn f() { let in_function = 5.typed(); let path = m::untyped(); }
",
        ),
    ];

    let mut hir = Hir::new();
    hir.add_source(
        &"test:///static.d.rhai".parse().unwrap(),
        &Parser::new("module static;\nfn len(array: array) -> int;")
            .parse_def()
            .into_syntax(),
    );
    for (name, src) in sources {
        let parse = Parser::new(src).parse_script();
        assert!(parse.errors.is_empty());
        hir.add_source(
            &format!("test:///{name}.rhai").parse().unwrap(),
            &parse.into_syntax(),
        );
    }
    hir.resolve_all();

    assert_eq!(hir.errors().len(), 0, "{:?}", hir.errors());

    for (name, ty) in [
        ("before", "?"),
        ("typed", "string"),
        ("nested", "float"),
        ("both", "string"),
        ("own", "char"),
        ("untyped_own", "string"),
        ("native", "string"),
        ("hidden", "?"),
        ("untyped", "?"),
        ("param", "?"),
        ("inside", "int"),
        ("last", "int"),
        ("outside", "?"),
        ("in_function", "string"),
        ("path", "int"),
    ] {
        let (_, data) = hir
            .symbols()
            .find(|(_, s)| s.kind.is_decl() && s.name(&hir) == Some(name))
            .unwrap();
        assert_eq!(data.ty.fmt(&hir).to_string(), ty, "type of {name}");
    }
}
