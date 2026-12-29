use crate::{
    diagnostics::{clear_diagnostics, publish_all_diagnostics},
    world::World,
};
use lsp_async_stub::{Context, Params};
use lsp_types::{DidChangeWatchedFilesParams, FileChangeType};
use rhai_common::environment::Environment;

use super::load_document;

pub(crate) async fn watched_file_change<E: Environment>(
    context: Context<World<E>>,
    params: Params<DidChangeWatchedFilesParams>,
) {
    let params = match params.optional() {
        Some(p) => p,
        None => return,
    };

    for change in params.changes {
        let uri = change.uri;

        let mut workspaces = context.workspaces.write().await;

        let ws = workspaces.by_document_mut(&uri);

        if ws.document(&uri).map_or(false, |doc| doc.is_open) {
            continue;
        }

        match change.typ {
            FileChangeType::CREATED | FileChangeType::CHANGED => {
                drop(workspaces);
                load_document(&context, uri).await;
            }
            FileChangeType::DELETED => {
                ws.remove_document(&uri);
                ws.hir.resolve_all();
                drop(workspaces);
                clear_diagnostics(context.clone(), uri).await;
            }
            _ => {
                tracing::warn!(change_type = ?change.typ, "unknown file event");
            }
        }
    }

    context
        .clone()
        .all_diagnostics_debouncer
        .spawn(publish_all_diagnostics(context));
}
