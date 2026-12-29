use crate::{
    utils::{documentation_for, fn_signature, signature_of},
    world::{Document, Workspace, World},
    IndexMap,
};
use itertools::Itertools;
use lsp_async_stub::{
    rpc,
    util::{LspExt, Position},
    Context, Params,
};
use lsp_types::{
    Command, CompletionItem, CompletionItemKind, CompletionParams, CompletionResponse,
    CompletionTextEdit, Documentation, InsertTextFormat, MarkupContent, MarkupKind, TextEdit,
};
use rhai_common::{environment::Environment, util::Normalize};
use rhai_hir::{
    source::Source,
    symbol::{ReferenceTarget, SymbolKind, VirtualSymbol},
    ty::Type,
    Hir, Symbol, TypeKind, TypeMatch,
};
use rhai_rowan::{
    query::Query,
    syntax::{SyntaxKind, SyntaxNode, SyntaxToken},
    util::is_valid_ident,
    TextSize,
};

#[tracing::instrument(skip_all)]
pub(crate) async fn completion<E: Environment>(
    context: Context<World<E>>,
    params: Params<CompletionParams>,
) -> Result<Option<CompletionResponse>, rpc::Error> {
    let p = params.required()?;

    let uri = p.text_document_position.text_document.uri;
    let pos = p.text_document_position.position;

    let workspaces = context.workspaces.read().await;
    let ws = workspaces.by_document(&uri);

    let doc = ws.document(&uri)?;

    let syntax = doc.parse.clone().into_syntax();

    let offset = match doc.mapper.offset(Position::from_lsp(pos)) {
        Some(p) => p,
        None => return Ok(None),
    };

    let source = match ws.hir.source_of(&uri.clone().normalize()) {
        Some(s) => s,
        None => return Ok(None),
    };

    let query = Query::at(&syntax, offset);

    if query.is_in_comment() {
        return Ok(None);
    }

    if let Some(access) = FieldAccess::at(&syntax, offset) {
        Ok(Some(CompletionResponse::Array(
            access.complete(ws, doc, source, offset),
        )))
    } else if query.is_path() {
        let modules = ws
            .hir
            .visible_symbols_from_offset(source, offset, false)
            .filter_map(|symbol| {
                ws.hir[symbol]
                    .kind
                    .as_import()
                    .and_then(|d| d.alias)
                    .or_else(|| {
                        if ws.hir[symbol]
                            .kind
                            .as_virtual()
                            .map_or(false, VirtualSymbol::is_module)
                        {
                            Some(symbol)
                        } else {
                            None
                        }
                    })
            });

        let idx = query.path_segment_index();

        if idx == 0 {
            return Ok(Some(CompletionResponse::Array(
                modules
                    .filter_map(|symbol| reference_completion(&ws.hir, true, symbol))
                    .unique_by(|(symbol, _)| ws.hir.unique_symbol_name(symbol))
                    .map(|(_, c)| c)
                    .collect(),
            )));
        }

        let mut symbols = modules.collect::<Vec<_>>();

        for (i, segment) in query.path().unwrap().segments().enumerate() {
            let module_name = segment.text();

            let module_symbol = symbols
                .iter()
                .find(|&&symbol| ws.hir[symbol].name(&ws.hir) == Some(module_name));

            let module_symbol = match module_symbol {
                Some(s) => *s,
                None => break,
            };

            match ws.hir.target_module(module_symbol) {
                Some(m) => {
                    symbols = ws
                        .hir
                        .scope_symbols(ws.hir[m].scope)
                        .filter(|s| ws.hir[*s].export)
                        .collect();
                }
                None => break,
            }

            if i == idx {
                break;
            }
        }

        Ok(Some(CompletionResponse::Array(
            symbols
                .into_iter()
                .filter_map(|symbol| reference_completion(&ws.hir, false, symbol))
                .unique_by(|(symbol, _)| ws.hir.unique_symbol_name(symbol))
                .map(|(_, c)| c)
                .collect(),
        )))
    } else if query.can_complete_ref() {
        Ok(Some(CompletionResponse::Array(
            ws.hir
                .visible_symbols_from_offset(source, offset, false)
                .filter_map(|symbol| {
                    // Unwrap aliases from import symbols
                    ws.hir[symbol]
                        .kind
                        .as_import()
                        .and_then(|d| d.alias)
                        .or(Some(symbol))
                })
                .filter_map(|symbol| reference_completion(&ws.hir, false, symbol))
                .unique_by(|(symbol, _)| ws.hir.unique_symbol_name(symbol))
                .map(|(_, c)| c)
                .collect(),
        )))
    } else if query.can_complete_op() {
        Ok(Some(CompletionResponse::Array(
            ws.hir
                .operators()
                .unique_by(|n| n.name.clone())
                .map(|op| {
                    let text_edit = query.binary_op_ident().map(|ident| {
                        CompletionTextEdit::Edit(TextEdit {
                            new_text: format!("{} ", op.name),
                            range: doc.mapper.range(ident.text_range()).unwrap().into_lsp(),
                        })
                    });

                    CompletionItem {
                        label: op.name.clone(),
                        detail: Some(op.signature(&ws.hir)),
                        documentation: Some(Documentation::MarkupContent(MarkupContent {
                            kind: MarkupKind::Markdown,
                            value: op.docs.clone(),
                        })),
                        kind: Some(CompletionItemKind::OPERATOR),
                        insert_text: Some(format!("{} ", &op.name)),
                        command: text_edit.is_none().then(trigger_completion),
                        text_edit,
                        ..CompletionItem::default()
                    }
                })
                .collect(),
        )))
    } else {
        Ok(None)
    }
}

