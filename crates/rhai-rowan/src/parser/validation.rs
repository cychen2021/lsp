//! Checks for scripts that are well-formed, but are rejected by Rhai regardless.
//!
//! Everything here is something that `Engine::compile` also reports,
//! no types are checked except for literals.

use std::collections::HashSet;

use logos::Logos;
use rowan::{NodeOrToken, TextRange, TextSize};

use super::{ParseError, ParseErrorKind};
use crate::{
    ast::{AstNode, ExprFn, Param},
    syntax::{
        SyntaxKind::{self, *},
        SyntaxNode, SyntaxToken,
    },
    util::{str_literal_value, unescape, EscapeError},
    T,
};

/// Whether the identifier is reserved by Rhai so that
/// it cannot be used as a name for anything.
///
/// This does not include keywords that are not parsed as identifiers.
#[must_use]
pub fn is_reserved_ident(ident: &str) -> bool {
    ident == "this" || is_keyword_function(ident)
}

/// Built-in functions with reserved names.
#[must_use]
pub fn is_keyword_function(ident: &str) -> bool {
    matches!(
        ident,
        "print"
            | "debug"
            | "type_of"
            | "eval"
            | "Fn"
            | "call"
            | "curry"
            | "is_def_var"
            | "is_def_fn"
            | "is_shared"
    )
}

/// Built-in functions with reserved names that can be called as methods.
#[must_use]
pub fn is_keyword_method(ident: &str) -> bool {
    matches!(ident, "type_of" | "call" | "curry" | "is_shared")
}

/// Validate a script and collect the errors.
pub fn validate(root: &SyntaxNode, errors: &mut Vec<ParseError>) {
    if root.kind() != RHAI {
        return;
    }

    let mut validator = Validator {
        errors,
        functions: HashSet::new(),
        variables: Vec::new(),
        captures: HashSet::new(),
        constant_closures: HashSet::new(),
    };

    validator.children(
        root,
        Position {
            global: true,
            in_fn: false,
            in_loop: false,
        },
    );
}

#[derive(Clone, Copy)]
struct Position {
    /// Not inside a block or a function.
    global: bool,
    in_fn: bool,
    in_loop: bool,
}

struct Validator<'e> {
    errors: &'e mut Vec<ParseError>,
    /// The type of `this`, the name and the number of parameters.
    functions: HashSet<(Option<String>, String, usize)>,
    /// Variables that are visible at this point and whether they are constant.
    variables: Vec<(String, bool)>,
    /// Variables that are used in the current closure, but declared elsewhere.
    captures: HashSet<String>,
    /// Closures without captures, Rhai knows their type during parsing.
    constant_closures: HashSet<TextRange>,
}

