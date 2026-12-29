//! Runs the same scripts through `Engine::compile` and our parser.
//!
//! The tests fail if one accepts something that the other rejects.
//!
//! Misplaced doc comments are deliberately not covered: whether Rhai rejects them depends on
//! its `metadata` feature, we always accept them. Shebangs are only skipped by Rhai when it
//! reads a file, so we accept them as well.

use rhai_rowan::{parser::Parser, syntax::SyntaxKind::*};
use std::{fs, path::Path};

fn engine() -> rhai::Engine {
    let mut engine = rhai::Engine::new();
    engine.set_max_expr_depths(0, 0);
    engine.set_optimization_level(rhai::OptimizationLevel::None);
    engine
}

/// Returns a description of the disagreement, if any.
fn compare(engine: &rhai::Engine, src: &str) -> Option<String> {
    let rhai = engine.compile(src);
    let ours = Parser::new(src).parse_script();

    assert_eq!(
        ours.clone_syntax().to_string(),
        src,
        "the syntax tree must contain the entire source"
    );

    match (rhai, ours.errors.first()) {
        (Ok(_), Some(err)) => Some(format!("only we reject {src:?}: {err}")),
        (Err(err), None) => Some(format!("only Rhai rejects {src:?}: {err}")),
        _ => None,
    }
}

/// All scripts, without shebangs, as those are not supported by `Engine::compile`.
fn scripts() -> Vec<(String, String)> {
    let testdata = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata");
    let mut scripts = Vec::new();

    for dir in ["rhai-scripts", "valid", "benchmarks"] {
        for entry in fs::read_dir(testdata.join(dir)).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().map_or(true, |ext| ext != "rhai") {
                continue;
            }
            let mut src = fs::read_to_string(&path).unwrap();
            if src.starts_with("#!") {
                src = src.split_once('\n').unwrap().1.into();
            }
            scripts.push((path.display().to_string(), src));
        }
    }

    scripts.sort();
    assert!(scripts.len() > 60);
    scripts
}

#[test]
fn rhai_scripts() {
    let engine = engine();

    for (path, src) in scripts() {
        // This one uses a custom operator.
        if path.ends_with("operators.rhai") {
            continue;
        }
        // Several concatenated scripts with conflicting functions.
        if path.ends_with("fuzzing_seed_corpus_all.rhai") {
            assert_eq!(compare(&engine, &src), None);
            continue;
        }
        engine
            .compile(&src)
            .unwrap_or_else(|e| panic!("{path}: {e}"));
        let parse = Parser::new(&src).parse_script();
        assert!(parse.errors.is_empty(), "{path}: {:#?}", parse.errors);
    }
}

/// Every group of cases contains scripts that are separated by empty lines.
fn check_cases(cases: &str, valid: bool) {
    let engine = engine();
    let mut failures = Vec::new();

    for src in cases.split("\n\n").map(|s| s.trim_matches('\n')) {
        if let Some(failure) = compare(&engine, src) {
            failures.push(failure);
        } else if engine.compile(src).is_ok() != valid {
            failures.push(format!("{src:?} was expected to have valid = {valid}"));
        }
    }

    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn valid_cases() {
    check_cases(include_str!("differential/valid.rhai"), true);
}

#[test]
fn invalid_cases() {
    check_cases(include_str!("differential/invalid.rhai"), false);
}

/// Cases that cannot be in the files because of their whitespace.
#[test]
fn whitespace_cases() {
    let engine = engine();

    for src in [
        "",
        " \t\r\n\x0C",
        "\"unclosed",
        "\"unclosed \n string\"",
        "\"line \\\n continuation\"",
        "\"line \\\r\n continuation\"",
        "`new\nline`",
        "`\nnew\r\nline ${1}\r\n`",
        "`unclosed",
        "#\"new\nline\"#",
        "#\"unclosed\"",
        "'\n'",
        "'\t'",
        "42.",
        "42.\n",
        "/* unclosed",
        "/* nested /* comment */ */ 1",
        "/* nested /* comment */ 1",
        "/*/ 1 */ 2",
        "/***/ 2",
        "1 // comment",
        "1\r\n// comment\r\n+ 1",
        "|| \n",
    ] {
        assert_eq!(compare(&engine, src), None);
    }
}

/// Change random tokens in the scripts, and make sure that we still agree with Rhai.
///
/// Set `DIFFERENTIAL_SEED` and `DIFFERENTIAL_ITERATIONS` to look for new differences.
#[test]
fn mutated_scripts() {
    const EXTRA_TOKENS: &str =
        "do until while !in in .. ..= ?. ?? ?[ ! #\"a\"# ##\"a\"## `a${b}c` \
        `a` break return throw continue switch _ => | || fn private int \"T\" this print call \
        type_of const let export import as try catch () 1.5 1e3 1. 0x1F 'c' \"s\" true { } ( ) [ ] \
        #{ , ; : :: = += - + * ** < > && exit is default if else for loop <- ++ -- === |> ~ @ ?";

    let env =
        |name: &str, default: u64| std::env::var(name).map_or(default, |v| v.parse().unwrap());

    // Xorshift, we need no better randomness than this.
    // The state must never be 0.
    let mut state = env("DIFFERENTIAL_SEED", 0x2545_F491_4F6C_DD1D).max(1);
    let mut random = move |max: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % max as u64) as usize
    };

    // Tokens of all statements that are not too long.
    let mut statements: Vec<Vec<String>> = Vec::new();
    for (_, src) in scripts() {
        let syntax = Parser::new(&src).parse_script().into_syntax();
        for stmt in syntax.descendants().filter(|n| n.kind() == STMT) {
            let tokens: Vec<String> = stmt
                .descendants_with_tokens()
                .filter_map(|t| t.into_token())
                .filter(|t| {
                    !matches!(
                        t.kind(),
                        WHITESPACE
                            | COMMENT_LINE
                            | COMMENT_BLOCK
                            | COMMENT_LINE_DOC
                            | COMMENT_BLOCK_DOC
                    )
                })
                .map(|t| t.text().to_string())
                .collect();
            if tokens.len() < 40 {
                statements.push(tokens);
            }
        }
    }
    let script_tokens: Vec<String> = statements.iter().flatten().cloned().collect();
    let extra_tokens: Vec<String> = EXTRA_TOKENS.split_whitespace().map(Into::into).collect();

    let engine = engine();
    let mut failures = Vec::new();

    for _ in 0..env("DIFFERENTIAL_ITERATIONS", 10_000) {
        let mut tokens = statements[random(statements.len())].clone();

        for _ in 0..=random(2) {
            let i = random(tokens.len());
            let token = if random(2) == 0 {
                script_tokens[random(script_tokens.len())].clone()
            } else {
                extra_tokens[random(extra_tokens.len())].clone()
            };

            match random(5) {
                0 if tokens.len() > 1 => drop(tokens.remove(i)),
                0 | 1 => tokens.insert(i, token),
                2 => tokens[i] = token,
                3 => {
                    let other = random(tokens.len());
                    tokens.swap(i, other);
                }
                _ => {
                    let other = statements[random(statements.len())].clone();
                    tokens.splice(i..i, other);
                }
            }
        }

        let src = tokens.join(if random(3) == 0 { "" } else { " " });
        // Comments can be formed by accident, see the module docs.
        if !src.contains("/*") && !src.contains("//") {
            failures.extend(compare(&engine, &src));
        }
    }

    assert!(
        failures.is_empty(),
        "{} differences:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
