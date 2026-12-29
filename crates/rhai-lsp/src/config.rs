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
    pub debug: DebugConfig,
}

impl Default for LspConfig {
    fn default() -> Self {
        Self {
            standard_library: true,
            syntax: SyntaxConfig::default(),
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