impl Validator<'_> {
    fn error(&mut self, range: TextRange, message: impl Into<String>) {
        self.errors.push(ParseError::new(
            range,
            ParseErrorKind::Invalid(message.into()),
        ));
    }

    fn children(&mut self, node: &SyntaxNode, pos: Position) {
        for child in node.children_with_tokens() {
            match child {
                NodeOrToken::Node(n) => self.node(&n, pos),
                NodeOrToken::Token(t) => self.token(&t),
            }
        }
    }

    /// Visit the children with a different set of variables.
    fn function_body(&mut self, node: &SyntaxNode) {
        let variables = std::mem::take(&mut self.variables);

        self.params(node);
        self.children(
            node,
            Position {
                global: false,
                in_fn: true,
                in_loop: false,
            },
        );

        self.variables = variables;
    }

    fn node(&mut self, node: &SyntaxNode, pos: Position) {
        match node.kind() {
            EXPR_BLOCK | LIT_STR_TEMPLATE_INTERPOLATION => {
                let variable_count = self.variables.len();
                self.children(
                    node,
                    Position {
                        global: false,
                        ..pos
                    },
                );
                self.variables.truncate(variable_count);
            }
            EXPR_FN => {
                if !pos.global {
                    self.error(
                        first_token_range(node),
                        "functions can only be defined at the global level",
                    );
                }
                self.function(node);
                self.function_body(node);
            }
            EXPR_CLOSURE => {
                let outer = std::mem::take(&mut self.captures);
                self.function_body(node);
                let captures = std::mem::replace(&mut self.captures, outer);

                if captures.is_empty() {
                    self.constant_closures.insert(node.text_range());
                }
                for name in captures {
                    self.capture(&name);
                }
            }
            EXPR_LOOP | EXPR_WHILE | EXPR_DO => {
                for child in node.children() {
                    let is_body = child.kind() == EXPR_BLOCK;
                    self.node(
                        &child,
                        Position {
                            in_loop: pos.in_loop || is_body,
                            ..pos
                        },
                    );
                    if !is_body {
                        self.bool_expr(&child);
                    }
                }
            }
            EXPR_FOR => self.for_loop(node, pos),
            EXPR_IF | SWITCH_ARM_CONDITION => {
                self.children(node, pos);
                if let Some(cond) = node.children().find(|c| c.kind() == EXPR) {
                    self.bool_expr(&cond);
                }
            }
            EXPR_BREAK | EXPR_CONTINUE => {
                if !pos.in_loop {
                    let keyword = if node.kind() == EXPR_BREAK {
                        "break"
                    } else {
                        "continue"
                    };
                    self.error(
                        first_token_range(node),
                        format!("`{keyword}` can only be used inside loops"),
                    );
                }
                self.children(node, pos);
            }
            EXPR_LET | EXPR_CONST => {
                self.children(node, pos);
                if let Some(ident) = find_token(node, IDENT) {
                    self.declare(&ident, node.kind() == EXPR_CONST);
                }
            }
            EXPR_IMPORT | EXPORT_IDENT => {
                for ident in tokens(node).filter(|t| t.kind() == IDENT) {
                    self.name(&ident);
                }
                self.children(node, pos);
            }
            EXPR_EXPORT => {
                if !pos.global {
                    self.error(
                        first_token_range(node),
                        "`export` can only be used at the global level",
                    );
                }
                self.children(node, pos);
            }
            EXPR_TRY => self.try_catch(node, pos),
            EXPR_SWITCH => {
                self.children(node, pos);
                self.switch_arms(node);
            }
            EXPR_IDENT => {
                if let Some(ident) = find_token(node, IDENT) {
                    self.ident_expr(node, &ident, pos);

                    // In `1.true` the keyword is lexed as an identifier.
                    if SyntaxKind::lexer(ident.text()).next() != Some(IDENT) {
                        self.error(ident.text_range(), "expected the name of a property");
                    }
                }
            }
            PATH => {
                for ident in tokens(node).filter(|t| t.kind() == IDENT) {
                    self.name(&ident);
                }
                // The first part might be in parentheses.
                self.children(node, pos);
            }
            EXPR_PAREN => {
                // `()` is a single token in Rhai.
                if node.first_child().is_none() && node.text() != "()" {
                    self.error(
                        node.text_range(),
                        "there must be no whitespace in the unit value `()`",
                    );
                }
                self.children(node, pos);
            }
            EXPR_OBJECT => {
                self.object(node);
                self.children(node, pos);
            }
            EXPR_CALL => {
                self.caller_scope_call(node);
                self.children(node, pos);
            }
            EXPR_INDEX => {
                self.index(node);
                self.children(node, pos);
            }
            EXPR_BINARY => {
                self.children(node, pos);
                self.binary(node);
            }
            _ => self.children(node, pos),
        }
    }

    fn token(&mut self, token: &SyntaxToken) {
        let is_template_segment = || {
            token
                .parent()
                .map_or(false, |p| p.kind() == LIT_STR_TEMPLATE)
        };

        match token.kind() {
            LIT_STR if token.text().starts_with('"') && !is_template_segment() => {
                let text = token.text();
                self.escapes(token, &text[1..text.len().max(2) - 1], '"');
            }
            LIT_CHAR => {
                let text = token.text();
                self.escapes(token, &text[1..text.len().max(2) - 1], '\'');
                if text == "'''" {
                    self.error(token.text_range(), "invalid character");
                }
            }
            // The digits can only be omitted if something follows.
            LIT_FLOAT if token.text().ends_with('.') && token.next_token().is_none() => {
                self.error(token.text_range(), "malformed number");
            }
            LIT_INT => {
                let radix = match token.text().get(..2) {
                    Some("0x" | "0X") => 16,
                    Some("0o" | "0O") => 8,
                    Some("0b" | "0B") => 2,
                    _ => return,
                };
                if u64::from_str_radix(&token.text()[2..].replace('_', ""), radix).is_err() {
                    self.error(token.text_range(), "malformed number");
                }
            }
            _ => {}
        }
    }

    fn escapes(&mut self, token: &SyntaxToken, content: &str, termination_char: char) {
        for EscapeError::MalformedEscapeSequence(seq, range) in
            unescape(content, termination_char).1
        {
            let start = token.text_range().start() + TextSize::from(1);
            let end = token.text_range().end();
            self.error(
                TextRange::new(
                    (start + range.start()).min(end),
                    (start + range.end()).min(end),
                ),
                format!("malformed escape sequence `{seq}`"),
            );
        }
    }

    /// Check the name of something that is being declared.
    fn name(&mut self, ident: &SyntaxToken) {
        if is_reserved_ident(ident.text()) {
            self.error(
                ident.text_range(),
                format!("`{}` is a reserved keyword", ident.text()),
            );
        }
    }

    fn declare(&mut self, ident: &SyntaxToken, constant: bool) {
        self.name(ident);
        self.variables.push((ident.text().into(), constant));
    }

    fn function(&mut self, node: &SyntaxNode) {
        let func = match ExprFn::cast(node.clone()) {
            Some(f) => f,
            None => return,
        };
        let name = match func.ident_token() {
            Some(n) => n,
            None => return,
        };

        self.name(&name);

        if let Some(ty) = func.ty().and_then(|ty| ty.name_token()) {
            if ty.kind() == IDENT {
                self.name(&ty);
            }
        }

        let ty = func.ty().and_then(|ty| ty.name()).map(|name| {
            // The integer and float types are configurable in Rhai, these are the defaults.
            match name.as_str() {
                "int" => "i64".into(),
                "float" => "f64".into(),
                _ => name,
            }
        });
        let param_count = func.param_list().map_or(0, |p| p.params().count());

        if !self.functions.insert((ty, name.text().into(), param_count)) {
            self.error(
                name.text_range(),
                format!(
                    "function `{}` with {} parameters is already defined",
                    name.text(),
                    param_count
                ),
            );
        }
    }

    /// Declare the parameters of a function or closure.
    fn params(&mut self, node: &SyntaxNode) {
        let mut names = HashSet::new();
        for param in params(node) {
            if !names.insert(param.text().to_string()) {
                self.error(
                    param.text_range(),
                    format!("duplicate parameter `{}`", param.text()),
                );
            }
            self.declare(&param, false);
        }
    }

    fn for_loop(&mut self, node: &SyntaxNode, pos: Position) {
        let variable_count = self.variables.len();

        for child in node.children() {
            match child.kind() {
                EXPR => {
                    self.node(&child, pos);
                    if matches!(
                        LiteralKind::of(&child),
                        LiteralKind::Unit
                            | LiteralKind::Bool
                            | LiteralKind::Int
                            | LiteralKind::Float
                            | LiteralKind::Char
                            | LiteralKind::Object
                    ) {
                        self.error(child.text_range(), "expected something iterable");
                    }
                }
                EXPR_BLOCK => {
                    let idents = node
                        .children()
                        .filter(|c| c.kind() == PAT)
                        .flat_map(|p| p.descendants_with_tokens())
                        .filter_map(NodeOrToken::into_token)
                        .filter(|t| t.kind() == IDENT);
                    for ident in idents {
                        self.declare(&ident, false);
                    }
                    self.node(
                        &child,
                        Position {
                            in_loop: true,
                            ..pos
                        },
                    );
                }
                PAT => {
                    if let Some(tuple) = child.children().find(|c| c.kind() == PAT_TUPLE) {
                        let idents = params(&child);
                        let comma_count = tokens(&tuple).filter(|t| t.kind() == T![","]).count();
                        if idents.len() != 2 || comma_count != 1 {
                            self.error(
                                tuple.text_range(),
                                "expected exactly two variables, e.g. `(item, counter)`",
                            );
                        } else if idents[0].text() == idents[1].text() {
                            self.error(
                                idents[1].text_range(),
                                format!("duplicate variable `{}`", idents[1].text()),
                            );
                        }
                    }
                }
                _ => self.node(&child, pos),
            }
        }

        self.variables.truncate(variable_count);
    }

    fn try_catch(&mut self, node: &SyntaxNode, pos: Position) {
        let variable_count = self.variables.len();

        for child in node.children() {
            if child.kind() == PARAM_LIST {
                let idents = params(&child);
                let has_comma = tokens(&child).any(|t| t.kind() == T![","]);
                if idents.len() != 1 || has_comma {
                    self.error(child.text_range(), "expected exactly one variable");
                }
                for ident in idents {
                    self.declare(&ident, false);
                }
            } else {
                self.node(&child, pos);
            }
        }

        self.variables.truncate(variable_count);
    }

    fn switch_arms(&mut self, node: &SyntaxNode) {
        let mut default_range: Option<TextRange> = None;
        let mut had_range = false;

        let arms = node
            .children()
            .filter(|c| c.kind() == SWITCH_ARM_LIST)
            .flat_map(|c| c.children())
            .filter(|c| c.kind() == SWITCH_ARM);

        for arm in arms {
            if let Some(range) = default_range {
                self.error(range, "the default case must be the last one");
                return;
            }

            if let Some(discard) = find_token(&arm, T!["_"]) {
                if let Some(cond) = arm.children().find(|c| c.kind() == SWITCH_ARM_CONDITION) {
                    self.error(
                        cond.text_range(),
                        "the default case cannot have a condition",
                    );
                }
                default_range = Some(discard.text_range());
                continue;
            }

            let pattern = match arm.first_child() {
                // An omitted pattern is a syntax error.
                Some(p) if p.kind() == EXPR && p.first_child().is_some() => p,
                _ => continue,
            };

            let mut has_range = false;
            for case in switch_cases(&pattern) {
                match SwitchCase::of(&case) {
                    Some(SwitchCase::Range { empty }) => has_range |= !empty,
                    Some(SwitchCase::Number) if had_range || has_range => {
                        self.error(case.text_range(), "numeric cases cannot follow ranges")
                    }
                    Some(_) => {}
                    None => self.error(case.text_range(), "expected a literal"),
                }
            }
            had_range |= has_range;
        }
    }

    /// A variable is used in the current closure.
    fn capture(&mut self, name: &str) {
        if !self.variables.iter().any(|(variable, _)| variable == name) {
            self.captures.insert(name.into());
        }
    }

    fn ident_expr(&mut self, node: &SyntaxNode, ident: &SyntaxToken, pos: Position) {
        let name = ident.text();

        if !is_reserved_ident(name) {
            if is_variable(node) {
                self.capture(name);
            }
            return;
        }

        let expr = match node.parent() {
            Some(p) => p,
            None => return,
        };

        // The right side of `.` or `?.`
        let access = expr
            .parent()
            .filter(|p| is_access(p) && p.last_child().as_ref() == Some(&expr));

        if name == "this" && access.is_none() {
            if !pos.in_fn {
                self.error(ident.text_range(), "`this` can only be used in functions");
            }
            return;
        }

        let callee = match &access {
            Some(access) => access.parent(),
            None => Some(expr),
        };
        let is_called = callee.map_or(false, |callee| {
            callee.parent().map_or(false, |p| {
                p.kind() == EXPR_CALL && p.first_child().as_ref() == Some(&callee)
            })
        });

        let valid = is_called
            && if access.is_some() {
                is_keyword_method(name)
            } else {
                is_keyword_function(name)
            };

        if !valid {
            self.name(ident);
        }
    }

    fn object(&mut self, node: &SyntaxNode) {
        let mut names = HashSet::new();
        for field in node.children().filter(|c| c.kind() == OBJECT_FIELD) {
            let property = match tokens(&field).find(|t| matches!(t.kind(), IDENT | LIT_STR)) {
                Some(p) => p,
                None => continue,
            };

            if property.kind() == IDENT {
                self.name(&property);
            }

            let name = str_literal_value(property.text());
            if names.contains(&name) {
                self.error(
                    property.text_range(),
                    format!("duplicate property `{name}`"),
                );
            }
            names.insert(name);
        }
    }

    /// Calls such as `foo!()`.
    fn caller_scope_call(&mut self, node: &SyntaxNode) {
        let bang = match find_token(node, T!["!"]) {
            Some(b) => b,
            None => return,
        };

        let callee_kind = node
            .first_child()
            .and_then(|e| e.first_child())
            .map(|e| e.kind());

        match callee_kind {
            Some(EXPR_PATH) => self.error(
                bang.text_range(),
                "`!` cannot be used to call functions of modules",
            ),
            Some(EXPR_BINARY) => {
                self.error(bang.text_range(), "`!` cannot be used to call methods");
            }
            _ => {}
        }
    }

    fn index(&mut self, node: &SyntaxNode) {
        let mut exprs = node.children().filter(|c| c.kind() == EXPR);

        if let (Some(base), Some(index)) = (exprs.next(), exprs.next()) {
            let index_kind = LiteralKind::of(&index);

            let valid = match LiteralKind::of(&base) {
                LiteralKind::Object => {
                    matches!(index_kind, LiteralKind::Str | LiteralKind::Other)
                }
                LiteralKind::Int | LiteralKind::Array | LiteralKind::Str => {
                    matches!(index_kind, LiteralKind::Int | LiteralKind::Other)
                }
                _ => true,
            };

            // Arrays and objects are fine as far as the Rhai parser is concerned.
            if !valid && !matches!(index_kind, LiteralKind::Array | LiteralKind::Object) {
                self.error(index.text_range(), "invalid index");
            }
        }
    }

    fn binary(&mut self, node: &SyntaxNode) {
        let op = match tokens(node).find(|t| is_significant(t.kind())) {
            Some(op) => op,
            None => return,
        };

        match op.kind() {
            T!["&&"] | T!["||"] => {
                for operand in node.children().filter(|c| c.kind() == EXPR) {
                    self.bool_expr(&operand);
                }
            }
            kind if kind.is_assignment_op() => {
                if let Some(target) = node.first_child() {
                    if target.text_range().end() <= op.text_range().start() {
                        self.assignment_target(&target);
                    }
                }
            }
            _ => {}
        }
    }

    fn assignment_target(&mut self, target: &SyntaxNode) {
        let invalid = |this: &mut Self| {
            this.error(target.text_range(), "cannot assign to this expression");
        };

        let mut expr = match unwrap_expr(target) {
            Some(e) => e,
            None => return,
        };

        if expr.kind() == EXPR_IDENT {
            if let Some(ident) = find_token(&expr, IDENT) {
                let constant = self
                    .variables
                    .iter()
                    .rev()
                    .find(|(name, _)| name == ident.text())
                    .map_or(false, |(_, constant)| *constant);

                if constant {
                    self.error(
                        ident.text_range(),
                        format!("cannot assign to the constant `{}`", ident.text()),
                    );
                }
            }
            return;
        }

        // `foo.bar[0].baz`, without any calls
        loop {
            match expr.kind() {
                EXPR_IDENT | EXPR_PATH => return,
                EXPR_INDEX => {}
                EXPR_BINARY if is_access(&expr) => {}
                _ => return invalid(self),
            }

            expr = match expr.first_child().as_ref().and_then(unwrap_expr) {
                Some(e) => e,
                None => return,
            };
        }
    }

    fn bool_expr(&mut self, expr: &SyntaxNode) {
        let is_closure = unwrap_expr(expr).map_or(false, |e| {
            e.kind() == EXPR_CLOSURE && self.constant_closures.contains(&e.text_range())
        });

        if is_closure
            || !matches!(
                LiteralKind::of(expr),
                LiteralKind::Bool | LiteralKind::Logical | LiteralKind::Other
            )
        {
            self.error(expr.text_range(), "expected a boolean expression");
        }
    }
}

