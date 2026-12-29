use crate::{
    utils::targets_of,
    world::{Document, Workspace, World},
};
use lsp_async_stub::{rpc, util::LspExt, Context, Params};
use lsp_types::{Location, ReferenceParams};
use rhai_common::{environment::Environment, util::Normalize};
use rhai_hir::Symbol;

#[tracing::instrument(skip_all)]
pub(crate) async fn references<E: Environment>(
    context: Context<World<E>>,
    params: Params<ReferenceParams>,
) -> Result<Option<Vec<Location>>, rpc::Error> {
    let p = params.required()?;

    let uri = p.text_document_position.text_document.uri;
    let pos = p.text_document_position.position;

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

    let source = match ws.hir.source_of(&uri.normalize()) {
        Some(s) => s,
        None => return Ok(None),
    };

    let symbol = match ws.hir.symbol_selection_at(source, offset, true) {
        Some(s) => s,
        None => return Ok(None),
    };

    let can_open_standard = context.init_config.load().standard_definitions;
    let mut locations = Vec::new();

    for target in targets_of(&ws.hir, symbol) {
        let is_standard = ws.hir[target]
            .source
            .source
            .and_then(|s| ws.document(&ws.hir[s].url).ok())
            .map_or(false, Document::is_standard);

        let include_declaration =
            p.context.include_declaration && (can_open_standard || !is_standard);

        collect_references(ws, target, include_declaration, &mut locations);
    }

    Ok(Some(locations))
}

pub(crate) fn collect_references<E: Environment>(
    w: &Workspace<E>,
    target_symbol: Symbol,
    include_declaration: bool,
    locations: &mut Vec<Location>,
) {
    let target_data = &w.hir[target_symbol];

    let references = match &target_data.kind {
        rhai_hir::symbol::SymbolKind::Fn(f) => &f.references,
        rhai_hir::symbol::SymbolKind::Decl(d) => &d.references,
        _ => return,
    };

    locations.extend(
        references
            .iter()
            .filter_map(|&reference| {
                let reference_data = &w.hir[reference];

                let reference_source = match reference_data.source.source {
                    Some(s) => s,
                    None => return None,
                };

                let reference_source_data = &w.hir[reference_source];

                let target_document = match w.document(&reference_source_data.url) {
                    Ok(d) => d,
                    Err(_) => return None,
                };

                reference_data
                    .selection_or_text_range()
                    .and_then(|range| target_document.mapper.range(range).map(LspExt::into_lsp))
                    .map(|range| (target_document.uri.clone(), range))
            })
            .map(|(url, range)| Location { uri: url, range }),
    );

    if include_declaration {
        let target_data = &w.hir[target_symbol];

        let target_source = match target_data.source.source {
            Some(s) => s,
            None => return,
        };

        let target_source_data = &w.hir[target_source];

        let target_document = match w.document(&target_source_data.url) {
            Ok(d) => d,
            Err(_) => return,
        };

        if let Some(range) = target_data
            .selection_or_text_range()
            .and_then(|range| target_document.mapper.range(range).map(LspExt::into_lsp))
        {
            locations.push(Location {
                uri: target_document.uri.clone(),
                range,
            });
        }
    }
}
