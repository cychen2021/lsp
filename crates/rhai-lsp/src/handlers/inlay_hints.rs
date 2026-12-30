use crate::{
    config::InlayHintsConfig,
    world::{Document, World},
};
use lsp_async_stub::{rpc, util::LspExt, Context, Params, RequestWriter};
use lsp_types::{
    request::InlayHintRefreshRequest, InlayHint, InlayHintKind, InlayHintParams, InlayHintTooltip,
};
use rhai_common::{environment::Environment, util::Normalize};
use rhai_hir::{source::Source, symbol::SymbolKind, ty::Type, Hir, Symbol};
use rhai_rowan::{
    syntax::{SyntaxElement, SyntaxKind, SyntaxNode, SyntaxToken},
    TextRange, TextSize,
};
use std::{collections::HashMap, sync::atomic::Ordering};

/// The number of characters of a type, longer ones are only complete in the tooltip.
const MAX_LENGTH: usize = 30;

#[tracing::instrument(skip_all)]
pub(crate) async fn inlay_hints<E: Environment>(
    context: Context<World<E>>,
    params: Params<InlayHintParams>,
) -> Result<Option<Vec<InlayHint>>, rpc::Error> {
    let p = params.required()?;
    let uri = p.text_document.uri;

    let workspaces = context.workspaces.read().await;
    let ws = workspaces.by_document(&uri);
    let doc = ws.document(&uri)?;

    // Everything has a type in definitions.
    if doc.is_def {
        return Ok(None);
    }

    let source = match ws.hir.source_by_url(&uri.normalize()) {
        Some(s) => s,
        None => return Ok(None),
    };

    let mut hints = Hints {
        hir: &ws.hir,
        doc,
        range: doc.text_range(p.range),
        config: &ws.config.inlay_hints,
        hints: Vec::new(),
    };
    hints.collect(source);
    hints.hints.sort_by_key(|(offset, _)| *offset);

    Ok(Some(
        hints.hints.into_iter().map(|(_, hint)| hint).collect(),
    ))
}

/// Hints depend on other files and the configuration, but clients
/// only request them again if the document itself changes.
pub(crate) async fn refresh_inlay_hints<E: Environment>(mut context: Context<World<E>>) {
    if !context.can_refresh_inlay_hints.load(Ordering::Relaxed) {
        return;
    }

    if let Err(error) = context
        .write_request::<InlayHintRefreshRequest, _>(None)
        .await
    {
        tracing::error!(%error, "failed to refresh inlay hints");
    }
}

struct Hints<'a> {
    hir: &'a Hir,
    doc: &'a Document,
    range: TextRange,
    config: &'a InlayHintsConfig,
    hints: Vec<(TextSize, InlayHint)>,
}

