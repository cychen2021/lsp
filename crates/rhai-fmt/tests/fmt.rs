use test_case::test_case;

#[test_case("simple", include_str!("../../../testdata/valid/simple.rhai"))]
#[test_case("array", include_str!("../../../testdata/valid/array.rhai"))]
#[test_case("assignment", include_str!("../../../testdata/valid/assignment.rhai"))]
#[test_case("comments", include_str!("../../../testdata/valid/comments.rhai"))]
#[test_case("fibonacci", include_str!("../../../testdata/valid/fibonacci.rhai"))]
#[test_case("for1", include_str!("../../../testdata/valid/for1.rhai"))]
#[test_case("for2", include_str!("../../../testdata/valid/for2.rhai"))]
#[test_case("function_decl1", include_str!("../../../testdata/valid/function_decl1.rhai"))]
#[test_case("function_decl2", include_str!("../../../testdata/valid/function_decl2.rhai"))]
#[test_case("function_decl3", include_str!("../../../testdata/valid/function_decl3.rhai"))]
#[test_case("function_decl4", include_str!("../../../testdata/valid/function_decl4.rhai"))]
#[test_case("if1", include_str!("../../../testdata/valid/if1.rhai"))]
#[test_case("if2", include_str!("../../../testdata/valid/if2.rhai"))]
#[test_case("loop", include_str!("../../../testdata/valid/loop.rhai"))]
#[test_case("mat_mul", include_str!("../../../testdata/valid/mat_mul.rhai"))]
#[test_case("module", include_str!("../../../testdata/valid/module.rhai"))]
#[test_case("oop", include_str!("../../../testdata/valid/oop.rhai"))]
#[test_case("op1", include_str!("../../../testdata/valid/op1.rhai"))]
#[test_case("op2", include_str!("../../../testdata/valid/op2.rhai"))]
#[test_case("op3", include_str!("../../../testdata/valid/op3.rhai"))]
#[test_case("primes", include_str!("../../../testdata/valid/primes.rhai"))]
#[test_case("speed_test", include_str!("../../../testdata/valid/speed_test.rhai"))]
#[test_case("string", include_str!("../../../testdata/valid/string.rhai"))]
#[test_case("strings_map", include_str!("../../../testdata/valid/strings_map.rhai"))]
#[test_case("switch", include_str!("../../../testdata/valid/switch.rhai"))]
#[test_case("while", include_str!("../../../testdata/valid/while.rhai"))]
#[test_case("char", include_str!("../../../testdata/valid/char.rhai"))]
#[test_case("throw_try_catch", include_str!("../../../testdata/valid/throw_try_catch.rhai"))]
#[test_case("optional_ops", include_str!("../../../testdata/valid/optional_ops.rhai"))]
#[test_case("string_escape", include_str!("../../../testdata/valid/string_escape.rhai"))]
#[test_case("template", include_str!("../../../testdata/valid/template.rhai"))]
#[test_case("syntax_1_28", include_str!("../../../testdata/valid/syntax_1_28.rhai"))]
#[test_case("unary_ops", include_str!("../../../testdata/valid/unary_ops.rhai"))]
fn format(name: &str, src: &str) {
    let formatted = rhai_fmt::format_source(src, Default::default());
    insta::with_settings!(
        { snapshot_suffix => name },
        {
            insta::assert_snapshot!(formatted);
        }
    );
}

/// Everything that can be compiled must stay the same script after formatting,
/// and formatting it again must not change anything.
#[test]
fn format_preserves_scripts() {
    let testdata = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata");
    let mut scripts = include_str!("../../rhai-rowan/tests/differential/valid.rhai")
        .split("\n\n")
        .map(|s| (s.to_string(), s.to_string()))
        .collect::<Vec<_>>();
    for dir in ["valid", "benchmarks", "rhai-scripts"] {
        for entry in std::fs::read_dir(testdata.join(dir)).unwrap() {
            let path = entry.unwrap().path();
            // Custom operators are not known when only the source is given.
            if path.ends_with("operators.rhai") {
                continue;
            }
            if path.extension().map_or(false, |ext| ext == "rhai") {
                let src = std::fs::read_to_string(&path).unwrap();
                scripts.push((path.display().to_string(), src));
            }
        }
    }

    let tokens = |src: &str| {
        let parse = rhai_rowan::parser::Parser::new(src).parse_script();
        let tokens = parse
            .clone_syntax()
            .descendants_with_tokens()
            .filter_map(|t| t.into_token())
            .map(|t| t.text().trim().to_string())
            .filter(|t| !matches!(t.as_str(), "" | "," | ";"))
            .collect::<Vec<_>>();
        (tokens, parse.errors.is_empty())
    };

    let mut failures = Vec::new();
    for (name, src) in scripts {
        // `fuzzing_seed_corpus_all.rhai` is not a valid script.
        if !tokens(&src).1 {
            continue;
        }

        let formatted = rhai_fmt::format_source(&src, Default::default());
        if tokens(&src) != tokens(&formatted) {
            failures.push(format!("changed: {name}\n--->\n{formatted}"));
        }
        let again = rhai_fmt::format_source(&formatted, Default::default());
        if again != formatted {
            failures.push(format!(
                "not idempotent: {name}\n--->\n{}",
                diff(&formatted, &again)
            ));
        }
    }

    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

/// Only the statement with a comment that we cannot handle is left as it was.
#[test]
fn format_unusual_comments() {
    let src = "let  a = 1;\nfn  foo(a) {\nlet  b = 2;\nbar(1 /* one */,  2 /* two */ , /* three */);\nlet  c = 3; }\n";
    let formatted = rhai_fmt::format_source(src, Default::default());
    assert_eq!(
        formatted,
        "let a = 1;\nfn foo(a) {\n  let b = 2;\n  bar(1 /* one */,  2 /* two */ , /* three */);\n  let c = 3;\n}\n"
    );
}

/// Definitions are not formatted yet, make sure that they are at least left alone.
#[test]
fn format_definitions() {
    for src in [
        include_str!("../../../testdata/definitions/standard/__static__.d.rhai"),
        include_str!("../../../testdata/definitions/custom/__static__.d.rhai"),
    ] {
        assert_eq!(rhai_fmt::format_source(src, Default::default()), src);
    }
}

/// The lines that are different.
fn diff(a: &str, b: &str) -> String {
    a.lines()
        .zip(b.lines())
        .filter(|(a, b)| a != b)
        .take(5)
        .map(|(a, b)| format!("- {a:?}\n+ {b:?}\n"))
        .collect()
}
