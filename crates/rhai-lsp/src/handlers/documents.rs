use crate::{
    diagnostics::{publish_all_diagnostics, publish_diagnostics},
    world::World,
};
use lsp_async_stub::{Context, Params};
use lsp_types::{
    DidChangeTextDocumentParams, DidCloseTextDocumentParams, DidOpenTextDocumentParams,
    DidSaveTextDocumentParams, Url,
};
use rhai_common::environment::Environment;

#[tracing::instrument(skip_all)]
pub(crate) async fn document_open<E: Environment>(
    context: Context<World<E>>,
    params: Params<DidOpenTextDocumentParams>,
) {
    let p = match params.optional() {
        None => return,
        Some(p) => p,
    };

    update_document(
        context.clone(),
        p.text_document.uri.clone(),
        &p.text_document.text,
    )
    .await;
    set_open(&context, &p.text_document.uri, true).await;
    publish_diagnostics(context.clone(), p.text_document.uri).await;

    context
        .clone()
        .all_diagnostics_debouncer
        .spawn(publish_all_diagnostics(context));
}

#[tracing::instrument(skip_all)]
pub(crate) async fn document_change<E: Environment>(
    context: Context<World<E>>,
    params: Params<DidChangeTextDocumentParams>,
) {
    let mut p = match params.optional() {
        None => return,
        Some(p) => p,
    };

    // We expect one full change
    let change = match p.content_changes.pop() {
        None => return,
        Some(c) => c,
    };

    update_document(context.clone(), p.text_document.uri.clone(), &change.text).await;
    publish_diagnostics(context.clone(), p.text_document.uri).await;

    context
        .clone()
        .all_diagnostics_debouncer
        .spawn(publish_all_diagnostics(context));
}

#[tracing::instrument(skip_all)]
pub(crate) async fn document_save<E: Environment>(
    _context: Context<World<E>>,
    _params: Params<DidSaveTextDocumentParams>,
) {
    // stub to silence warnings
}

#[tracing::instrument(skip_all)]
pub(crate) async fn document_close<E: Environment>(
    context: Context<World<E>>,
    params: Params<DidCloseTextDocumentParams>,
) {
    let uri = match params.optional() {
        None => return,
        Some(p) => p.text_document.uri,
    };

    set_open(&context, &uri, false).await;

    // We track it until it is deleted, but unsaved changes are gone.
    if load_document(&context, uri).await {
        context
            .clone()
            .all_diagnostics_debouncer
            .spawn(publish_all_diagnostics(context));
    }
}

/// Load a document from the disk, it returns `false` if it failed.
pub(crate) async fn load_document<E: Environment>(context: &Context<World<E>>, uri: Url) -> bool {
    // This can be anything, e.g. an unsaved file.
    let path = match context.env.url_to_file_path(&uri) {
        Some(p) if uri.scheme() == "file" => p,
        _ => return false,
    };

    let content = match context.env.read_file(&path).await {
        Ok(c) => c,
        Err(error) => {
            tracing::error!(%error, "failed to read file");
            return false;
        }
    };

    match String::from_utf8(content) {
        Ok(source) => {
            let mut workspaces = context.workspaces.write().await;
            let ws = workspaces.by_document_mut(&uri);

            // It was opened again in the meantime.
            if ws.document(&uri).map_or(false, |doc| doc.is_open) {
                return false;
            }

            ws.add_document(uri, &source);
            ws.hir.resolve_all();
            true
        }
        Err(error) => {
            tracing::error!(url = %uri, %error, "source is not valid UTF-8");
            false
        }
    }
}

async fn set_open<E: Environment>(context: &Context<World<E>>, uri: &Url, is_open: bool) {
    let mut workspaces = context.workspaces.write().await;
    workspaces.by_document_mut(uri).set_open(uri, is_open);
}

#[tracing::instrument(skip_all)]
pub(crate) async fn update_document<E: Environment>(ctx: Context<World<E>>, uri: Url, text: &str) {
    let mut ws = ctx.workspaces.write().await;
    let ws = ws.by_document_mut(&uri);
    ws.add_document(uri, text);
    ws.hir.resolve_all();
}