/// `x.` or `x.foo`
struct FieldAccess {
    /// The type of `x` is the left side of this expression.
    binary_expr: Option<SyntaxNode>,
    /// The name if there is already one before the cursor.
    ident: Option<SyntaxToken>,
    /// Whether there is already an argument list.
    has_args: bool,
}

impl FieldAccess {
    fn at(root: &SyntaxNode, offset: TextSize) -> Option<Self> {
        let is_trivia = |t: &SyntaxToken| {
            matches!(
                t.kind(),
                SyntaxKind::WHITESPACE | SyntaxKind::COMMENT_LINE | SyntaxKind::COMMENT_BLOCK
            )
        };

        let mut token = root.token_at_offset(offset).left_biased()?;
        let ident;

        // Keywords can appear while a longer name is typed.
        if token
            .text()
            .starts_with(|c: char| c.is_alphabetic() || c == '_')
        {
            ident = Some(token.clone());
            token = token.prev_token()?;
        } else {
            // The cursor is right before the name.
            ident = token
                .next_token()
                .filter(|t| t.kind() == SyntaxKind::IDENT && t.text_range().start() == offset);
        }

        while is_trivia(&token) {
            token = token.prev_token()?;
        }

        if !matches!(
            token.kind(),
            SyntaxKind::PUNCT_DOT | SyntaxKind::OP_NULL_ACCESS
        ) {
            return None;
        }

        let next = match &ident {
            Some(ident) => ident.next_token(),
            None => root.token_at_offset(offset).right_biased(),
        };

        let has_args = next.map_or(false, |t| t.kind() == SyntaxKind::PUNCT_PAREN_START);

        Some(Self {
            binary_expr: token
                .parent()
                .filter(|p| p.kind() == SyntaxKind::EXPR_BINARY),
            ident,
            has_args,
        })
    }

    fn complete<E: Environment>(
        &self,
        ws: &Workspace<E>,
        doc: &Document,
        source: Source,
        offset: TextSize,
    ) -> Vec<CompletionItem> {
        let hir = &ws.hir;

        let receiver = self
            .binary_expr
            .as_ref()
            .and_then(|expr| {
                hir.symbols().find_map(|(_, data)| match &data.kind {
                    SymbolKind::Binary(b)
                        if data.source.is(source)
                            && data.text_range() == Some(expr.text_range()) =>
                    {
                        b.lhs
                    }
                    _ => None,
                })
            })
            .map_or(hir.builtin_types().unknown, |lhs| hir[lhs].ty);

        let ident_range = self
            .ident
            .as_ref()
            .and_then(|t| doc.mapper.range(t.text_range()))
            .map(LspExt::into_lsp);

        let mut items = Vec::new();

        if let TypeKind::Object(object) = &hir[receiver].kind {
            items.extend(
                object
                    .fields
                    .iter()
                    .filter(|(name, _)| is_valid_ident(name))
                    .map(|(name, ty)| CompletionItem {
                        label: name.clone(),
                        detail: Some(ty.fmt(hir).to_string()),
                        kind: Some(CompletionItemKind::FIELD),
                        sort_text: Some(format!("0{name}")),
                        ..CompletionItem::default()
                    }),
            );
        }

        items.extend(self.complete_methods(hir, source, offset, receiver));

        for item in &mut items {
            let new_text = item
                .insert_text
                .clone()
                .unwrap_or_else(|| item.label.clone());

            item.text_edit =
                ident_range.map(|range| CompletionTextEdit::Edit(TextEdit { range, new_text }));
        }

        items
    }

