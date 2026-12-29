//! A collection modular parser functions for Rhai.

#![deny(unreachable_patterns)]

use logos::Logos;
use rowan::Checkpoint;

use super::context::Context;
use crate::parser::ParseErrorKind;
use crate::syntax::{SyntaxKind, SyntaxKind::*};
use crate::T;

/// Require a token or else add an unexpected EOF error and return.
///
/// # Usage Example
///
/// ```ignore
/// let token = require_token!(ctx);
///
/// // Or also call [`Context::finish_node`] on error before returning.
/// let token = require_token(ctx in node);
/// ```
macro_rules! require_token {
    ($ctx:ident) => {
        match $ctx.token() {
            Some(t) => t,
            None => return $ctx.eat_error(ParseErrorKind::UnexpectedEof),
        }
    };
    ($ctx:ident in node) => {
        require_token!($ctx in nodes(1))
    };
    ($ctx:ident in nodes($count:literal)) => {
        match $ctx.token() {
            Some(t) => t,
            None => {
                for _ in 0..$count {
                    $ctx.finish_node();
                }
                $ctx.eat_error(ParseErrorKind::UnexpectedEof);
                return;
            }
        }
    };
}

/// Expect a given a token or else add an error describing the expected token and return.
///
/// # Usage Example
///
/// ```ignore
/// expect_token!(ctx, T!["="]);
///
/// // Or also call [`Context::finish_node`] on error before returning.
/// expect_token!(ctx in node, T!["="]);
/// ```
///
/// It will not cause the current token to be eaten on error.
macro_rules! expect_token {
    ($ctx:ident in node, $($token:tt)*) => {
        match $ctx.token() {
            Some($($token)*) => {
                $ctx.eat();
            }
            _ => {
                $ctx.finish_node();
                $ctx.add_error(ParseErrorKind::ExpectedToken($($token)*));
                return;
            }
        }
    };
    ($ctx:ident, $($token:tt)+) => {
        match $ctx.token() {
            Some(t) => match t {
                $($token)* => {
                    $ctx.eat();
                },
                _ => return $ctx.add_error(ParseErrorKind::UnexpectedEof),
            }
            None => return $ctx.add_error(ParseErrorKind::UnexpectedEof),
        }
    };
}

pub mod def;
pub mod ty;

impl<'src> super::Parser<'src> {
    /// Parse Rhai code with [`parse_rhai`], and finish the parser.
    ///
    /// The script is also [validated](`super::validation`).
    pub fn parse_script(mut self) -> super::Parse {
        self.execute(parse_rhai);
        let mut parse = self.finish();
        super::validation::validate(&parse.clone_syntax(), &mut parse.errors);
        parse
    }
}

/// Parse a Rhai file.
#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
pub fn parse_rhai(ctx: &mut Context) {
    ctx.start_node(RHAI);
    if let Some(SHEBANG) = ctx.token() {
        parse_shebang(ctx);
    }

    ctx.set_statement_closed(true);
    while ctx.token().is_some() {
        if !ctx.statement_closed() {
            ctx.add_error(ParseErrorKind::ExpectedToken(T![";"]));
        }

        parse_stmt(ctx);
    }
    ctx.set_statement_closed(true);

    ctx.finish_node();
}

/// Parse a shebang like `#!something`, typically at the start of files.
#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
pub fn parse_shebang(ctx: &mut Context) {
    let token = require_token!(ctx);

    if !matches!(token, SHEBANG) {
        return ctx.eat_error(ParseErrorKind::ExpectedToken(SHEBANG));
    }

    ctx.eat();
}

/// Parse a statement.
#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
pub fn parse_stmt(ctx: &mut Context) {
    ctx.start_node(STMT);
    let token = require_token!(ctx in node);

    if token == T![";"] {
        ctx.finish_node();
        ctx.set_statement_closed(true);
        return ctx.eat();
    }

    let mut closed = parse_item_inner(ctx);

    if let Some(T![";"]) = ctx.token() {
        ctx.eat();
        closed = true;
    }
    ctx.set_statement_closed(closed);

    ctx.finish_node();
}

/// Parse an item.
#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
pub fn parse_item(ctx: &mut Context) {
    parse_item_inner(ctx);
}

/// Parse an item and return whether it needs no closing `;`.
fn parse_item_inner(ctx: &mut Context) -> bool {
    ctx.start_node(ITEM);

    // Parse doc comments if any.
    let mut has_docs = false;
    while let Some(COMMENT_BLOCK_DOC | COMMENT_LINE_DOC) = ctx.token() {
        has_docs = true;
        ctx.start_node(DOC);
        ctx.eat();
        ctx.finish_node();
    }

    // Dangling doc comments are harmless.
    let closed = match ctx.token() {
        None | Some(T!["}"] | T![";"]) if has_docs => true,
        _ => parse_stmt_expr(ctx),
    };

    ctx.finish_node();

    closed
}

