use crate::{
    utils::{documentation_for, signature_of, targets_of, RhaiStringExt},
    world::World,
};
use itertools::Itertools;
use lsp_async_stub::{rpc, util::LspExt, Context, Params};
use lsp_types::{Hover, HoverContents, HoverParams, MarkupContent, MarkupKind};
use rhai_common::{environment::Environment, util::Normalize};
use rhai_hir::{symbol::SymbolKind, Hir, Symbol};
use rhai_rowan::{query::Query, TextSize};

/// The amount of possible functions to show.
const MAX_SIGNATURES: usize = 10;

pub(crate) async fn hover<E: Environment>(
    context: Context<World<E>>,
    params: Params<HoverParams>,
) -> Result<Option<Hover>, rpc::Error> {
    let p = params.required()?;

    let uri = p.text_document_position_params.text_document.uri;
    let pos = p.text_document_position_params.position;

    let workspaces = context.workspaces.read().await;
    let ws = workspaces.by_document(&uri);

    let doc = ws.document(&uri)?;

    let offset = match doc
        .mapper
        .offset(lsp_async_stub::util::Position::from_lsp(pos))
    {
        Some(p) => p,
        None => return Ok(None),
    };

    let source = match ws.hir.source_of(&uri.clone().normalize()) {
        Some(s) => s,
        None => return Ok(None),
    };

    let syntax = doc.parse.clone_syntax();

    // The character after the cursor is the one that is hovered.
    let query = Query::at(&syntax, offset + TextSize::from(1));

    if let Some(ident) = query.binary_op_ident() {
        if let Some(op) = ws.hir.operator_by_name(ident.text()) {
            return Ok(Some(Hover {
                contents: HoverContents::Markup(MarkupContent {
                    kind: MarkupKind::Markdown,
                    value: op.docs.clone(),
                }),
                range: doc.mapper.range(ident.text_range()).map(LspExt::into_lsp),
            }));
        }
    }

    let symbol = match ws.hir.symbol_selection_at(source, offset, false) {
        Some(s) => s,
        None => return Ok(None),
    };

    let value = match hover_text(&ws.hir, symbol) {
        Some(t) => t,
        None => return Ok(None),
    };

    Ok(Some(Hover {
        contents: HoverContents::Markup(MarkupContent {
            kind: MarkupKind::Markdown,
            value,
        }),
        range: ws.hir[symbol]
            .selection_or_text_range()
            .and_then(|range| doc.mapper.range(range).map(LspExt::into_lsp)),
    }))
}

fn hover_text(hir: &Hir, symbol: Symbol) -> Option<String> {
    let data = &hir[symbol];
    let targets = targets_of(hir, symbol);

    match targets.as_slice() {
        [target] => Some(documentation_for(hir, *target, true)),
        [] => match &data.kind {
            // Fields of object maps and `this`.
            SymbolKind::Ref(r) if !hir[data.ty].kind.is_unknown() && r.target.is_none() => {
                Some(format!("{}: {}", r.name, data.ty.fmt(hir)).wrap_rhai_markdown())
            }
            _ => None,
        },
        // We do not know which one it is.
        targets => {
            let mut signatures = targets
                .iter()
                .map(|&t| signature_of(hir, t))
                .unique()
                .collect::<Vec<_>>();

            let count = signatures.len();
            signatures.truncate(MAX_SIGNATURES);

            let mut text = signatures.join("\n").wrap_rhai_markdown();
            if count > MAX_SIGNATURES {
                text += &format!("\n{} more", count - MAX_SIGNATURES);
            }
            Some(text)
        }
    }
}
