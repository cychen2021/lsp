use crate::{world::Document, World};
use lsp_async_stub::{
    rpc::Error,
    util::{relative_range, LspExt, Mapper, Position},
    Context, Params,
};
use lsp_types::{
    SemanticToken, SemanticTokenModifier, SemanticTokenType, SemanticTokens, SemanticTokensParams,
    SemanticTokensRangeParams, SemanticTokensRangeResult, SemanticTokensResult, Url,
};
use rhai_common::{environment::Environment, util::Normalize};
use rhai_hir::{
    source::Source,
    symbol::{ReferenceTarget, SymbolKind, VirtualSymbol},
    Hir, Symbol, TypeKind,
};
use rhai_rowan::{
    syntax::{SyntaxElement, SyntaxKind, SyntaxNode, SyntaxToken},
    TextRange, TextSize,
};
use std::collections::HashMap;

#[tracing::instrument(skip_all)]
pub(crate) async fn semantic_tokens<E: Environment>(
    context: Context<World<E>>,
    params: Params<SemanticTokensParams>,
) -> Result<Option<SemanticTokensResult>, Error> {
    let p = params.required()?;

    Ok(tokens(context, p.text_document.uri, None)
        .await?
        .map(SemanticTokensResult::Tokens))
}

#[tracing::instrument(skip_all)]
pub(crate) async fn semantic_tokens_range<E: Environment>(
    context: Context<World<E>>,
    params: Params<SemanticTokensRangeParams>,
) -> Result<Option<SemanticTokensRangeResult>, Error> {
    let p = params.required()?;

    Ok(tokens(context, p.text_document.uri, Some(p.range))
        .await?
        .map(SemanticTokensRangeResult::Tokens))
}

async fn tokens<E: Environment>(
    context: Context<World<E>>,
    uri: Url,
    range: Option<lsp_types::Range>,
) -> Result<Option<SemanticTokens>, Error> {
    let workspaces = context.workspaces.read().await;
    let ws = workspaces.by_document(&uri);
    let doc = ws.document(&uri)?;

    if !ws.config.syntax.semantic_tokens {
        return Ok(None);
    }

    let source = match ws.hir.source_by_url(&uri.normalize()) {
        Some(s) => s,
        None => return Ok(None),
    };

    let syntax = doc.parse.clone_syntax();

    let range = range.map_or(syntax.text_range(), |range| {
        text_range(doc, range, syntax.text_range())
    });

    let mut builder = SemanticTokensBuilder::new(&doc.mapper);
    collect_tokens(&ws.hir, source, &syntax, range, &mut builder);

    Ok(Some(SemanticTokens {
        result_id: None,
        data: builder.finish(),
    }))
}

/// Positions outside of the document are at the end.
fn text_range(doc: &Document, range: lsp_types::Range, document: TextRange) -> TextRange {
    let offset = |position| {
        doc.mapper
            .offset(Position::from_lsp(position))
            .map_or(document.end(), |offset| offset.min(document.end()))
    };

    let start = offset(range.start);
    TextRange::new(start, offset(range.end).max(start))
}

/// Only names are included, the grammar is enough for everything else.
fn collect_tokens(
    hir: &Hir,
    source: Source,
    syntax: &SyntaxNode,
    range: TextRange,
    builder: &mut SemanticTokensBuilder,
) {
    let mut symbols: HashMap<TextRange, Symbol> = HashMap::new();
    let mut in_docs = Vec::new();

    for (symbol, data) in hir.symbols().filter(|(_, data)| data.source.is(source)) {
        if let Some(selection) = data.selection_range() {
            // The names of symbols are the same if there are more, e.g. for exports.
            symbols.insert(selection, symbol);
            in_docs.push((selection, symbol));
        }
    }

    for token in syntax
        .descendants_with_tokens()
        .filter_map(SyntaxElement::into_token)
        .skip_while(|t| t.text_range().end() <= range.start())
        .take_while(|t| t.text_range().start() < range.end())
    {
        match token.kind() {
            SyntaxKind::IDENT | SyntaxKind::LIT_STR => {
                let symbol = symbols.get(&token.text_range()).copied();
                if let Some((ty, modifiers)) = classify(hir, &token, symbol) {
                    builder.add(token.text_range(), ty, modifiers);
                }
            }
            // These contain definitions.
            SyntaxKind::COMMENT_BLOCK_DOC => {
                for &(selection, symbol) in in_docs.iter().filter(|(selection, _)| {
                    token.text_range().contains_range(*selection)
                        && selection.start() < range.end()
                        && selection.end() > range.start()
                }) {
                    if let Some((ty, modifiers)) = classify_symbol(hir, symbol) {
                        builder.add(selection, ty, modifiers | TokenModifier::Declaration as u32);
                    }
                }
            }
            _ => {}
        }
    }
}

