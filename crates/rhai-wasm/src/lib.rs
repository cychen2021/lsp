use environment::WasmEnvironment;
use rhai_common::log::setup_stderr_logging;
use serde::{de::DeserializeOwned, de::Error, Serialize};
use wasm_bindgen::prelude::*;

mod environment;
mod lsp;

/// Convert values the same way as if they were sent as JSON.
fn from_js<T: DeserializeOwned>(value: &JsValue) -> Result<T, serde_json::Error> {
    let json = js_sys::JSON::stringify(value)
        .ok()
        .and_then(|s| s.as_string())
        .ok_or_else(|| serde_json::Error::custom("not a valid JSON value"))?;

    serde_json::from_str(&json)
}

fn to_js<T: Serialize>(value: &T) -> Result<JsValue, serde_json::Error> {
    let json = serde_json::to_string(value)?;
    js_sys::JSON::parse(&json).map_err(|_| serde_json::Error::custom("invalid JSON"))
}

#[wasm_bindgen]
pub fn initialize() {
    console_error_panic_hook::set_once();
}

#[wasm_bindgen]
pub fn create_lsp(env: JsValue, lsp_interface: JsValue) -> lsp::RhaiWasmLsp {
    let env = WasmEnvironment::from(env);
    setup_stderr_logging(env.clone(), false, false, None);

    lsp::RhaiWasmLsp {
        server: rhai_lsp::create_server(),
        world: rhai_lsp::create_world(env),
        lsp_interface: lsp::WasmLspInterface::from(lsp_interface),
    }
}
