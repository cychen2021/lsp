use super::Context;
use crate::parser::parsers::parse_expr;
use crate::parser::{Parse, ParseErrorKind, Parser};
use crate::syntax::SyntaxKind::*;
use crate::T;

impl<'src> Parser<'src> {
    /// Parse Rhai definition code with [`parse_rhai_def`], and finish the parser.
    pub fn parse_def(mut self) -> Parse {
        self.execute(parse_rhai_def);
        self.finish()
    }
}

/// Parse the beginning of a rhai definition file.
///
/// It is used to determine if a given source should
/// be parsed as a definition file.
pub(crate) fn parse_def_header(ctx: &mut Context) {
    ctx.start_node(DEF_MODULE_DECL);

    // Parse doc comments if any.
    while matches!(
        require_token!(ctx in node),
        COMMENT_BLOCK_DOC | COMMENT_LINE_DOC
    ) {
        ctx.start_node(DOC);
        ctx.eat();
        ctx.finish_node();
    }

    expect_token!(ctx in node, T!["module"]);

    ctx.finish_node();
}

/// Parse a Rhai definition file.
#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
pub fn parse_rhai_def(ctx: &mut Context) {
    ctx.start_node(RHAI_DEF);

    parse_def_module_decl(ctx);

    ctx.set_statement_closed(true);
    while ctx.token().is_some() {
        if !ctx.statement_closed() {
            ctx.add_error(ParseErrorKind::ExpectedToken(T![";"]));
        }

        parse_def_stmt(ctx);
    }
    ctx.set_statement_closed(true);

    ctx.finish_node();
}

#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
pub fn parse_def_module_decl(ctx: &mut Context) {
    ctx.start_node(DEF_MODULE_DECL);

    // Parse doc comments if any.
    while matches!(
        require_token!(ctx in node),
        COMMENT_BLOCK_DOC | COMMENT_LINE_DOC
    ) {
        ctx.start_node(DOC);
        ctx.eat();
        ctx.finish_node();
    }

    parse_def_module(ctx);

    ctx.finish_node();
}

#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
pub fn parse_def_stmt(ctx: &mut Context) {
    ctx.start_node(DEF_STMT);
    let token = require_token!(ctx in node);
    ctx.set_statement_closed(false);

    if token == T![";"] {
        ctx.finish_node();
        ctx.set_statement_closed(true);
        return ctx.eat();
    }

    parse_def_item(ctx);

    if let Some(token) = ctx.token() {
        if token == T![";"] {
            ctx.eat();
            ctx.set_statement_closed(true);
        }
    }

    ctx.finish_node();
}

#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
pub fn parse_def_item(ctx: &mut Context) {
    ctx.start_node(DEF_ITEM);

    // Parse doc comments if any.
    while matches!(
        require_token!(ctx in node),
        COMMENT_BLOCK_DOC | COMMENT_LINE_DOC
    ) {
        ctx.start_node(DOC);
        ctx.eat();
        ctx.finish_node();
    }

    parse_def(ctx);

    ctx.finish_node();
}

#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
pub fn parse_def(ctx: &mut Context) {
    ctx.start_node(DEF);

    let token = require_token!(ctx in node);

    match token {
        T!["module"] => parse_def_module_inline(ctx),
        T!["import"] => parse_def_import(ctx),
        T!["const"] => parse_def_const(ctx),
        T!["let"] => parse_def_let(ctx),
        T!["fn"] => parse_def_fn(ctx),
        T!["ident"] if ctx.slice() == "op" => parse_def_op(ctx),
        T!["ident"] if ctx.slice() == "type" => parse_def_type(ctx),
        _ => {
            ctx.add_error(ParseErrorKind::UnexpectedToken);
        }
    }

    ctx.finish_node();
}

#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
pub fn parse_def_module_inline(ctx: &mut Context) {
    ctx.start_node(DEF_MODULE_INLINE);

    expect_token!(ctx in node, T!["module"]);
    parse_def_name(ctx);

    expect_token!(ctx in node, T!["{"]);

    ctx.set_statement_closed(true);
    while ctx.token().is_some() {
        if let Some(T!["}"]) = ctx.token() {
            ctx.eat();
            ctx.finish_node();
            ctx.set_statement_closed(true);
            return;
        }

        if !ctx.statement_closed() {
            ctx.add_error(ParseErrorKind::ExpectedToken(T![";"]));
        }

        parse_def_stmt(ctx);
    }

    ctx.add_error(ParseErrorKind::UnexpectedEof);

    ctx.finish_node();
}