/// The kind of a literal value, only as far as Rhai
/// is concerned during parsing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LiteralKind {
    Unit,
    Bool,
    Int,
    Float,
    Char,
    Str,
    Array,
    Object,
    /// `&&` or `||`
    Logical,
    Other,
}

impl LiteralKind {
    fn of(expr: &SyntaxNode) -> Self {
        let expr = match unwrap_expr(expr) {
            Some(e) => e,
            None => return Self::Other,
        };

        match expr.kind() {
            EXPR_PAREN => Self::Unit,
            EXPR_ARRAY => Self::Array,
            EXPR_OBJECT => Self::Object,
            EXPR_LIT => match literal_token(&expr).map(|t| t.kind()) {
                Some(LIT_BOOL) => Self::Bool,
                Some(LIT_INT) => Self::Int,
                Some(LIT_FLOAT) => Self::Float,
                Some(LIT_CHAR) => Self::Char,
                _ => Self::Str,
            },
            EXPR_UNARY if find_token(&expr, T!["!"]).is_none() => {
                match expr.first_child().map(|e| Self::of(&e)) {
                    Some(kind @ (Self::Int | Self::Float)) => kind,
                    _ => Self::Other,
                }
            }
            EXPR_BINARY if tokens(&expr).any(|t| matches!(t.kind(), T!["&&"] | T!["||"])) => {
                Self::Logical
            }
            _ => Self::Other,
        }
    }
}

