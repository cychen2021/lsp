use rhai_hir::Hir;
use rhai_rowan::parser::Parser;

#[test]
fn test_global_definition() {
    let root_src = r#"
global::print();
"#;

    let global_src = r#"
module global;

fn print();
"#;

    let mut hir = Hir::new();

    hir.add_source(
        &"test:///root.rhai".parse().unwrap(),
        &Parser::new(root_src).parse_script().into_syntax(),
    );
    hir.add_source(
        &"test:///global.d.rhai".parse().unwrap(),
        &Parser::new(global_src).parse_def().into_syntax(),
    );

    hir.resolve_all();

    assert!(hir.errors().is_empty());
}

#[test]
fn test_static_module() {
    let root_src = r#"
print("hello");
"#;

    let global_src = r#"
module static;

fn print();
"#;

    let mut hir = Hir::new();

    hir.add_source(
        &"test:///root.rhai".parse().unwrap(),
        &Parser::new(root_src).parse_script().into_syntax(),
    );
    hir.add_source(
        &"test:///static.d.rhai".parse().unwrap(),
        &Parser::new(global_src).parse_def().into_syntax(),
    );

    hir.resolve_all();

    assert!(hir.errors().is_empty());
}

#[test]
fn test_define_file() {
    let root_src = r#"
print("hello");
"#;

    let global_src = r#"
module;

fn print();
"#;

    let mut hir = Hir::new();

    hir.add_source(
        &"test:///root.rhai".parse().unwrap(),
        &Parser::new(root_src).parse_script().into_syntax(),
    );
    hir.add_source(
        &"test:///root.d.rhai".parse().unwrap(),
        &Parser::new(global_src).parse_def().into_syntax(),
    );

    hir.resolve_all();

    assert!(hir.errors().is_empty());
}

#[test]
fn test_define_file_explicitly() {
    let root_src = r#"
print("hello");
"#;

    let global_src = r#"
module "./root.rhai";

fn print();
"#;

    let mut hir = Hir::new();

    hir.add_source(
        &"test:///root.rhai".parse().unwrap(),
        &Parser::new(root_src).parse_script().into_syntax(),
    );
    hir.add_source(
        &"test:///root.d.rhai".parse().unwrap(),
        &Parser::new(global_src).parse_def().into_syntax(),
    );

    hir.resolve_all();

    assert!(hir.errors().is_empty());
}

/// Types that are not in our syntax can still be displayed.
#[test]
fn test_generated_types() {
    let src = r#"module static;

fn range_param(string: string, range: range=) -> CharsStream;

fn broken(_: Plain>>, b: Type With Spaces) -> Plain; 2];

fn not_annotated(_: ?) -> ;

fn void();

fn union(a: int | String, b: #{
    x: int,
}) -> [int | float];

op ~~>(range=, Plain>) -> bool;
"#;

    let mut hir = Hir::new();
    let parse = Parser::new(src).parse_def();
    assert!(parse.errors.is_empty(), "{:?}", parse.errors);
    hir.add_source(
        &"test:///static.d.rhai".parse().unwrap(),
        &parse.into_syntax(),
    );
    hir.resolve_all();

    let signature = |name: &str| {
        hir.symbols()
            .find_map(|(_, data)| match &data.kind {
                rhai_hir::symbol::SymbolKind::Fn(f) if f.name == name => {
                    Some(data.ty.fmt(&hir).to_string())
                }
                rhai_hir::symbol::SymbolKind::Op(op) if op.name == name => Some(op.signature(&hir)),
                _ => None,
            })
            .unwrap()
    };

    assert_eq!(
        signature("range_param"),
        "fn (string: string, range: range=) -> CharsStream"
    );
    assert_eq!(
        signature("broken"),
        "fn (_: Plain>>, b: Type With Spaces) -> Plain; 2]"
    );
    assert_eq!(signature("not_annotated"), "fn (_: ?) -> ?");
    assert_eq!(signature("void"), "fn () -> ()");
    assert_eq!(
        signature("union"),
        "fn (a: int | String, b: #{x: int}) -> [int | float]"
    );
    assert_eq!(signature("~~>"), "(range=, Plain>) -> bool");
}