type Classification = (TokenType, u32);

fn classify(hir: &Hir, token: &SyntaxToken, symbol: Option<Symbol>) -> Option<Classification> {
    const DECLARATION: u32 = TokenModifier::Declaration as u32;
    const READONLY: u32 = TokenModifier::ReadOnly as u32;

    let parent = token.parent()?;

    // Strings are only names in some cases.
    if token.kind() == SyntaxKind::LIT_STR && parent.kind() != SyntaxKind::EXPR_FN_TY {
        return None;
    }

    let is_first_ident = || {
        parent
            .children_with_tokens()
            .filter_map(SyntaxElement::into_token)
            .find(|t| t.kind() == SyntaxKind::IDENT)
            .as_ref()
            == Some(token)
    };

    Some(match parent.kind() {
        SyntaxKind::EXPR_FN if parent_has_type(&parent) => (TokenType::Method, DECLARATION),
        SyntaxKind::EXPR_FN => (TokenType::Function, DECLARATION),
        SyntaxKind::EXPR_FN_TY => (TokenType::Type, type_modifiers(token.text())),

        // for (item, index) in ...
        SyntaxKind::PARAM
            if parent
                .parent()
                .map_or(false, |p| p.kind() == SyntaxKind::PAT_TUPLE) =>
        {
            (TokenType::Variable, DECLARATION)
        }
        SyntaxKind::PARAM | SyntaxKind::TYPED_PARAM => (TokenType::Parameter, DECLARATION),
        SyntaxKind::EXPR_LET => (variable_type(hir, symbol), DECLARATION),
        SyntaxKind::EXPR_CONST => (variable_type(hir, symbol), DECLARATION | READONLY),
        SyntaxKind::PAT | SyntaxKind::PAT_IDENT | SyntaxKind::PAT_TUPLE => {
            (TokenType::Variable, DECLARATION)
        }
        SyntaxKind::EXPR_IMPORT | SyntaxKind::DEF_IMPORT => (TokenType::Module, DECLARATION),

        SyntaxKind::OBJECT_FIELD | SyntaxKind::TYPE_OBJECT_FIELD => {
            (TokenType::Property, DECLARATION)
        }
        SyntaxKind::EXPR_BINARY => (TokenType::CustomOperator, 0),

        SyntaxKind::EXPR_IDENT => {
            if token.text() == "this" {
                return None;
            }

            let expr = expression(&parent);
            let is_callee = is_callee(&expr);

            if is_property(&expr) {
                if is_callee || expr.parent().map_or(false, |p| is_callee_node(&p)) {
                    (TokenType::Method, 0)
                } else {
                    (TokenType::Property, 0)
                }
            } else if let Some(classification) = symbol.and_then(|s| classify_symbol(hir, s)) {
                classification
            } else if is_callee {
                (TokenType::Function, 0)
            } else {
                return None;
            }
        }

        SyntaxKind::PATH => {
            let is_last = parent
                .children_with_tokens()
                .filter_map(SyntaxElement::into_token)
                .filter(|t| t.kind() == SyntaxKind::IDENT)
                .last()
                .as_ref()
                == Some(token);

            if !is_last {
                (TokenType::Module, 0)
            } else if let Some(classification) = symbol.and_then(|s| classify_symbol(hir, s)) {
                classification
            } else if parent
                .parent()
                .map_or(false, |p| is_callee(&expression(&p)))
            {
                (TokenType::Function, 0)
            } else {
                // Only constants can be exported.
                (TokenType::Variable, READONLY)
            }
        }

        SyntaxKind::EXPORT_IDENT => symbol
            .and_then(|s| classify_symbol(hir, s))
            .unwrap_or((TokenType::Variable, 0)),

        SyntaxKind::DEF_MODULE | SyntaxKind::DEF_MODULE_INLINE => (TokenType::Module, DECLARATION),
        SyntaxKind::DEF_CONST => (TokenType::Variable, DECLARATION | READONLY),
        SyntaxKind::DEF_LET => (TokenType::Variable, DECLARATION),
        SyntaxKind::DEF_FN => match symbol.and_then(|s| hir[s].kind.as_fn()) {
            Some(f) if f.getter || f.setter => (TokenType::Property, DECLARATION),
            Some(_) => (TokenType::Function, DECLARATION),
            // `get` or `set`
            None => (TokenType::CustomOperator, 0),
        },
        // `op` or `type`
        SyntaxKind::DEF_OP | SyntaxKind::DEF_TYPE if is_first_ident() => {
            (TokenType::CustomOperator, 0)
        }
        SyntaxKind::DEF_OP => (TokenType::Operator, DECLARATION),
        SyntaxKind::DEF_TYPE => (TokenType::Type, DECLARATION),
        SyntaxKind::TYPE_IDENT => (TokenType::Type, type_modifiers(token.text())),

        _ => return None,
    })
}