enum SwitchCase {
    Number,
    Range { empty: bool },
    Other,
}

impl SwitchCase {
    fn of(expr: &SyntaxNode) -> Option<Self> {
        Some(match LiteralKind::of(expr) {
            LiteralKind::Int | LiteralKind::Float => Self::Number,
            LiteralKind::Unit | LiteralKind::Bool | LiteralKind::Char => Self::Other,
            LiteralKind::Str => {
                if expr
                    .descendants()
                    .any(|n| n.kind() == LIT_STR_TEMPLATE_INTERPOLATION)
                {
                    return None;
                }
                Self::Other
            }
            LiteralKind::Array => unwrap_expr(expr)?
                .children()
                .all(|c| is_constant(&c))
                .then_some(Self::Other)?,
            LiteralKind::Object => unwrap_expr(expr)?
                .children()
                .flat_map(|field| field.children())
                .all(|c| is_constant(&c))
                .then_some(Self::Other)?,
            LiteralKind::Logical => return None,
            LiteralKind::Other => {
                let expr = unwrap_expr(expr)?;

                match expr.kind() {
                    // This is compiled to a function pointer, unlike closures.
                    EXPR_CALL => {
                        let callee = expr.first_child()?;
                        let mut args = callee.next_sibling()?.children();
                        let arg = args.next()?;

                        return (callee.text() == "Fn"
                            && args.next().is_none()
                            && LiteralKind::of(&arg) == LiteralKind::Str)
                            .then_some(Self::Other);
                    }
                    _ => {}
                }

                let op = tokens(&expr).find(|t| matches!(t.kind(), T![".."] | T!["..="]))?;
                let is_start = |c: &SyntaxNode| c.text_range().end() <= op.text_range().start();

                let start = match expr.children().find(is_start) {
                    Some(c) => int_value(&c)?,
                    None => 0,
                };
                let end = match expr.children().find(|c| !is_start(c)) {
                    Some(c) => int_value(&c)?,
                    None => i64::MAX,
                };

                Self::Range {
                    empty: start > end || (start == end && op.kind() == T![".."]),
                }
            }
        })
    }
}