impl Hints<'_> {
    fn collect(&mut self, source: Source) {
        let hir = self.hir;
        // Calls and other expressions, there is only one symbol for each of these.
        let mut expressions = HashMap::new();
        let mut functions = HashMap::new();

        for (symbol, data) in hir.symbols().filter(|(_, data)| data.source.is(source)) {
            match &data.kind {
                SymbolKind::Decl(_) => self.variable(symbol),
                SymbolKind::Fn(_) => {
                    functions.extend(data.text_range().map(|range| (range, symbol)));
                }
                SymbolKind::Call(_)
                | SymbolKind::Binary(_)
                | SymbolKind::Index(_)
                | SymbolKind::Array(_)
                | SymbolKind::Object(_)
                | SymbolKind::Path(_) => {
                    expressions.extend(data.text_range().map(|range| (range, symbol)));
                }
                _ => {}
            }
        }

        for node in self.doc.parse.clone_syntax().descendants() {
            let range = node.text_range();

            if range.end() < self.range.start() || range.start() > self.range.end() {
                continue;
            }

            match node.kind() {
                SyntaxKind::EXPR_FN if self.config.return_types => {
                    if let Some(&symbol) = functions.get(&range) {
                        self.return_type(&node, symbol);
                    }
                }
                SyntaxKind::EXPR_CALL if self.config.parameter_names => {
                    if let Some(&symbol) = expressions.get(&range) {
                        self.parameter_names(&node, symbol);
                    }
                }
                SyntaxKind::EXPR_BINARY if self.config.chained_calls => {
                    self.chained_call(&node, &expressions);
                }
                _ => {}
            }
        }
    }

    fn variable(&mut self, symbol: Symbol) {
        let data = &self.hir[symbol];
        let (decl, range) = match (data.kind.as_decl(), data.selection_range()) {
            (Some(decl), Some(range)) => (decl, range),
            _ => return,
        };

        let is_enabled = if decl.is_param {
            self.config.closure_parameter_types
        } else {
            self.config.variable_types
        };

        // The type of a closure only repeats what is right after it.
        let is_closure = decl
            .value
            .map_or(false, |value| self.hir[value].kind.is_closure());

        if is_enabled && !decl.is_import && decl.ty_decl.is_none() && !is_closure {
            self.type_hint(range.end(), ": ", data.ty);
        }
    }

    fn return_type(&mut self, node: &SyntaxNode, function: Symbol) {
        let end = node
            .children()
            .find(|n| n.kind() == SyntaxKind::PARAM_LIST)
            .and_then(|n| last_token(&n))
            .filter(|t| t.kind() == SyntaxKind::PUNCT_PAREN_END);

        if let (Some(end), Some(f)) = (end, self.hir[self.hir[function].ty].kind.as_fn()) {
            self.type_hint(end.text_range().end(), " -> ", f.ret);
        }
    }

    fn parameter_names(&mut self, node: &SyntaxNode, call: Symbol) {
        let hir = self.hir;

        let callee = match hir[call].kind.as_call().and_then(|call| call.lhs) {
            Some(callee) => callee,
            None => return,
        };

        let (reference, is_method) = match &hir[callee].kind {
            SymbolKind::Binary(b) if b.is_field_access() => (b.rhs, true),
            SymbolKind::Path(p) => (p.segments.last().copied(), false),
            _ => (Some(callee), false),
        };

        // Nothing is shown if it could be more than one function.
        let function = match reference
            .and_then(|r| hir[r].target())
            .and_then(|target| target.as_symbol().copied())
            .filter(|&target| hir[target].kind.is_fn())
        {
            Some(function) => function,
            None => return,
        };

        let mut params = hir
            .params(function)
            .map(|(param, _)| hir[param].name(hir).unwrap_or_default())
            .collect::<Vec<_>>();

        // The first parameter is the receiver.
        if is_method && !hir.has_this(function) && !params.is_empty() {
            params.remove(0);
        }

        let args = node
            .children()
            .filter(|n| n.kind() == SyntaxKind::ARG_LIST)
            .flat_map(|n| n.children())
            .filter(|n| n.kind() == SyntaxKind::EXPR)
            .collect::<Vec<_>>();

        // It is still being written, or there is a variable number of arguments.
        if params.len() != args.len() {
            return;
        }

        let function_name = hir[function].name(hir).unwrap_or_default();
        let is_only = params.len() == 1;

        for (name, arg) in params.into_iter().zip(args) {
            if name.trim_start_matches('_').is_empty()
                // For example `value` in `set_value(1)`.
                || (is_only && is_similar(function_name, name))
                || is_obvious(&arg, name)
            {
                continue;
            }

            if let Some(token) = significant_tokens(&arg).next() {
                self.add(
                    token.text_range().start(),
                    InlayHint {
                        padding_right: Some(true),
                        ..hint(format!("{name}:"), InlayHintKind::PARAMETER)
                    },
                );
            }
        }
    }

    /// The type at the end of the line in chains such as
    ///
    /// ```rhai
    /// foo()
    ///   .bar()
    ///   .baz()
    /// ```
    fn chained_call(&mut self, binary: &SyntaxNode, expressions: &HashMap<TextRange, Symbol>) {
        let is_access = binary
            .children_with_tokens()
            .any(|t| matches!(t.kind(), SyntaxKind::PUNCT_DOT | SyntaxKind::OP_NULL_ACCESS));

        let mut lhs = match binary.first_child() {
            Some(lhs) if is_access => lhs,
            _ => return,
        };
        let line_end = trailing_whitespace(&lhs).any(|t| t.text().contains('\n'));

        while lhs.kind() == SyntaxKind::EXPR {
            lhs = match lhs.first_child() {
                Some(child) => child,
                None => return,
            };
        }

        if !line_end {
            return;
        }

        if let (Some(&symbol), Some(token)) = (expressions.get(&lhs.text_range()), last_token(&lhs))
        {
            self.type_hint(token.text_range().end(), " ", self.hir[symbol].ty);
        }
    }

    /// Types that are not known are not useful.
    fn type_hint(&mut self, offset: TextSize, prefix: &str, ty: Type) {
        let kind = &self.hir[ty].kind;

        if kind.is_unknown() || kind.is_never() {
            return;
        }

        let text = ty.fmt(self.hir).to_string();
        let mut label = prefix.trim_start().to_string();
        let is_long = text.chars().count() > MAX_LENGTH;

        if is_long {
            label.extend(text.chars().take(MAX_LENGTH - 1));
            label.push('…');
        } else {
            label.push_str(&text);
        }

        self.add(
            offset,
            InlayHint {
                padding_left: prefix.starts_with(' ').then_some(true),
                tooltip: is_long.then(|| InlayHintTooltip::String(text)),
                ..hint(label, InlayHintKind::TYPE)
            },
        );
    }

    fn add(&mut self, offset: TextSize, mut hint: InlayHint) {
        if !self.range.contains_inclusive(offset) {
            return;
        }

        if let Some(position) = self.doc.mapper.position(offset) {
            hint.position = position.into_lsp();
            self.hints.push((offset, hint));
        }
    }
}

