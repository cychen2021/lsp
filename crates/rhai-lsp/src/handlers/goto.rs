use crate::{utils::targets_of, world::World};
use rhai_common::{environment::Environment, util::Normalize};

use lsp_async_stub::{rpc, util::LspExt, Context, Params};
use lsp_types::{
    request::{GotoDeclarationParams, GotoDeclarationResponse},
    GotoDefinitionParams, GotoDefinitionResponse, LocationLink, Position, Url,
};

#[tracing::instrument(skip_all)]
pub(crate) async fn goto_declaration<E: Environment>(
    context: Context<World<E>>,
    params: Params<GotoDeclarationParams>,
) -> Result<Option<GotoDeclarationResponse>, rpc::Error> {
    let p = params.required()?;

    let uri = p.text_document_position_params.text_document.uri;
    let pos = p.text_document_position_params.position;

    goto_target(context, uri, pos)
        .await
        .map(|result| result.map(GotoDeclarationResponse::Link))
}

// Technically the same, as goto_declaration, but a different function for consistency.
pub(crate) async fn goto_definition<E: Environment>(
    context: Context<World<E>>,
    params: Params<GotoDefinitionParams>,
) -> Result<Option<GotoDefinitionResponse>, rpc::Error> {
    let p = params.required()?;

    let uri = p.text_document_position_params.text_document.uri;
    let pos = p.text_document_position_params.position;

    goto_target(context, uri, pos)
        .await
        .map(|result| result.map(GotoDefinitionResponse::Link))
}

async fn goto_target<E: Environment>(
    context: Context<World<E>>,
    uri: Url,
    pos: Position,
) -> Result<Option<Vec<LocationLink>>, rpc::Error> {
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

    let symbol = match ws.hir.symbol_selection_at(source, offset, true) {
        Some(s) => s,
        None => return Ok(None),
    };

    let origin_selection_range = ws.hir[symbol]
        .selection_or_text_range()
        .and_then(|range| doc.mapper.range(range).map(LspExt::into_lsp));

    let can_open_standard = context.init_config.load().standard_definitions;

    let links = targets_of(&ws.hir, symbol)
        .into_iter()
        .filter_map(|target| {
            let target_data = &ws.hir[target];
            let target_document = ws.document(&ws.hir[target_data.source.source?].url).ok()?;

            if target_document.is_standard() && !can_open_standard {
                return None;
            }

            let target_range = target_document
                .mapper
                .range(target_data.text_range()?)?
                .into_lsp();

            let target_selection_range = target_data
                .selection_range()
                .and_then(|range| target_document.mapper.range(range).map(LspExt::into_lsp))
                .unwrap_or(target_range);

            Some(LocationLink {
                origin_selection_range,
                target_uri: target_document.uri.clone(),
                target_range,
                target_selection_range,
            })
        })
        .collect::<Vec<_>>();

    Ok((!links.is_empty()).then_some(links))
}