/// Whether all elements in an array or object are constant,
/// ranges are not in these cases.
fn is_constant(expr: &SyntaxNode) -> bool {
    matches!(
        SwitchCase::of(expr),
        Some(SwitchCase::Number | SwitchCase::Other)
    ) && unwrap_expr(expr).map_or(true, |e| e.kind() != EXPR_CALL)
}

fn int_value(expr: &SyntaxNode) -> Option<i64> {
    let expr = unwrap_expr(expr)?;

    if expr.kind() == EXPR_UNARY {
        let value = int_value(&expr.first_child()?)?;
        return if find_token(&expr, T!["-"]).is_some() {
            value.checked_neg()
        } else if find_token(&expr, T!["+"]).is_some() {
            Some(value)
        } else {
            None
        };
    }

    let token = literal_token(&expr)?;

    if token.kind() != LIT_INT {
        return None;
    }

    let text = token.text().replace('_', "");

    #[allow(clippy::cast_possible_wrap)]
    let parse_radix = |radix| {
        u64::from_str_radix(&text[2..], radix)
            .ok()
            .map(|v| v as i64)
    };

    match text.get(..2) {
        Some("0x" | "0X") => parse_radix(16),
        Some("0o" | "0O") => parse_radix(8),
        Some("0b" | "0B") => parse_radix(2),
        _ => text.parse().ok(),
    }
}