/// Classify a symbol based on what it refers to.
fn classify_symbol(hir: &Hir, symbol: Symbol) -> Option<Classification> {
    // References can be nested in case of exports.
    let mut symbol = symbol;

    for _ in 0..16 {
        let data = &hir[symbol];

        return Some(match &data.kind {
            SymbolKind::Ref(r) => match r.target {
                Some(ReferenceTarget::Symbol(target)) => {
                    symbol = target;
                    continue;
                }
                Some(ReferenceTarget::Module(_)) => (TokenType::Module, 0),
                // There can be more functions with the same name.
                None if !r.candidates.is_empty() => (TokenType::Function, 0),
                None => return None,
            },
            SymbolKind::Virtual(VirtualSymbol::Alias(alias)) => {
                symbol = alias.target;
                continue;
            }
            SymbolKind::Virtual(VirtualSymbol::Module(_)) => (TokenType::Module, 0),
            SymbolKind::Decl(d) if d.is_import => (TokenType::Module, 0),
            SymbolKind::Decl(d) if d.is_param => (TokenType::Parameter, 0),
            SymbolKind::Decl(d) => (
                variable_type(hir, Some(symbol)),
                if d.is_const {
                    TokenModifier::ReadOnly as u32
                } else {
                    0
                },
            ),
            SymbolKind::Fn(f) if f.getter || f.setter => (TokenType::Property, 0),
            SymbolKind::Fn(_) => (TokenType::Function, 0),
            SymbolKind::Op(_) => (TokenType::Operator, 0),
            SymbolKind::TypeDecl(_) => (TokenType::Type, 0),
            _ => return None,
        });
    }

    None
}

/// Variables that contain closures are shown as functions.
fn variable_type(hir: &Hir, symbol: Option<Symbol>) -> TokenType {
    match symbol.map(|s| &hir[hir[s].ty].kind) {
        Some(TypeKind::Fn(_)) => TokenType::Function,
        Some(TypeKind::Module) => TokenType::Module,
        _ => TokenType::Variable,
    }
}

fn type_modifiers(name: &str) -> u32 {
    if matches!(
        name.trim_matches(|c| matches!(c, '"' | '`')),
        "int"
            | "float"
            | "bool"
            | "char"
            | "string"
            | "String"
            | "array"
            | "Array"
            | "map"
            | "Map"
            | "blob"
            | "Blob"
            | "Fn"
            | "range"
            | "range="
            | "timestamp"
    ) {
        TokenModifier::DefaultLibrary as u32
    } else {
        0
    }
}

fn parent_has_type(function: &SyntaxNode) -> bool {
    function
        .children()
        .any(|c| c.kind() == SyntaxKind::EXPR_FN_TY)
}

/// The wrapper node of an expression.
fn expression(node: &SyntaxNode) -> SyntaxNode {
    node.parent()
        .filter(|p| p.kind() == SyntaxKind::EXPR)
        .unwrap_or_else(|| node.clone())
}

