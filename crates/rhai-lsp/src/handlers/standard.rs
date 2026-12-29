use crate::{
    lsp_ext::request::{StandardDefinitionsParams, StandardDefinitionsResult},
    standard,
    world::World,
};
use lsp_async_stub::{rpc, Context, Params};
use rhai_common::environment::Environment;

/// The content of a file that is part of the server.
pub(crate) async fn standard_definitions<E: Environment>(
    _context: Context<World<E>>,
    params: Params<StandardDefinitionsParams>,
) -> Result<Option<StandardDefinitionsResult>, rpc::Error> {
    let p = params.required()?;

    Ok(standard::text(&p.uri).map(|text| StandardDefinitionsResult { text: text.into() }))
}