/// Alternatives in a switch arm, e.g. `1 | 2 | 3`.
fn switch_cases(pattern: &SyntaxNode) -> Vec<SyntaxNode> {
    match pattern.first_child() {
        Some(binary) if binary.kind() == EXPR_BINARY && find_token(&binary, T!["|"]).is_some() => {
            binary.children().flat_map(|c| switch_cases(&c)).collect()
        }
        _ => vec![pattern.clone()],
    }
}

/// Get the inner `EXPR_*` node, ignoring all parentheses.
fn unwrap_expr(expr: &SyntaxNode) -> Option<SyntaxNode> {
    let mut expr = if expr.kind() == EXPR {
        expr.first_child()?
    } else {
        expr.clone()
    };

    while matches!(expr.kind(), EXPR_PAREN | EXPR) {
        match expr.first_child() {
            Some(inner) => expr = inner,
            None => break,
        }
    }

    Some(expr)
}

/// Whether an `EXPR_IDENT` is a variable, and not a property or the name of a function.
fn is_variable(node: &SyntaxNode) -> bool {
    let expr = match node.parent() {
        Some(e) => e,
        None => return true,
    };

    expr.parent().map_or(true, |parent| match parent.kind() {
        EXPR_CALL => parent.first_child().as_ref() != Some(&expr),
        EXPR_BINARY if is_access(&parent) => parent.last_child().as_ref() != Some(&expr),
        _ => true,
    })
}