/// Parse an expression that is in the position of a statement.
///
/// Everything is an expression in the syntax tree, but some of them
/// (e.g. `let` or assignments) are only allowed as statements. Others that end with a block
/// cannot be part of a larger expression in this position, e.g.
/// `if a { } -1` consists of two statements.
///
/// Returns whether the statement is self-terminated, so that it needs no closing `;`.
#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
pub fn parse_stmt_expr(ctx: &mut Context) -> bool {
    let token = ctx.peek();
    let (parser, closed): (fn(&mut Context), bool) = match token {
        Some(T!["let"]) => (parse_expr_let, false),
        Some(T!["const"]) => (parse_expr_const, false),
        Some(T!["import"]) => (parse_expr_import, false),
        Some(T!["export"]) => (parse_expr_export, false),
        Some(T!["throw"]) => (parse_expr_throw, false),
        Some(T!["return"]) => (parse_expr_return, false),
        Some(T!["break"]) => (parse_expr_break, false),
        Some(T!["continue"]) => (parse_expr_continue, false),
        Some(T!["do"]) => (parse_expr_do, false),
        Some(T!["fn"] | T!["private"]) => (parse_expr_fn, true),
        Some(T!["if"]) => (parse_expr_if, true),
        Some(T!["switch"]) => (parse_expr_switch, true),
        Some(T!["loop"]) => (parse_expr_loop, true),
        Some(T!["for"]) => (parse_expr_for, true),
        Some(T!["while"]) => (parse_expr_while, true),
        Some(T!["try"]) => (parse_expr_try, true),
        Some(T!["{"]) => (parse_expr_block, true),
        Some(token) => {
            if can_start_expr(token) || token.is_reserved_keyword() {
                parse_expr_bp(ctx, 0, ExprPosition::Statement);
            } else {
                // Always make progress, regardless of what the token is.
                ctx.start_node(EXPR);
                ctx.token();
                ctx.eat_error(ParseErrorKind::UnexpectedToken);
                ctx.finish_node();
            }
            return false;
        }
        None => {
            ctx.add_error(ParseErrorKind::UnexpectedEof);
            return false;
        }
    };

    ctx.start_node(EXPR);
    ctx.token_after_docs(|_| true);
    parser(ctx);
    if matches!(token, Some(T!["if"] | T!["loop"] | T!["switch"] | T!["{"])) {
        // These can also be operands elsewhere, trailing comments belong
        // to the expression in both cases.
        ctx.token();
    }
    ctx.finish_node();

    closed
}

/// Whether the token can be the beginning of an expression (that is not a statement).
fn can_start_expr(token: SyntaxKind) -> bool {
    matches!(
        token,
        T!["#{"]
            | T!["|"]
            | T!["||"]
            | T!["if"]
            | T!["loop"]
            | T!["do"]
            | T!["for"]
            | T!["while"]
            | T!["switch"]
            | T!["{"]
            | T!["("]
            | T!["["]
            | T![".."]
            | T!["..="]
            | LIT_INT
            | LIT_FLOAT
            | LIT_BOOL
            | LIT_STR
            | LIT_CHAR
            | IDENT
            | __TEMP_STR_TEMPLATE_START
            | __AMBIGUOUS_INTEGER_AND_RANGE
            | __AMBIGUOUS_INTEGER_AND_IDENT
            | __AMBIGUOUS_NOT_AND_IDENT
    ) || token.prefix_binding_power().is_some()
}

/// Parse an expression.
///
/// This does not include assignments, they are only allowed
/// in [statements](`parse_stmt_expr`).
#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
pub fn parse_expr(ctx: &mut Context) {
    parse_expr_bp(ctx, 0, ExprPosition::Other);
}