#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
pub fn parse_def_module(ctx: &mut Context) {
    ctx.start_node(DEF_MODULE);

    expect_token!(ctx in node, T!["module"]);

    match ctx.token() {
        Some(T!["ident"] | T!["lit_str"] | T!["static"]) => {
            ctx.eat();
        }
        Some(token) if token.is_reserved_keyword() => parse_def_name(ctx),
        _ => {}
    }

    ctx.finish_node();
}

#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
pub fn parse_def_import(ctx: &mut Context) {
    ctx.start_node(DEF_IMPORT);

    expect_token!(ctx in node, T!["import"]);
    parse_expr(ctx);

    if matches!(ctx.token(), Some(T!["as"])) {
        ctx.eat();
        expect_token!(ctx in node, T!["ident"]);
    }

    ctx.finish_node();
}

#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
pub fn parse_def_const(ctx: &mut Context) {
    ctx.start_node(DEF_CONST);

    expect_token!(ctx in node, T!["const"]);
    parse_def_name(ctx);

    if let Some(T![":"]) = ctx.token() {
        ctx.eat();
        parse_type_annotation(ctx, TypePosition::End);
    }

    ctx.finish_node();
}

#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
pub fn parse_def_let(ctx: &mut Context) {
    ctx.start_node(DEF_LET);

    expect_token!(ctx in node, T!["let"]);
    parse_def_name(ctx);

    if let Some(T![":"]) = ctx.token() {
        ctx.eat();
        parse_type_annotation(ctx, TypePosition::End);
    }

    ctx.finish_node();
}

#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
pub fn parse_def_fn(ctx: &mut Context) {
    ctx.start_node(DEF_FN);

    expect_token!(ctx in node, T!["fn"]);

    let rest = ctx.rest();
    let is_accessor = matches!(&rest[..name_len(rest)], "get" | "set");

    parse_def_name(ctx);

    if is_accessor && name_len(ctx.rest()) > 0 {
        parse_def_name(ctx);
    }

    if !matches!(ctx.token(), Some(T!["("])) {
        ctx.add_error(ParseErrorKind::ExpectedToken(T!["("]));
        ctx.finish_node();
        return;
    }

    parse_typed_param_list(ctx);

    if let Some(T!["->"]) = ctx.token() {
        ctx.eat();
        parse_type_annotation(ctx, TypePosition::Return);
    }

    ctx.finish_node();
}

#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
pub fn parse_def_op(ctx: &mut Context) {
    ctx.start_node(DEF_OP);

    let token = require_token!(ctx in node);

    if !matches!(token, T!["ident"]) || ctx.slice() != "op" {
        ctx.add_error(ParseErrorKind::UnexpectedToken);
        ctx.finish_node();
        return;
    }
    ctx.eat();

    // The names of custom operators can be almost anything.
    let rest = ctx.rest();
    let name_len = rest
        .find(|c: char| c == '(' || c == ';' || c.is_whitespace())
        .unwrap_or(rest.len());

    if name_len > 0 {
        ctx.eat_raw(T!["ident"], name_len);
    } else {
        ctx.add_error(ParseErrorKind::UnexpectedToken);
        ctx.finish_node();
        return;
    }

    if !matches!(ctx.token(), Some(T!["("])) {
        ctx.add_error(ParseErrorKind::ExpectedToken(T!["("]));
        ctx.finish_node();
        return;
    }

    parse_type_list(ctx);

    if let Some(T!["->"]) = ctx.token() {
        ctx.eat();
        parse_type_annotation(ctx, TypePosition::Return);
    }

    if let Some(T!["with"]) = ctx.token() {
        parse_def_op_precedence(ctx);
    }

    ctx.finish_node();
}

#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
fn parse_def_op_precedence(ctx: &mut Context) {
    ctx.start_node(DEF_OP_PRECEDENCE);

    expect_token!(ctx in node, T!["with"]);

    expect_token!(ctx in node, T!["("]);

    expect_token!(ctx in node, T!["lit_int"]);

    if let Some(T![","]) = ctx.token() {
        ctx.eat();

        if let Some(T!["lit_int"]) = ctx.token() {
            ctx.eat();

            if let Some(T![","]) = ctx.token() {
                ctx.eat();
            }
        }
    }

    expect_token!(ctx in node, T![")"]);

    ctx.finish_node();
}