fn is_access(node: &SyntaxNode) -> bool {
    node.kind() == EXPR_BINARY && tokens(node).any(|t| matches!(t.kind(), T!["."] | T!["?."]))
}

fn is_significant(kind: SyntaxKind) -> bool {
    !matches!(
        kind,
        WHITESPACE | COMMENT_BLOCK | COMMENT_LINE | COMMENT_BLOCK_DOC | COMMENT_LINE_DOC
    )
}

fn tokens(node: &SyntaxNode) -> impl Iterator<Item = SyntaxToken> {
    node.children_with_tokens()
        .filter_map(NodeOrToken::into_token)
}

fn find_token(node: &SyntaxNode, kind: SyntaxKind) -> Option<SyntaxToken> {
    tokens(node).find(|t| t.kind() == kind)
}

fn first_token_range(node: &SyntaxNode) -> TextRange {
    tokens(node)
        .next()
        .map_or_else(|| node.text_range(), |t| t.text_range())
}

fn literal_token(expr: &SyntaxNode) -> Option<SyntaxToken> {
    expr.children()
        .find(|c| c.kind() == LIT)
        .and_then(|lit| tokens(&lit).next())
}

/// Parameters that belong directly to the function, closure, pattern, etc.
fn params(node: &SyntaxNode) -> Vec<SyntaxToken> {
    let list = if matches!(node.kind(), PARAM_LIST | PAT_TUPLE) {
        Some(node.clone())
    } else {
        node.children()
            .find(|c| matches!(c.kind(), PARAM_LIST | PAT_TUPLE))
    };

    list.into_iter()
        .flat_map(|l| l.children())
        .filter_map(Param::cast)
        .filter_map(|p| p.ident_token())
        .collect()
}
