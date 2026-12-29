// #![warn(clippy::pedantic)]
#![allow(
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::derive_partial_eq_without_eq,
    clippy::doc_markdown,
    clippy::enum_glob_use,
    clippy::items_after_statements,
    clippy::match_like_matches_macro,
    clippy::match_same_arms,
    clippy::module_name_repetitions,
    clippy::must_use_candidate,
    clippy::needless_pass_by_value,
    clippy::similar_names,
    clippy::too_many_lines,
    clippy::unused_self,
    clippy::vec_init_then_push,
    clippy::wildcard_imports,
    clippy::cast_possible_truncation
)]

mod algorithm;
mod comments;
mod cst;
mod expr;
mod item;
mod path;
mod ring;
mod source;
mod util;

pub mod options;

pub use options::Options;
use rhai_rowan::{
    ast::{AstNode, Item, Rhai, RhaiDef},
    parser::Parser,
    syntax::{
        SyntaxElement,
        SyntaxKind::{self, *},
        SyntaxNode,
    },
    TextRange,
};
use std::collections::HashSet;

pub use algorithm::Formatter;

/// Format a syntax tree.
///
/// Formatting never removes or changes anything but whitespace and separators:
/// statements where this would happen (e.g. there is a comment in an unusual place)
/// are left as they are.
#[must_use]
pub fn format_syntax(cst: impl Into<SyntaxElement>, options: Options) -> String {
    let element = cst.into();
    let formatted = format_element(element.clone(), &options, &HashSet::new());

    let root = match element {
        SyntaxElement::Node(node) if Rhai::can_cast(&node) || RhaiDef::can_cast(&node) => node,
        _ => return formatted,
    };

    if is_preserved(&root, &formatted) {
        return formatted;
    }

    let mut verbatim = HashSet::new();
    collect_verbatim(&root, &options, &mut verbatim);

    let formatted = format_element(root.clone(), &options, &verbatim);

    if is_preserved(&root, &formatted) {
        formatted
    } else {
        tracing::warn!("the source could not be formatted without losing parts of it");
        root.to_string()
    }
}

/// Collect the statements inside the node that cannot be formatted.
///
/// The innermost ones are preferred so that as little as possible is left unformatted.
fn collect_verbatim(node: &SyntaxNode, options: &Options, verbatim: &mut HashSet<TextRange>) {
    for child in node.children() {
        if !Item::can_cast(&child) {
            collect_verbatim(&child, options, verbatim);
            continue;
        }

        let is_preserved = |verbatim: &HashSet<TextRange>| {
            is_preserved(&child, &format_element(child.clone(), options, verbatim))
        };

        if !is_preserved(verbatim) {
            collect_verbatim(&child, options, verbatim);

            if !is_preserved(verbatim) {
                verbatim.insert(child.text_range());
            }
        }
    }
}

#[must_use]
pub fn format_source(src: &str, options: Options) -> String {
    let cst = if rhai_rowan::util::is_rhai_def(src) {
        Parser::new(src).parse_def().into_syntax()
    } else {
        Parser::new(src).parse_script().into_syntax()
    };

    format_syntax(cst, options)
}

#[allow(clippy::missing_panics_doc)]
fn format_element(
    element: impl Into<SyntaxElement>,
    options: &Options,
    verbatim: &HashSet<TextRange>,
) -> String {
    let mut s = Vec::new();
    let mut formatter = Formatter::new_with_options(&mut s, options.clone());
    formatter.verbatim = verbatim.clone();
    formatter.format(element).unwrap();
    // SAFETY: we only print valid UTF-8.
    unsafe { String::from_utf8_unchecked(s) }
}

/// Whether everything is still there after formatting.
fn is_preserved(original: &SyntaxNode, formatted: &str) -> bool {
    let parser = Parser::new(formatted);
    let formatted = if RhaiDef::can_cast(original) {
        parser.parse_def()
    } else {
        parser.parse_script()
    }
    .into_syntax();
    significant_tokens(original).eq(significant_tokens(&formatted))
}

/// All tokens except for whitespace and separators that might be added or removed.
fn significant_tokens(node: &SyntaxNode) -> impl Iterator<Item = (SyntaxKind, String)> {
    node.descendants_with_tokens()
        .filter_map(SyntaxElement::into_token)
        .filter(|t| match t.kind() {
            WHITESPACE | PUNCT_COMMA => false,
            // It is the body of the closure in `|x|;`.
            PUNCT_SEMI => t.parent().map_or(false, |p| p.kind() == EXPR_CLOSURE),
            _ => true,
        })
        .map(|t| {
            let text = match t.kind() {
                COMMENT_LINE | COMMENT_LINE_DOC | COMMENT_BLOCK | COMMENT_BLOCK_DOC => {
                    t.text().trim()
                }
                _ => t.text(),
            };
            (t.kind(), text.to_string())
        })
}