#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
pub fn parse_def_type(ctx: &mut Context) {
    ctx.start_node(DEF_TYPE);

    let token = require_token!(ctx in node);

    if !matches!(token, T!["ident"]) || ctx.slice() != "type" {
        ctx.add_error(ParseErrorKind::UnexpectedToken);
        ctx.finish_node();
        return;
    }
    ctx.eat();

    expect_token!(ctx in node, T!["ident"]);
    expect_token!(ctx in node, T!["="]);

    let token = require_token!(ctx in node);

    if token == T!["..."] {
        ctx.eat();
    } else {
        parse_type_annotation(ctx, TypePosition::End);
    }

    ctx.finish_node();
}

#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
fn parse_typed_param_list(ctx: &mut Context) {
    ctx.start_node(TYPED_PARAM_LIST);

    let start_token = require_token!(ctx in node);

    match start_token {
        T!["||"] => {
            // special case
            ctx.discard();
            ctx.insert_token(T!["|"], "|");
            ctx.insert_token(T!["|"], "|");
            ctx.finish_node();
            return;
        }
        T!["("] | T!["|"] => {
            ctx.eat();
        }
        _ => {
            ctx.eat_error(ParseErrorKind::ExpectedOneOfTokens(vec![T!["("], T!["|"]]));
            ctx.finish_node();
            return;
        }
    }

    loop {
        let token = require_token!(ctx in node);
        if matches!(
            (start_token, token),
            (T!["("], T![")"]) | (T!["|"], T!["|"])
        ) {
            ctx.eat();
            break;
        }

        parse_typed_param(ctx);

        let end_token = require_token!(ctx in node);

        match (start_token, end_token) {
            (T!["("], T![")"]) | (T!["|"], T!["|"]) => {
                ctx.eat();
                break;
            }
            (_, T![","]) => {
                ctx.eat();
            }
            _ => {
                ctx.add_error(ParseErrorKind::ExpectedToken(T![","]));
            }
        }
    }

    ctx.finish_node();
}

#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
fn parse_typed_param(ctx: &mut Context) {
    ctx.start_node(TYPED_PARAM);

    let token = require_token!(ctx in node);

    if let T!["..."] = token {
        ctx.eat();
    }

    if name_len(ctx.rest()) == 0 {
        ctx.token();
        ctx.add_error(ParseErrorKind::ExpectedOneOfTokens(vec![
            T!["_"],
            T!["ident"],
        ]));
        ctx.finish_node();
        return;
    }

    parse_def_name(ctx);

    expect_token!(ctx in node, T![":"]);

    parse_type_annotation(ctx, TypePosition::Param);

    ctx.finish_node();
}

#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
fn parse_type_list(ctx: &mut Context) {
    ctx.start_node(TYPE_LIST);

    let start_token = require_token!(ctx in node);

    match start_token {
        T!["("] => {
            ctx.eat();
        }
        _ => {
            ctx.eat_error(ParseErrorKind::ExpectedToken(T!["("]));
            ctx.finish_node();
            return;
        }
    }

    loop {
        let token = require_token!(ctx in node);
        if matches!((start_token, token), (T!["("], T![")"])) {
            ctx.eat();
            break;
        }

        parse_type_annotation(ctx, TypePosition::List);

        let end_token = require_token!(ctx in node);

        match (start_token, end_token) {
            (T!["("], T![")"]) => {
                ctx.eat();
                break;
            }
            (_, T![","]) => {
                ctx.eat();
            }
            _ => {
                ctx.add_error(ParseErrorKind::ExpectedToken(T![","]));
            }
        }
    }

    ctx.finish_node();
}

/// The length of the name at the start of the text.
///
/// `$` is used in the names of special functions, e.g. `index$get$` or `anon$1234`.
fn name_len(text: &str) -> usize {
    if text.starts_with(|c: char| c.is_ascii_digit()) {
        return 0;
    }
    text.find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$'))
        .unwrap_or(text.len())
}