/// Parse a condition or iterable, these cannot start with a block.
fn parse_expr_no_block(ctx: &mut Context) {
    if ctx.peek() == Some(T!["{"]) {
        ctx.add_error(ParseErrorKind::ExpectedExpression);
    } else {
        parse_expr(ctx);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExprPosition {
    /// The expression is a statement on its own, only these can be assignments.
    Statement,
    /// After a `.` or `?.`.
    Property,
    Other,
}

/// Pratt-based expression parsing.
///
/// `min_bp` is the current minimum binding power
/// in the expression.
#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
fn parse_expr_bp(ctx: &mut Context, min_bp: u8, position: ExprPosition) {
    let after_dot = position == ExprPosition::Property;

    // This is only about the end of an expression.
    ctx.reset_after_semicolon();

    ctx.start_node(EXPR);

    let expr_start = ctx.checkpoint();

    let token = match ctx.token_after_docs(|_| true) {
        Some(t) => t,
        None => {
            ctx.finish_node();
            ctx.eat_error(ParseErrorKind::UnexpectedEof);
            return;
        }
    };

    // The start of ranges can be omitted.
    let mut has_lhs = !matches!(token, T![".."] | T!["..="]);

    // Whether the expression can be called at this point.
    let mut callable = false;
    let mut is_access = false;

    if after_dot && token != IDENT {
        if token.is_reserved_keyword() {
            ctx.start_node(EXPR_IDENT);
            ctx.eat_error_as(
                IDENT,
                ParseErrorKind::Invalid(format!("`{}` is a reserved keyword", ctx.slice())),
            );
            ctx.finish_node();
            ctx.finish_node();
            return;
        }

        ctx.add_error(ParseErrorKind::ExpectedToken(IDENT));

        // The rest is likely unrelated, for example if a property is being typed.
        if !matches!(token, T!["("] | LIT_STR | LIT_INT) {
            ctx.finish_node();
            return;
        }
    }

    // Handle "standalone" expressions, and
    // unary operators.
    match token {
        T!["#{"] => parse_expr_object(ctx),
        // boolean "or" is a special case that has to be handled here.
        T!["|"] | T!["||"] => parse_expr_closure(ctx),
        T!["if"] => parse_expr_if(ctx),
        T!["loop"] => parse_expr_loop(ctx),
        T!["for"] => parse_expr_for(ctx),
        T!["while"] => parse_expr_while(ctx),
        T!["do"] => parse_expr_do(ctx),
        T!["switch"] => parse_expr_switch(ctx),
        T!["{"] => parse_expr_block(ctx),
        T!["("] => {
            parse_expr_paren(ctx);
            callable = ctx.callable_expr();
            // The first part of a path can be in parentheses, e.g. `(a)::b`.
            if callable && ctx.token() == Some(T!["::"]) {
                parse_path_segments(ctx, expr_start);
                ctx.start_node_at(expr_start, EXPR_PATH);
                ctx.finish_node();
            }
        }
        T!["["] => parse_expr_array(ctx),
        LIT_INT | LIT_FLOAT | LIT_BOOL | LIT_STR | LIT_CHAR | __TEMP_STR_TEMPLATE_START => {
            parse_expr_lit(ctx);
        }
        IDENT => {
            callable = ctx.slice() != "this";
            if after_dot {
                // Properties cannot be paths.
                let start = ctx.checkpoint();
                ctx.eat();
                ctx.token();
                ctx.start_node_at(start, EXPR_IDENT);
                ctx.finish_node();
            } else {
                parse_expr_path_or_ident(ctx);
            }
        }
        // The operator is handled below.
        T![".."] | T!["..="] => {}
        op => {
            if let Some(r_bp) = op.prefix_binding_power() {
                ctx.start_node_at(expr_start, EXPR_UNARY);
                ctx.eat();
                parse_expr_bp(ctx, r_bp, ExprPosition::Other);
                ctx.finish_node(); // EXPR_UNARY
            } else if op.is_reserved_keyword() {
                ctx.start_node(EXPR_IDENT);
                ctx.eat_error_as(
                    IDENT,
                    ParseErrorKind::Invalid(format!("`{}` is a reserved keyword", ctx.slice())),
                );
                ctx.finish_node();
            } else {
                // The token likely belongs to something else,
                // such as the next statement.
                ctx.add_error(ParseErrorKind::ExpectedExpression);
                ctx.set_callable_expr(false);
                ctx.finish_node();
                return;
            }
        }
    }

    loop {
        // We treat everything as expressions, statements are simply expressions
        // delimited by `;`.
        //
        // Here we list all the cases when expressions have to end no matter what.
        let op_token = match ctx.token_after_docs(|t| {
            t.infix_binding_power().is_some() || t.postfix_binding_power().is_some()
        }) {
            Some(
                T![";"] | T![","] | T!["{"] | T!["}"] | T![")"] | T!["]"] | T!["=>"] | T!["as"],
            )
            | None => break,
            Some(T!["if"]) if ctx.switch_pat_expr() => break,
            // After a closure with an empty body, e.g. `|x|; + 1`.
            Some(T!["+"] | T!["-"]) if ctx.after_semicolon() => break,
            Some(t) => t,
        };

        if op_token == T!["!"] && callable && !after_dot {
            // A function that is called in the scope of the caller, e.g. `foo!()`.
            // Paths and methods are not supported by Rhai, but it is reported later.
            // Wrap the existing EXPR_SOMETHING into an EXPR for consistency.
            ctx.start_node_at(expr_start, EXPR);
            ctx.finish_node();

            ctx.start_node_at(expr_start, EXPR_CALL);
            ctx.eat();
            if let Some(T!["("]) = ctx.token() {
                parse_arg_list(ctx);
            } else {
                ctx.add_error(ParseErrorKind::ExpectedToken(T!["("]));
            }
            ctx.finish_node();
            callable = false;
            continue;
        }

        if let Some(l_bp) = op_token.postfix_binding_power() {
            if l_bp < min_bp {
                break;
            }

            if op_token == T!["("] && !callable {
                break;
            }

            // Wrap the existing EXPR_SOMETHING into an EXPR for consistency.
            ctx.start_node_at(expr_start, EXPR);
            ctx.finish_node();

            match op_token {
                T!["["] | T!["?["] => {
                    ctx.start_node_at(expr_start, EXPR_INDEX);
                    ctx.eat();
                    ctx.with_nested(true, |ctx| {
                        parse_expr(ctx);
                        match ctx.token() {
                            Some(T!("]")) => ctx.eat(),
                            Some(_) => ctx.add_error(ParseErrorKind::ExpectedToken(T!["]"])),
                            None => ctx.add_error(ParseErrorKind::UnexpectedEof),
                        }
                    });

                    ctx.finish_node();
                }
                T!["("] => {
                    ctx.start_node_at(expr_start, EXPR_CALL);
                    parse_arg_list(ctx);
                    ctx.finish_node();
                }
                _ => unreachable!(),
            }

            callable = false;

            continue;
        }

        let (l_bp, r_bp) = match ctx.infix_binding_power() {
            Some(bp) => bp,
            None => {
                // An unknown custom operator, or a missing `;`.
                if op_token == T!["ident"] || op_token.is_reserved_keyword() {
                    ctx.add_error(ParseErrorKind::UnexpectedToken);

                    ctx.start_node_at(expr_start, EXPR);
                    ctx.finish_node();

                    ctx.start_node_at(expr_start, EXPR_BINARY);
                    ctx.eat();
                    ctx.finish_node();
                }
                break;
            }
        };
        if l_bp < min_bp {
            break;
        }
        // Assignments are not expressions.
        if op_token.is_assignment_op() && position != ExprPosition::Statement {
            break;
        }

        // Wrap the existing EXPR_SOMETHING into an EXPR for consistency.
        if has_lhs {
            ctx.start_node_at(expr_start, EXPR);
            ctx.finish_node();
        }
        has_lhs = true;

        if ctx.token().map_or(false, |t| t.is_reserved_keyword()) {
            ctx.eat_as(T!["ident"]);
        } else {
            ctx.eat();
        }

        ctx.start_node_at(expr_start, EXPR_BINARY);

        match (op_token, ctx.peek()) {
            // The end of the range can be omitted.
            (
                T![".."] | T!["..="],
                Some(T!["]"] | T![")"] | T!["}"] | T![","] | T![";"] | T!["=>"]),
            ) => {}
            // These statements are allowed here as an exception.
            (T!["??"], Some(T!["break"] | T!["continue"] | T!["return"] | T!["throw"])) => {
                parse_stmt_expr(ctx);
            }
            (T!["."] | T!["?."], _) => parse_expr_bp(ctx, r_bp, ExprPosition::Property),
            _ => parse_expr_bp(ctx, r_bp, ExprPosition::Other),
        }

        // Only properties can be called, e.g. `a.b()`.
        is_access = matches!(op_token, T!["."] | T!["?."]);
        callable = is_access && ctx.callable_expr();

        ctx.finish_node();
    }

    // `(foo)()` is allowed, but `(foo.bar)()` isn't.
    ctx.set_callable_expr(callable && !is_access);
    ctx.finish_node();
}

#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
pub fn parse_expr_throw(ctx: &mut Context) {
    ctx.start_node(EXPR_THROW);

    expect_token!(ctx in node, T!["throw"]);
    parse_optional_expr(ctx);

    ctx.finish_node();
}

/// Parse the value of e.g. a `return`, if there is any.
fn parse_optional_expr(ctx: &mut Context) {
    let is_expr = |t: SyntaxKind| can_start_expr(t) || t.is_reserved_keyword();

    if ctx.peek().map_or(false, is_expr) {
        parse_expr(ctx);
    }
}

/// Parse a path such as `a::b` or an identifier.
#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
pub fn parse_expr_path_or_ident(ctx: &mut Context) {
    let start = ctx.checkpoint();

    expect_token!(ctx in node, T!["ident"]);

    let expr_kind = match ctx.token() {
        Some(T!["::"]) => {
            parse_path_segments(ctx, start);
            EXPR_PATH
        }
        Some(_) | None => EXPR_IDENT,
    };

    ctx.start_node_at(start, expr_kind);
    ctx.finish_node();
}

/// Parse the rest of a path, starting with the first `::`.
fn parse_path_segments(ctx: &mut Context, start: Checkpoint) {
    ctx.start_node_at(start, PATH);
    ctx.eat();
    loop {
        expect_token!(ctx in node, T!["ident"]);
        if let Some(T!["::"]) = ctx.token() {
            ctx.eat();
        } else {
            ctx.finish_node();
            break;
        }
    }
}

/// Parse an ident expression ([`ExprIdent`](`crate::ast::generated::ExprIdent`)).
#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
pub fn parse_expr_ident(ctx: &mut Context) {
    ctx.start_node(EXPR_IDENT);
    expect_token!(ctx in node, T!["ident"]);
    ctx.finish_node();
}

/// Parse a literal expression.
#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
pub fn parse_expr_lit(ctx: &mut Context) {
    ctx.start_node(EXPR_LIT);
    parse_lit(ctx);
    ctx.finish_node();
}

/// Parse a `let` expression.
#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
pub fn parse_expr_let(ctx: &mut Context) {
    ctx.start_node(EXPR_LET);

    expect_token!(ctx in node, T!["let"]);
    expect_token!(ctx in node, T!["ident"]);

    if !matches!(ctx.token(), Some(T!["="])) {
        ctx.finish_node();
        return;
    }

    expect_token!(ctx in node, T!["="]);

    parse_expr(ctx);

    ctx.finish_node();
}

/// Parse a `const` expression.
#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
pub fn parse_expr_const(ctx: &mut Context) {
    ctx.start_node(EXPR_CONST);

    expect_token!(ctx in node, T!["const"]);
    expect_token!(ctx in node, T!["ident"]);

    if !matches!(ctx.token(), Some(T!["="])) {
        ctx.finish_node();
        return;
    }

    expect_token!(ctx in node, T!["="]);

    parse_expr(ctx);

    ctx.finish_node();
}

/// Parse a block expression.
#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
pub fn parse_expr_block(ctx: &mut Context) {
    ctx.with_nested(false, parse_expr_block_inner);
}

fn parse_expr_block_inner(ctx: &mut Context) {
    ctx.start_node(EXPR_BLOCK);

    expect_token!(ctx in node, T!["{"]);

    ctx.set_statement_closed(true);
    loop {
        let token = require_token!(ctx in node);

        if token == T!["}"] {
            break;
        }

        if !ctx.statement_closed() {
            ctx.add_error(ParseErrorKind::ExpectedToken(T![";"]));
        }

        parse_stmt(ctx);
    }

    expect_token!(ctx in node, T!["}"]);

    // Blocks also don't require ";" when used as statements.
    ctx.set_statement_closed(true);

    ctx.finish_node();
}

/// Parse a `fn` expression.
#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
pub fn parse_expr_fn(ctx: &mut Context) {
    ctx.start_node(EXPR_FN);

    if let Some(T!["private"]) = ctx.token() {
        ctx.eat();
    }

    expect_token!(ctx in node, T!["fn"]);
    parse_expr_fn_ty(ctx);
    expect_token!(ctx in node, T!["ident"]);

    parse_param_list(ctx);
    parse_expr_block(ctx);

    ctx.finish_node();
}

/// Parse the optional type of `this` in a function, e.g. `int.` in `fn int.foo()`.
#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
fn parse_expr_fn_ty(ctx: &mut Context) {
    let start = ctx.checkpoint();

    match ctx.token() {
        // The name of the function must remain outside the node if there is no type.
        Some(T!["ident"]) if ctx.next_significant_token() != Some(T!["."]) => return,
        Some(T!["ident"] | T!["lit_str"]) => ctx.eat(),
        Some(__TEMP_STR_TEMPLATE_START) => eat_plain_template(ctx),
        _ => return,
    }

    ctx.start_node_at(start, EXPR_FN_TY);
    expect_token!(ctx in node, T!["."]);
    ctx.finish_node();
}

/// Eat a string in backticks as a regular string literal,
/// interpolation is not allowed.
fn eat_plain_template(ctx: &mut Context) {
    let mut len = 0;
    let mut closed = false;

    let mut chars = ctx.remainder().chars().peekable();
    while let Some(c) = chars.next() {
        match (c, chars.peek()) {
            ('`', Some('`')) => {
                chars.next();
                len += 2;
                continue;
            }
            ('`', _) => {
                len += 1;
                closed = true;
                break;
            }
            ('$', Some('{')) => break,
            _ => len += c.len_utf8(),
        }
    }

    ctx.bump(len);

    if closed {
        ctx.eat_as(LIT_STR);
    } else {
        ctx.eat_error_as(LIT_STR, ParseErrorKind::InvalidOrUnclosedString);
    }
}

/// Parse a parenthesized expression.
#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
pub fn parse_expr_paren(ctx: &mut Context) {
    ctx.with_nested(true, parse_expr_paren_inner);
}

fn parse_expr_paren_inner(ctx: &mut Context) {
    ctx.start_node(EXPR_PAREN);
    expect_token!(ctx in node, T!["("]);

    let token = require_token!(ctx in node);

    if matches!(token, T![")"]) {
        ctx.eat();
        ctx.set_callable_expr(false);
        ctx.finish_node();
        return;
    }

    parse_expr(ctx);

    expect_token!(ctx in node, T![")"]);

    ctx.finish_node();
}

/// Parse an array expression.
#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
pub fn parse_expr_array(ctx: &mut Context) {
    ctx.with_nested(true, parse_expr_array_inner);
}

fn parse_expr_array_inner(ctx: &mut Context) {
    ctx.start_node(EXPR_ARRAY);

    expect_token!(ctx in node, T!["["]);

    loop {
        let token = require_token!(ctx in node);
        if matches!(token, T!["]"]) {
            ctx.eat();
            break;
        }

        parse_expr(ctx);

        let end_token = require_token!(ctx in node);

        match end_token {
            T!["]"] => {
                ctx.eat();
                break;
            }
            T![","] => {
                ctx.eat();
            }
            _ => {
                ctx.eat_error(ParseErrorKind::ExpectedToken(T![","]));
                break;
            }
        }
    }

    ctx.finish_node();
}

/// Parse a closure expression.
#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
pub fn parse_expr_closure(ctx: &mut Context) {
    ctx.start_node(EXPR_CLOSURE);

    let token = require_token!(ctx in node);

    if !matches!(token, T!["|"] | T!["||"]) {
        ctx.eat_error(ParseErrorKind::ExpectedToken(T!["|"]));
        ctx.finish_node();
        return;
    }

    parse_param_list(ctx);
    // The body is a statement, so that e.g. `|x| x += 1` is allowed,
    // it can also be an empty statement.
    match ctx.peek() {
        None => {}
        Some(T![";"]) => {
            ctx.token_after_docs(|_| true);
            ctx.eat();
        }
        Some(_) => {
            parse_stmt_expr(ctx);
        }
    }

    ctx.finish_node();
}

/// Parse an "if" expression.
#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
pub fn parse_expr_if(ctx: &mut Context) {
    ctx.start_node(EXPR_IF);

    expect_token!(ctx in node, T!["if"]);

    parse_expr_no_block(ctx);
    parse_expr_block(ctx);

    if let Some(T!["else"]) = ctx.token_after_docs(|t| t == T!["else"]) {
        ctx.eat();

        let token = require_token!(ctx in node);

        match token {
            T!["if"] => parse_expr_if(ctx),
            T!["{"] => parse_expr_block(ctx),
            _ => ctx.eat_error(ParseErrorKind::ExpectedOneOfTokens(vec![T!["if"], T!["{"]])),
        }
    }

    ctx.finish_node();
}

/// Parse a "loop" expression.
#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
pub fn parse_expr_loop(ctx: &mut Context) {
    ctx.start_node(EXPR_LOOP);

    expect_token!(ctx in node, T!["loop"]);
    parse_expr_block(ctx);

    ctx.finish_node();
}

#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
pub fn parse_expr_for(ctx: &mut Context) {
    ctx.start_node(EXPR_FOR);

    expect_token!(ctx in node, T!["for"]);
    parse_pat(ctx);
    expect_token!(ctx in node, T!["in"]);
    parse_expr_no_block(ctx);
    parse_expr_block(ctx);

    ctx.finish_node();
}

/// Parse a "while" expression.
#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
pub fn parse_expr_while(ctx: &mut Context) {
    ctx.start_node(EXPR_WHILE);

    expect_token!(ctx in node, T!["while"]);
    parse_expr_no_block(ctx);
    parse_expr_block(ctx);

    ctx.finish_node();
}

/// Parse a "do .. while" or a "do .. until" expression.
#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
pub fn parse_expr_do(ctx: &mut Context) {
    ctx.start_node(EXPR_DO);

    expect_token!(ctx in node, T!["do"]);
    parse_expr_block(ctx);

    match ctx.token_after_docs(|t| matches!(t, T!["while"] | T!["until"])) {
        Some(T!["while"] | T!["until"]) => {
            ctx.eat();
            parse_expr_no_block(ctx);
        }
        _ => ctx.add_error(ParseErrorKind::ExpectedOneOfTokens(vec![
            T!["while"],
            T!["until"],
        ])),
    }

    ctx.finish_node();
}

/// Parse a "break" expression.
#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
pub fn parse_expr_break(ctx: &mut Context) {
    ctx.start_node(EXPR_BREAK);

    expect_token!(ctx in node, T!["break"]);
    ctx.token();
    parse_optional_expr(ctx);

    ctx.finish_node();
}

/// Parse a "continue" expression.
#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
pub fn parse_expr_continue(ctx: &mut Context) {
    ctx.start_node(EXPR_CONTINUE);
    expect_token!(ctx in node, T!["continue"]);
    ctx.finish_node();
}

/// Parse a "return" expression.
#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
pub fn parse_expr_return(ctx: &mut Context) {
    ctx.start_node(EXPR_RETURN);

    expect_token!(ctx in node, T!["return"]);
    ctx.token();
    parse_optional_expr(ctx);

    ctx.finish_node();
}

/// Parse a "switch" expression.
#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
pub fn parse_expr_switch(ctx: &mut Context) {
    ctx.start_node(EXPR_SWITCH);

    expect_token!(ctx in node, T!["switch"]);
    parse_expr(ctx);
    parse_switch_arm_list(ctx);

    ctx.finish_node();
}

/// Parse an "import" expression.
#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
pub fn parse_expr_import(ctx: &mut Context) {
    ctx.start_node(EXPR_IMPORT);

    expect_token!(ctx in node, T!["import"]);
    parse_expr(ctx);

    if matches!(ctx.token(), Some(T!["as"])) {
        ctx.eat();
        expect_token!(ctx in node, T!["ident"]);
    }

    ctx.finish_node();
}

/// Parse an object literal expression.
#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
pub fn parse_expr_object(ctx: &mut Context) {
    ctx.with_nested(true, parse_expr_object_inner);
}

fn parse_expr_object_inner(ctx: &mut Context) {
    ctx.start_node(EXPR_OBJECT);

    expect_token!(ctx in node, T!["#{"]);

    loop {
        let token = require_token!(ctx in node);
        if matches!(token, T!["}"]) {
            ctx.eat();
            break;
        }

        parse_object_field(ctx);

        let end_token = require_token!(ctx in node);

        match end_token {
            T!["}"] => {
                ctx.eat();
                break;
            }
            T![","] => {
                ctx.eat();
            }
            _ => {
                ctx.eat_error(ParseErrorKind::ExpectedToken(T![","]));
                break;
            }
        }
    }

    ctx.finish_node();
}

/// Parse an "export" expression.
#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
pub fn parse_expr_export(ctx: &mut Context) {
    ctx.start_node(EXPR_EXPORT);

    expect_token!(ctx in node, T!["export"]);
    parse_export_target(ctx);

    ctx.finish_node();
}

/// Parse a "try" expression.
#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
pub fn parse_expr_try(ctx: &mut Context) {
    ctx.start_node(EXPR_TRY);

    expect_token!(ctx in node, T!["try"]);
    parse_expr_block(ctx);
    ctx.token_after_docs(|t| t == T!["catch"]);
    expect_token!(ctx in node, T!["catch"]);
    let token = require_token!(ctx in node);

    if token == T!["("] {
        parse_param_list(ctx);
    }

    parse_expr_block(ctx);

    ctx.finish_node();
}

#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
fn parse_export_target(ctx: &mut Context) {
    ctx.start_node(EXPORT_TARGET);

    let token = require_token!(ctx in node);

    match token {
        T!["let"] => parse_expr_let(ctx),
        T!["const"] => parse_expr_const(ctx),
        T!["ident"] => parse_export_ident(ctx),
        _ => ctx.add_error(ParseErrorKind::UnexpectedToken),
    }

    ctx.finish_node();
}

#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
fn parse_export_ident(ctx: &mut Context) {
    ctx.start_node(EXPORT_IDENT);

    expect_token!(ctx in node, T!["ident"]);

    if matches!(ctx.token(), Some(T!["as"])) {
        ctx.eat();
        expect_token!(ctx in node, T!["ident"]);
    }

    ctx.finish_node();
}

/// Parse a pattern.
#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
pub fn parse_pat(ctx: &mut Context) {
    ctx.start_node(PAT);

    let token = require_token!(ctx in node);

    match token {
        T!["ident"] => parse_pat_ident(ctx),
        T!["("] => parse_pat_tuple(ctx),
        _ => {
            ctx.eat_error(ParseErrorKind::UnexpectedToken);
        }
    }

    ctx.finish_node();
}

#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
fn parse_pat_ident(ctx: &mut Context) {
    ctx.start_node(PAT_IDENT);

    expect_token!(ctx in node, T!["ident"]);

    ctx.finish_node();
}

#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
fn parse_pat_tuple(ctx: &mut Context) {
    ctx.with_nested(true, parse_pat_tuple_inner);
}

fn parse_pat_tuple_inner(ctx: &mut Context) {
    ctx.start_node(PAT_TUPLE);

    let start_token = require_token!(ctx in node);

    match start_token {
        T!["("] => {
            ctx.eat();
        }
        _ => {
            ctx.eat_error(ParseErrorKind::ExpectedOneOfTokens(vec![T!["("], T!["|"]]));
            return;
        }
    }

    loop {
        let token = require_token!(ctx in node);
        if matches!(token, T![")"]) {
            ctx.eat();
            break;
        }

        parse_param(ctx);

        let end_token = require_token!(ctx in node);

        match end_token {
            T![")"] => {
                ctx.eat();
                break;
            }
            T![","] => {
                ctx.eat();
            }
            _ => {
                ctx.eat_error(ParseErrorKind::ExpectedToken(T![","]));
                break;
            }
        }
    }

    ctx.finish_node();
}

#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
fn parse_object_field(ctx: &mut Context) {
    ctx.start_node(OBJECT_FIELD);

    match require_token!(ctx in node) {
        T!["ident"] | T!["lit_str"] => ctx.eat(),
        __TEMP_STR_TEMPLATE_START => eat_plain_template(ctx),
        _ => {
            ctx.eat_error(ParseErrorKind::ExpectedOneOfTokens(vec![
                T!["ident"],
                T!["lit_str"],
            ]));
            ctx.finish_node();
            return;
        }
    }

    expect_token!(ctx in node, T![":"]);

    parse_expr(ctx);

    ctx.finish_node();
}

#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
fn parse_switch_arm_list(ctx: &mut Context) {
    ctx.with_nested(true, parse_switch_arm_list_inner);
}

fn parse_switch_arm_list_inner(ctx: &mut Context) {
    ctx.start_node(SWITCH_ARM_LIST);

    expect_token!(ctx in node, T!["{"]);

    loop {
        let token = require_token!(ctx in node);
        if matches!(token, T!["}"]) {
            ctx.eat();
            break;
        }

        let closed = parse_switch_arm(ctx);

        let end_token = require_token!(ctx in node);

        match end_token {
            T!["}"] => {
                ctx.eat();
                break;
            }
            T![","] => {
                ctx.eat();
            }
            // Same rules as with `;` and statements.
            _ if closed => {}
            _ => {
                ctx.eat_error(ParseErrorKind::ExpectedToken(T![","]));
                break;
            }
        }
    }

    ctx.finish_node();
}

#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
fn parse_switch_arm(ctx: &mut Context) -> bool {
    ctx.start_node(SWITCH_ARM);

    if let Some(T!["_"]) = ctx.token() {
        ctx.eat();
    } else {
        ctx.set_switch_pat_expr(true);
        parse_expr(ctx);
        ctx.set_switch_pat_expr(false);
    }

    if let Some(T!["if"]) = ctx.token() {
        parse_switch_arm_condition(ctx);
    }

    if let Some(T!["=>"]) = ctx.token() {
        ctx.eat();
    } else {
        ctx.add_error(ParseErrorKind::ExpectedToken(T!["=>"]));
        ctx.finish_node();
        return false;
    }

    // Values are statements, but functions are not self-terminated here.
    let is_fn = matches!(ctx.peek(), Some(T!["fn"] | T!["private"]));
    let closed = match ctx.peek() {
        Some(T![","] | T!["}"]) => {
            ctx.add_error(ParseErrorKind::ExpectedExpression);
            false
        }
        _ => parse_stmt_expr(ctx) && !is_fn,
    };

    ctx.finish_node();

    closed
}

#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
fn parse_switch_arm_condition(ctx: &mut Context) {
    ctx.start_node(SWITCH_ARM_CONDITION);

    expect_token!(ctx in node, T!["if"]);
    parse_expr_no_block(ctx);

    ctx.finish_node();
}

#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
fn parse_param_list(ctx: &mut Context) {
    ctx.with_nested(true, parse_param_list_inner);
}

fn parse_param_list_inner(ctx: &mut Context) {
    ctx.start_node(PARAM_LIST);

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

        parse_param(ctx);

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
fn parse_param(ctx: &mut Context) {
    ctx.start_node(PARAM);

    expect_token!(ctx in node, T!["ident"]);

    ctx.finish_node();
}

#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
fn parse_arg_list(ctx: &mut Context) {
    ctx.with_nested(true, parse_arg_list_inner);
}

fn parse_arg_list_inner(ctx: &mut Context) {
    ctx.start_node(ARG_LIST);

    expect_token!(ctx in node, T!["("]);

    loop {
        let token = require_token!(ctx in node);
        if matches!(token, T![")"]) {
            ctx.eat();
            break;
        }

        parse_expr(ctx);

        let end_token = require_token!(ctx in node);

        match end_token {
            T![")"] => {
                ctx.eat();
                break;
            }
            T![","] => {
                ctx.eat();
            }
            _ => {
                ctx.eat_error(ParseErrorKind::ExpectedToken(T![","]));
                break;
            }
        }
    }

    ctx.finish_node();
}

#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
fn parse_lit(ctx: &mut Context) {
    ctx.start_node(LIT);
    let token = require_token!(ctx in node);

    match token {
        LIT_INT | LIT_FLOAT | LIT_BOOL | LIT_STR | LIT_CHAR => {
            ctx.eat();
        }
        __TEMP_STR_TEMPLATE_START => parse_lit_str_template(ctx),
        _ => {
            ctx.eat_error(ParseErrorKind::ExpectedOneOfTokens(vec![
                LIT_INT, LIT_FLOAT, LIT_BOOL, LIT_STR, LIT_CHAR,
            ]));
        }
    }

    ctx.finish_node();
}

#[tracing::instrument(level = tracing::Level::TRACE, skip(ctx))]
fn parse_lit_str_template(ctx: &mut Context) {
    #[derive(Debug, Clone, Copy, Eq, PartialEq, Logos)]
    #[allow(non_camel_case_types, clippy::upper_case_acronyms)]
    pub enum LitStrTemplateToken {
        #[token("${")]
        INTERPOLATION_START,

        #[token(r#"``"#)]
        ESCAPED_BACKTICK,

        #[token(r#"\${"#)]
        ESCAPED_INTERPOLATION_START,

        #[token("`")]
        END_BACKTICK,

        #[error]
        OTHER,
    }
    use LitStrTemplateToken::*;

    ctx.start_node(LIT_STR_TEMPLATE);

    let token = require_token!(ctx in node);

    if token != __TEMP_STR_TEMPLATE_START {
        ctx.add_error(ParseErrorKind::UnexpectedToken);
        ctx.finish_node();
        return;
    }

    let mut str_lex = LitStrTemplateToken::lexer(ctx.remainder());
    let mut len = 0;
    let mut had_interpolated = false;

    while let Some(token) = str_lex.next() {
        match token {
            INTERPOLATION_START => {
                if len > 0 {
                    if had_interpolated {
                        ctx.token_raw().unwrap();
                        ctx.bump(len - ctx.slice().len());
                    } else {
                        ctx.bump(len);
                    }
                }

                ctx.eat_as(LIT_STR);
                expect_token!(ctx in node, T!["${"]);
                ctx.with_nested(false, parse_lit_str_template_interpolation);
                expect_token!(ctx in node, T!["}"]);
                str_lex = LitStrTemplateToken::lexer(ctx.remainder());
                len = 0;
                had_interpolated = true;
            }
            END_BACKTICK => {
                len += str_lex.slice().len();
                // If there was an interpolated part
                // the current context might not yet
                // have a token to bump.
                if had_interpolated {
                    ctx.token_raw().unwrap();
                    ctx.bump(len - ctx.slice().len());
                } else {
                    ctx.bump(len);
                }

                ctx.eat_as(LIT_STR);
                ctx.finish_node();
                return;
            }
            OTHER | ESCAPED_BACKTICK | ESCAPED_INTERPOLATION_START => {
                len += str_lex.slice().len();
            }
        }
    }
    ctx.add_error(ParseErrorKind::InvalidOrUnclosedString);

    ctx.finish_node();
}

fn parse_lit_str_template_interpolation(ctx: &mut Context) {
    ctx.start_node(LIT_STR_TEMPLATE_INTERPOLATION);
    ctx.set_statement_closed(true);

    while !matches!(ctx.token(), None | Some(T!["}"])) {
        if !ctx.statement_closed() {
            ctx.add_error(ParseErrorKind::ExpectedToken(T![";"]));
        }

        parse_stmt(ctx);
    }

    ctx.finish_node();
}

impl SyntaxKind {
    #[must_use]
    pub fn infix_binding_power(self) -> Option<(u8, u8)> {
        let bp = match self {
            T!["+="]
            | T!["="]
            | T!["&="]
            | T!["/="]
            | T!["%="]
            | T!["*="]
            | T!["|="]
            | T!["**="]
            | T!["<<="]
            | T![">>="]
            | T!["-="]
            | T!["^="] => (1, 2),
            T!["||"] | T!["|"] | T!["^"] => (30, 31),
            T!["&&"] | T!["&"] => (60, 61),
            T!["=="] | T!["!="] => (90, 91),
            T!["in"] | T!["!in"] => (110, 111),
            T!["<"] | T!["<="] | T![">"] | T![">="] => (130, 131),
            T!["??"] => (135, 136),
            T![".."] | T!["..="] => (140, 141),
            T!["+"] | T!["-"] => (150, 151),
            T!["*"] | T!["/"] | T!["%"] => (180, 181),
            T!["**"] => (191, 190),
            T!["<<"] | T![">>"] => (210, 211),
            T!["."] | T!["?."] => (254, 255),
            _ => return None,
        };

        Some(bp)
    }

    #[must_use]
    pub fn prefix_binding_power(self) -> Option<u8> {
        let bp = match self {
            T!["+"] | T!["-"] | T!["!"] => 252,
            _ => return None,
        };

        Some(bp)
    }

    #[must_use]
    pub fn postfix_binding_power(self) -> Option<u8> {
        let bp = match self {
            T!["?["] | T!["["] | T!["("] => 253,
            _ => return None,
        };

        Some(bp)
    }
}