/// The position is set later.
fn hint(label: String, kind: InlayHintKind) -> InlayHint {
    InlayHint {
        position: lsp_types::Position::default(),
        label: label.into(),
        kind: Some(kind),
        text_edits: None,
        tooltip: None,
        padding_left: None,
        padding_right: None,
        data: None,
    }
}

/// Whether the argument already says what it is.
fn is_obvious(arg: &SyntaxNode, param: &str) -> bool {
    let is_closure = arg.children().any(|n| n.kind() == SyntaxKind::EXPR_CLOSURE);

    // `foo`, `x.foo`, or `m::foo`, but not `foo + 1`.
    let mut last = None;
    let is_name = significant_tokens(arg).all(|t| {
        let is_part = matches!(
            t.kind(),
            SyntaxKind::IDENT
                | SyntaxKind::PUNCT_DOT
                | SyntaxKind::OP_NULL_ACCESS
                | SyntaxKind::PUNCT_COLON2
        );
        last = Some(t);
        is_part
    });

    is_closure || (is_name && last.map_or(false, |t| is_similar(t.text(), param)))
}

/// Whether the name ends with the name of the parameter, e.g. `new_value` and `value`.
fn is_similar(name: &str, param: &str) -> bool {
    let name = name.trim_matches('_').to_lowercase();
    let param = param.trim_matches('_').to_lowercase();

    name.strip_suffix(param.as_str())
        .map_or(false, |rest| rest.is_empty() || rest.ends_with('_'))
}

fn is_trivia(kind: SyntaxKind) -> bool {
    matches!(
        kind,
        SyntaxKind::WHITESPACE
            | SyntaxKind::COMMENT_LINE
            | SyntaxKind::COMMENT_BLOCK
            | SyntaxKind::COMMENT_LINE_DOC
            | SyntaxKind::COMMENT_BLOCK_DOC
    )
}

fn significant_tokens(node: &SyntaxNode) -> impl Iterator<Item = SyntaxToken> {
    node.descendants_with_tokens()
        .filter_map(SyntaxElement::into_token)
        .filter(|t| !is_trivia(t.kind()))
}

/// Whitespace and comments at the end of the node.
fn trailing_whitespace(node: &SyntaxNode) -> impl Iterator<Item = SyntaxToken> {
    let start = node.text_range().start();

    std::iter::successors(node.last_token(), SyntaxToken::prev_token)
        .take_while(move |t| is_trivia(t.kind()) && t.text_range().start() >= start)
        .filter(|t| t.kind() == SyntaxKind::WHITESPACE)
}

fn last_token(node: &SyntaxNode) -> Option<SyntaxToken> {
    std::iter::successors(node.last_token(), SyntaxToken::prev_token).find(|t| !is_trivia(t.kind()))
}