/// Parse the name of a definition.
///
/// Hosts are free to register anything, so it might also be a keyword.
fn parse_def_name(ctx: &mut Context) {
    match name_len(ctx.rest()) {
        0 => {
            if ctx.token().is_some() {
                ctx.add_error(ParseErrorKind::ExpectedToken(T!["ident"]));
            } else {
                ctx.add_error(ParseErrorKind::UnexpectedEof);
            }
        }
        len => ctx.eat_raw(T!["ident"], len),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TypePosition {
    /// The type of a named parameter.
    Param,
    /// An item in a list of types.
    List,
    /// The type is at the end of the definition.
    End,
    /// Same as `End`, but the type can be missing.
    Return,
}

/// Parse a type in a definition.
///
/// The definitions that are generated by Rhai contain Rust type names, or whatever is left of them
/// after the text before the last `::` was removed, some examples of what is possible:
///
/// ```text
/// fn foo(a: range=, b: Plain>>, c: Type With Spaces) -> ;
/// fn bar(a: fn(i64) -> bool, b: Plain)>) -> u8; 2];
/// ```
///
/// Everything that is not a type in our syntax becomes a type identifier with the entire text.
fn parse_type_annotation(ctx: &mut Context, position: TypePosition) {
    let rest = ctx.rest();

    if !is_regular_type(rest, position) {
        match raw_type_len(rest, position) {
            Some(0) if position == TypePosition::Return => return,
            Some(0) => {}
            Some(len) if is_mistake(&rest[..len]) => {}
            Some(len) => {
                ctx.start_node(TYPE);
                ctx.start_node(TYPE_IDENT);
                ctx.eat_raw(T!["ident"], len);
                ctx.finish_node();
                ctx.finish_node();
                return;
            }
            None => {}
        }
    }

    super::ty::parse_type(ctx);
}

/// Whether the text starts with a type in our syntax, and it is the entire type.
fn is_regular_type(text: &str, position: TypePosition) -> bool {
    let mut ctx = Context::new(text);
    super::ty::parse_type(&mut ctx);
    let next_token = ctx.token();

    if ctx.has_errors() {
        return false;
    }

    let (before, after) = text.split_at(ctx.offset());

    match (position, next_token) {
        (_, None) | (TypePosition::Param | TypePosition::List, Some(T![","])) => true,
        (TypePosition::Param | TypePosition::List, Some(T![")"])) => is_list_end(&after[1..]),
        // The start of an array type might be missing, e.g. `Plain; 2]`.
        (TypePosition::End | TypePosition::Return, Some(T![";"])) => !after[1..]
            .trim_start()
            .starts_with(|c: char| c.is_ascii_digit()),
        (TypePosition::End | TypePosition::Return, Some(T!["}"] | T!["with"])) => true,
        (TypePosition::End | TypePosition::Return, Some(_)) => {
            before[before.trim_end().len()..].contains('\n') || before.ends_with("*/")
        }
        _ => false,
    }
}

/// Whether the text is most likely a mistake in a handwritten definition,
/// e.g. `int = 5` or `int b`, and not the name of a Rust type.
fn is_mistake(text: &str) -> bool {
    let mut words = text.split_whitespace();

    matches!(
        words.next(),
        Some("int" | "float" | "bool" | "char" | "string" | "String" | "array" | "map" | "blob")
    ) && words.next().is_some()
        || text.contains(" =")
}

/// Whether the text is what can be expected after `)`.
fn is_list_end(text: &str) -> bool {
    let text = text.trim_start_matches([' ', '\t']);
    text.is_empty()
        || ["->", ";", "\n", "\r", "//", "/*", "with"]
            .iter()
            .any(|s| text.starts_with(s))
}

/// Find the end of a type that is not in our syntax.
fn raw_type_len(text: &str, position: TypePosition) -> Option<usize> {
    let line = text.lines().next().unwrap_or_default();

    if matches!(position, TypePosition::End | TypePosition::Return) {
        return Some(
            line.rfind(';')
                .map_or(line, |i| &line[..i])
                .trim_end()
                .len(),
        );
    }

    let find_end = |balanced: bool| {
        let mut depth = 0_usize;
        let mut prev = ' ';

        for (i, c) in line.char_indices() {
            match c {
                '(' | '[' | '{' | '<' if balanced => depth += 1,
                ')' if depth == 0 && is_list_end(&line[i + 1..]) => return Some(i),
                // Some of the opening ones can be missing.
                ')' | ']' | '}' => depth = depth.saturating_sub(1),
                '>' if !matches!(prev, '-' | '=') => depth = depth.saturating_sub(1),
                ',' if depth == 0 => {
                    let next = line[i + 1..].trim_start();
                    let after_name = &next[name_len(next)..];
                    if position == TypePosition::List
                        || (after_name.starts_with(':') && !after_name.starts_with("::"))
                    {
                        return Some(i);
                    }
                }
                // The next parameter, a comma is missing.
                ':' if depth == 0 && prev != ':' && !line[i + 1..].starts_with(':') => return None,
                _ => {}
            }
            prev = c;
        }

        None
    };

    find_end(true)
        .or_else(|| find_end(false))
        .map(|end| line[..end].trim_end().len())
}