/// `foo` in `foo()`
fn is_callee(expr: &SyntaxNode) -> bool {
    expr.parent().map_or(false, |p| {
        p.kind() == SyntaxKind::EXPR_CALL && p.first_child().as_ref() == Some(expr)
    })
}

/// `x.foo` in `x.foo()`
fn is_callee_node(binary: &SyntaxNode) -> bool {
    binary.kind() == SyntaxKind::EXPR_BINARY && is_callee(&expression(binary))
}

/// `foo` in `x.foo`
fn is_property(expr: &SyntaxNode) -> bool {
    let mut siblings =
        std::iter::successors(expr.prev_sibling_or_token(), |e| e.prev_sibling_or_token());

    siblings
        .find(|e| {
            !matches!(
                e.kind(),
                SyntaxKind::WHITESPACE | SyntaxKind::COMMENT_LINE | SyntaxKind::COMMENT_BLOCK
            )
        })
        .map_or(false, |e| {
            matches!(e.kind(), SyntaxKind::PUNCT_DOT | SyntaxKind::OP_NULL_ACCESS)
        })
}

/// The index of the type in [`TokenType::LEGEND`].
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
#[repr(u32)]
pub enum TokenType {
    /// Custom operators and other names that are keywords depending on the context.
    CustomOperator,
    Function,
    Module,
    Variable,
    Method,
    Property,
    Parameter,
    Type,
    Operator,
}

impl TokenType {
    pub const LEGEND: &'static [SemanticTokenType] = &[
        SemanticTokenType::KEYWORD,
        SemanticTokenType::FUNCTION,
        SemanticTokenType::NAMESPACE,
        SemanticTokenType::VARIABLE,
        SemanticTokenType::METHOD,
        SemanticTokenType::PROPERTY,
        SemanticTokenType::PARAMETER,
        SemanticTokenType::TYPE,
        SemanticTokenType::OPERATOR,
    ];
}

/// The bits are the positions in [`TokenModifier::MODIFIERS`].
#[derive(Debug, Copy, Clone)]
#[repr(u32)]
pub enum TokenModifier {
    ReadOnly = 1,
    Declaration = 1 << 1,
    DefaultLibrary = 1 << 2,
}

impl TokenModifier {
    pub const MODIFIERS: &'static [SemanticTokenModifier] = &[
        SemanticTokenModifier::READONLY,
        SemanticTokenModifier::DECLARATION,
        SemanticTokenModifier::DEFAULT_LIBRARY,
    ];
}

struct SemanticTokensBuilder<'b> {
    tokens: Vec<(TextRange, TokenType, u32)>,
    mapper: &'b Mapper,
}

impl<'b> SemanticTokensBuilder<'b> {
    fn new(mapper: &'b Mapper) -> Self {
        Self {
            tokens: Vec::new(),
            mapper,
        }
    }

    fn add(&mut self, range: TextRange, ty: TokenType, modifiers: u32) {
        self.tokens.push((range, ty, modifiers));
    }

    fn finish(mut self) -> Vec<SemanticToken> {
        self.tokens.sort_by_key(|(range, ..)| range.start());

        let mut last_range = lsp_types::Range::default();
        let mut last_end = TextSize::from(0);
        let mut tokens = Vec::with_capacity(self.tokens.len());

        for (text_range, ty, modifiers) in self.tokens {
            // Tokens must not overlap.
            if text_range.start() < last_end || text_range.is_empty() {
                continue;
            }

            let range = match self.mapper.range(text_range) {
                // Most clients do not support tokens with multiple lines.
                Some(r) if r.start.line == r.end.line => r,
                _ => continue,
            };

            let relative = relative_range(range, lsp_async_stub::util::Range::from_lsp(last_range));

            #[allow(clippy::cast_possible_truncation)]
            tokens.push(SemanticToken {
                delta_line: relative.start.line as u32,
                delta_start: relative.start.character as u32,
                length: (relative
                    .end
                    .character
                    .saturating_sub(relative.start.character)) as u32,
                token_type: ty as u32,
                token_modifiers_bitset: modifiers,
            });

            last_range = range.into_lsp();
            last_end = text_range.end();
        }

        tokens
    }
}