    fn complete_methods(
        &self,
        hir: &Hir,
        source: Source,
        offset: TextSize,
        receiver: Type,
    ) -> Vec<CompletionItem> {
        // Overloads are shown as one item, the first one is the best match.
        let mut methods = IndexMap::<(&str, bool), Vec<_>>::default();

        for method in hir.methods(source, offset, receiver) {
            if let SymbolKind::Fn(f) = &hir[method.symbol].kind {
                methods
                    .entry((f.name.as_str(), f.getter || f.setter))
                    .or_default()
                    .push((method, f));
            }
        }

        methods
            .into_iter()
            .map(|((name, is_property), overloads)| {
                let (method, f) = overloads
                    .iter()
                    .find(|(_, f)| f.getter)
                    .unwrap_or(&overloads[0]);

                let rank = match method.type_match {
                    TypeMatch::Exact => 1,
                    TypeMatch::Any if f.is_def || f.uses_this => 2,
                    TypeMatch::Unknown => 3,
                    // It can be called, but it does not use the value.
                    TypeMatch::Any => 4,
                };

                let signature = fn_signature(hir, method.symbol, !is_property);
                let has_params = overloads
                    .iter()
                    .any(|(m, _)| !fn_signature(hir, m.symbol, true).params.is_empty());

                let mut detail = signature.label;
                if !is_property && overloads.len() > 1 {
                    detail += &format!(" (+{})", overloads.len() - 1);
                }

                let mut item = CompletionItem {
                    label: name.to_string(),
                    detail: Some(detail),
                    documentation: Some(Documentation::MarkupContent(MarkupContent {
                        kind: MarkupKind::Markdown,
                        value: f.docs.clone(),
                    })),
                    kind: Some(CompletionItemKind::PROPERTY),
                    sort_text: Some(format!("{rank}{name}")),
                    ..CompletionItem::default()
                };

                if !is_property {
                    item.kind = Some(CompletionItemKind::METHOD);

                    if !self.has_args {
                        item.insert_text = Some(if has_params {
                            format!("{name}($0)")
                        } else {
                            format!("{name}()$0")
                        });
                        item.insert_text_format = Some(InsertTextFormat::SNIPPET);
                    }
                }

                item
            })
            .collect()
    }
}

fn reference_completion(
    hir: &Hir,
    ident_only: bool,
    symbol: Symbol,
) -> Option<(Symbol, CompletionItem)> {
    match &hir[symbol].kind {
        // These can only be used as `x.foo`.
        SymbolKind::Fn(f) if !f.is_callable() || f.this_ty.is_some() => None,
        SymbolKind::Fn(f) => Some((
            symbol,
            CompletionItem {
                label: f.name.clone(),
                detail: Some(signature_of(hir, symbol)),
                documentation: Some(Documentation::MarkupContent(MarkupContent {
                    kind: MarkupKind::Markdown,
                    value: documentation_for(hir, symbol, false),
                })),
                kind: Some(CompletionItemKind::FUNCTION),
                insert_text: Some(format!("{}($0)", &f.name)),
                insert_text_format: Some(InsertTextFormat::SNIPPET),
                ..CompletionItem::default()
            },
        )),
        SymbolKind::Decl(d) => Some((
            symbol,
            CompletionItem {
                label: d.name.clone(),
                detail: Some(signature_of(hir, symbol)),
                documentation: Some(Documentation::MarkupContent(MarkupContent {
                    kind: MarkupKind::Markdown,
                    value: documentation_for(hir, symbol, false),
                })),
                kind: Some(if d.is_const {
                    CompletionItemKind::CONSTANT
                } else if d.is_import {
                    CompletionItemKind::MODULE
                } else {
                    CompletionItemKind::VARIABLE
                }),
                insert_text: if let Some(ReferenceTarget::Module(m)) = d.target {
                    if ident_only || hir[hir[m].scope].is_empty() {
                        Some(d.name.clone())
                    } else {
                        Some(format!("{}::", d.name))
                    }
                } else {
                    Some(d.name.clone())
                },
                command: d.is_import.then(trigger_completion),
                ..CompletionItem::default()
            },
        )),
        SymbolKind::Virtual(VirtualSymbol::Module(m)) => Some((
            symbol,
            CompletionItem {
                label: m.name.clone(),
                detail: Some(signature_of(hir, symbol)),
                documentation: Some(Documentation::MarkupContent(MarkupContent {
                    kind: MarkupKind::Markdown,
                    value: documentation_for(hir, symbol, false),
                })),
                kind: Some(CompletionItemKind::MODULE),
                insert_text: if ident_only || hir[hir[m.module].scope].is_empty() {
                    Some(m.name.clone())
                } else {
                    Some(format!("{}::", m.name))
                },
                command: Some(Command {
                    command: "editor.action.triggerSuggest".into(),
                    title: "Suggest".into(),
                    ..Default::default()
                }),
                ..CompletionItem::default()
            },
        )),
        _ => None,
    }
}

fn trigger_completion() -> Command {
    Command {
        command: "editor.action.triggerSuggest".into(),
        title: "Suggest".into(),
        ..Default::default()
    }
}
