use figment::{providers::Serialized, Figment};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InitConfig {
    pub cache_path: Option<PathBuf>,
    #[serde(default = "default_configuration_section")]
    pub configuration_section: String,
    /// The client can open files with the scheme `rhai-standard`,
    /// it has to request the content with `rhai/standardDefinitions`.
    #[serde(default)]
    pub standard_definitions: bool,
}

impl Default for InitConfig {
    fn default() -> Self {
        Self {
            cache_path: Default::default(),
            configuration_section: default_configuration_section(),
            standard_definitions: false,
        }
    }
}

fn default_configuration_section() -> String {
    String::from("rhai")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LspConfig {
    /// Use the definitions of the standard library that are part of the server.
    pub standard_library: bool,
    pub syntax: SyntaxConfig,
    pub inlay_hints: InlayHintsConfig,
    pub debug: DebugConfig,
}

impl Default for LspConfig {
    fn default() -> Self {
        Self {
            standard_library: true,
            syntax: SyntaxConfig::default(),
            inlay_hints: InlayHintsConfig::default(),
            debug: DebugConfig::default(),
        }
    }
}

impl LspConfig {
    pub fn update_from_json(&mut self, json: &Value) -> Result<(), anyhow::Error> {
        *self = Figment::new()
            .merge(Serialized::defaults(&self))
            .merge(Serialized::defaults(json))
            .extract()?;
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyntaxConfig {
    pub semantic_tokens: bool,
}

impl Default for SyntaxConfig {
    fn default() -> Self {
        Self {
            semantic_tokens: true,
        }
    }
}

#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InlayHintsConfig {
    pub variable_types: bool,
    pub closure_parameter_types: bool,
    pub return_types: bool,
    pub parameter_names: bool,
    pub chained_calls: bool,
}

impl Default for InlayHintsConfig {
    fn default() -> Self {
        Self {
            variable_types: true,
            closure_parameter_types: true,
            return_types: true,
            parameter_names: false,
            chained_calls: false,
        }
    }
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DebugConfig {
    pub hir: DebugHirConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DebugHirConfig {
    pub full: bool,
}

impl Default for DebugHirConfig {
    fn default() -> Self {
        Self { full: true }
    }
}
