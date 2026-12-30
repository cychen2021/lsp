use crate::{
    config::{InitConfig, LspConfig},
    standard,
    utils::Debouncer,
    IndexMap,
};
use anyhow::anyhow;
use arc_swap::ArcSwap;
use lsp_async_stub::{
    rpc,
    util::{LspExt, Mapper, Position},
};
use lsp_types::Url;
use once_cell::sync::Lazy;
use rhai_common::{
    config::Config,
    environment::Environment,
    util::{file_url, Normalize},
};
use rhai_hir::{ty::Type, Hir};
use rhai_rowan::{
    parser::{Operator, Parse, Parser},
    util::{is_rhai_def, is_valid_ident},
    TextRange,
};
use std::{
    collections::HashSet,
    sync::{atomic::AtomicBool, Arc},
    time::Duration,
};
use tokio::sync::RwLock as AsyncRwLock;

pub static DEFAULT_WORKSPACE_URL: Lazy<Url> = Lazy::new(|| Url::parse("root:///").unwrap());

pub type World<E> = Arc<WorldState<E>>;

pub struct WorldState<E: Environment> {
    pub(crate) init_config: ArcSwap<InitConfig>,
    /// Whether the client supports `workspace/inlayHint/refresh`.
    pub(crate) can_refresh_inlay_hints: AtomicBool,
    pub(crate) env: E,
    pub(crate) workspaces: AsyncRwLock<Workspaces<E>>,
    pub(crate) all_diagnostics_debouncer: Debouncer<E>,
}

impl<E: Environment> WorldState<E> {
    pub fn new(env: E) -> Self {
        let mut ws = Workspaces(IndexMap::default());

        ws.insert(
            DEFAULT_WORKSPACE_URL.clone(),
            Workspace::new(env.clone(), DEFAULT_WORKSPACE_URL.clone()),
        );

        Self {
            init_config: Default::default(),
            can_refresh_inlay_hints: AtomicBool::new(false),
            all_diagnostics_debouncer: Debouncer::new(Duration::from_secs(1), env.clone()),
            env,
            workspaces: AsyncRwLock::new(ws),
        }
    }
}

#[repr(transparent)]
pub struct Workspaces<E: Environment>(IndexMap<Url, Workspace<E>>);

impl<E: Environment> std::ops::Deref for Workspaces<E> {
    type Target = IndexMap<Url, Workspace<E>>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl<E: Environment> std::ops::DerefMut for Workspaces<E> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

/// Whether the document is in the folder.
fn contains(folder: &Url, document: &Url) -> bool {
    let folder = folder.clone().normalize();
    let document = document.clone().normalize();

    document
        .as_str()
        .strip_prefix(folder.as_str().trim_end_matches('/'))
        .map_or(false, |rest| rest.starts_with('/'))
}

impl<E: Environment> Workspaces<E> {
    #[must_use]
    pub fn get_detached(&self) -> &Workspace<E> {
        self.0.get(&*DEFAULT_WORKSPACE_URL).unwrap()
    }

    #[must_use]
    #[allow(clippy::missing_panics_doc)]
    pub fn by_document(&self, url: &Url) -> &Workspace<E> {
        self.0
            .iter()
            .filter(|(key, _)| contains(key, url))
            .max_by(|(a, _), (b, _)| a.as_str().len().cmp(&b.as_str().len()))
            .map_or_else(
                || {
                    tracing::warn!(document_url = %url, "using detached workspace");
                    self.0.get(&*DEFAULT_WORKSPACE_URL).unwrap()
                },
                |(_, ws)| ws,
            )
    }

    #[allow(clippy::missing_panics_doc)]
    pub fn by_document_mut(&mut self, url: &Url) -> &mut Workspace<E> {
        self.0
            .iter_mut()
            .filter(|(key, _)| contains(key, url) || *key == &*DEFAULT_WORKSPACE_URL)
            .max_by(|(a, _), (b, _)| a.as_str().len().cmp(&b.as_str().len()))
            .map(|(k, ws)| {
                if k == &*DEFAULT_WORKSPACE_URL {
                    tracing::warn!(document_url = %url, "using detached workspace");
                }

                ws
            })
            .unwrap()
    }
}

#[allow(dead_code)]
pub struct Workspace<E: Environment> {
    pub(crate) env: E,
    pub(crate) config: LspConfig,
    pub(crate) rhai_config: Config,
    pub(crate) root: Url,
    /// The keys are normalized, use [`Self::document`] to find a document.
    pub(crate) documents: IndexMap<lsp_types::Url, Document>,
    pub(crate) hir: Hir,
    /// A set of custom operators from definitions,
    /// along with their lhs and rhs types.
    pub(crate) custom_operators: HashSet<(String, Type, Type, (u8, u8))>,
}

impl<E: Environment> Workspace<E> {
    pub(crate) fn new(env: E, root: Url) -> Self {
        tracing::info!(%root, "created workspace");
        Self {
            env,
            root,
            rhai_config: Default::default(),
            config: LspConfig::default(),
            documents: Default::default(),
            hir: Default::default(),
            custom_operators: Default::default(),
        }
    }
}

impl Document {
    /// Whether it is a part of the server, and not a file of the user.
    pub(crate) fn is_standard(&self) -> bool {
        self.uri.scheme() == standard::URL_SCHEME
    }

    /// Positions outside of the document are at the end.
    pub(crate) fn text_range(&self, range: lsp_types::Range) -> TextRange {
        let document = self.parse.clone_syntax().text_range();

        let offset = |position| {
            self.mapper
                .offset(Position::from_lsp(position))
                .map_or(document.end(), |offset| offset.min(document.end()))
        };

        let start = offset(range.start);
        TextRange::new(start, offset(range.end).max(start))
    }
}

impl<E: Environment> Workspace<E> {
    pub(crate) fn document(&self, url: &Url) -> Result<&Document, rpc::Error> {
        self.documents
            .get(&url.clone().normalize())
            .ok_or_else(rpc::Error::invalid_params)
    }

    pub(crate) fn is_detached(&self) -> bool {
        self.root == *DEFAULT_WORKSPACE_URL
    }

    pub(crate) async fn load_rhai_config(&mut self) -> anyhow::Result<()> {
        self.rhai_config = Default::default();

        let root_path = match self.env.url_to_file_path(&self.root) {
            Some(p) => p.normalize(),
            None => return Err(anyhow!("workspace root is not a valid file path")),
        };

        if let Some(config_path) = self.env.discover_rhai_config(&root_path) {
            tracing::info!(path = ?config_path, "found Rhai.toml");
            match self
                .env
                .read_file(&config_path.normalize())
                .await
                .and_then(|v| toml::from_slice(&v).map_err(Into::into))
            {
                Ok(c) => self.rhai_config = c,
                Err(error) => {
                    tracing::error!(%error, "failed to read configuration");
                }
            }
        } else {
            tracing::debug!("no config file found");
        }

        self.rhai_config.prepare(&self.env, &root_path)
    }

    pub(crate) async fn load_all_files(&mut self) {
        let includes = self.rhai_config.source.include.as_deref().unwrap_or(&[]);

        let mut paths = Vec::new();

        for include_pattern in includes {
            let pattern_paths = match self.env.glob_files(include_pattern) {
                Ok(paths) => paths.normalize(),
                Err(error) => {
                    tracing::error!(%error, "failed to load files");
                    continue;
                }
            };

            paths.extend(pattern_paths);
        }

        paths.sort();
        paths.dedup();

        let all = paths.len();

        if let Some(rule) = &self.rhai_config.source.file_rule {
            paths.retain(|p| rule.is_match(p));
        }

        let excluded = all - paths.len();

        tracing::info!(count = all, excluded, "found files");

        for path in paths {
            if self.env.is_dir(&path) {
                continue;
            }
            tracing::debug!(?path, "found file");

            let document_url = match file_url(&path) {
                Some(url) => url,
                None => {
                    tracing::error!(?path, "invalid file path");
                    continue;
                }
            };

            // It might have unsaved changes.
            if self.document(&document_url).map_or(false, |d| d.is_open) {
                continue;
            }

            let source = match self.env.read_file(&path).await {
                Ok(src) => src,
                Err(error) => {
                    tracing::error!(%error, "failed to read file");
                    continue;
                }
            };

            let source_text = match String::from_utf8(source) {
                Ok(s) => s,
                Err(error) => {
                    tracing::error!(%error, "given source is not valid UTF-8");
                    continue;
                }
            };

            self.add_document(document_url, &source_text);
        }
        self.resolve();
    }

    /// This has to be called after all changes of documents or the configuration.
    pub(crate) fn resolve(&mut self) {
        self.update_standard_library();
        self.hir.resolve_all();
    }

    /// Add the definitions of the standard library that are part of the server,
    /// or remove them if they are not needed.
    fn update_standard_library(&mut self) {
        let has_definitions = self.hir.symbols().any(|(_, data)| {
            data.kind
                .as_fn()
                .map_or(false, |f| f.is_def && f.name == standard::MARKER_FUNCTION)
                && data
                    .source
                    .source
                    .map_or(false, |s| self.hir[s].url.scheme() != standard::URL_SCHEME)
        });
        let enabled = self.config.standard_library && !has_definitions;

        if enabled == self.has_standard_library() {
            return;
        }

        for doc in &*standard::DOCUMENTS {
            if enabled {
                self.hir.add_source(&doc.uri, &doc.parse.clone_syntax());
                self.documents.insert(doc.uri.clone(), doc.clone());
            } else {
                if let Some(source) = self.hir.source_by_url(&doc.uri) {
                    self.hir.remove_source(source);
                }
                self.documents.remove(&doc.uri);
            }
        }

        self.check_operators();
    }

    pub(crate) fn has_standard_library(&self) -> bool {
        self.documents.contains_key(&standard::DOCUMENTS[0].uri)
    }

    pub fn add_document(&mut self, url: Url, text: &str) {
        let is_def = is_rhai_def(text);

        let parse = if is_rhai_def(text) {
            Parser::new(text)
                .with_operators(self.custom_operators.iter().filter_map(|(name, .., bp)| {
                    if is_valid_ident(name) {
                        Some((name.clone(), Operator { binding_power: *bp }))
                    } else {
                        None
                    }
                }))
                .parse_def()
        } else {
            Parser::new(text)
                .with_operators(self.custom_operators.iter().filter_map(|(name, .., bp)| {
                    if is_valid_ident(name) {
                        Some((name.clone(), Operator { binding_power: *bp }))
                    } else {
                        None
                    }
                }))
                .parse_script()
        };

        let mapper = Mapper::new_utf16(text, false);

        let normalized_url = url.clone().normalize();

        self.hir.add_source(&normalized_url, &parse.clone_syntax());

        let is_open = self
            .documents
            .get(&normalized_url)
            .map_or(false, |d| d.is_open);

        self.documents.insert(
            normalized_url,
            Document {
                uri: url,
                is_open,
                parse,
                mapper,
                is_def,
            },
        );

        if is_def {
            self.check_operators();
        }
    }

    pub fn remove_document(&mut self, uri: &Url) {
        if let Some(src) = self.hir.source_by_url(&uri.clone().normalize()) {
            self.hir.remove_source(src);
        }

        if let Some(doc) = self.documents.remove(&uri.clone().normalize()) {
            if doc.is_def {
                self.check_operators();
            }
        }
    }

    pub(crate) fn set_open(&mut self, uri: &Url, is_open: bool) {
        if let Some(doc) = self.documents.get_mut(&uri.clone().normalize()) {
            doc.is_open = is_open;
        }
    }

    /// Reparses scripts if the list of defined operators change.
    pub(crate) fn check_operators(&mut self) {
        let new_operators = self
            .hir
            .operators()
            .filter_map(|op| {
                let rhs_ty = op.rhs_ty?;
                Some((op.name.clone(), op.lhs_ty, rhs_ty, op.binding_powers))
            })
            .collect::<HashSet<_>>();

        if new_operators == self.custom_operators {
            return;
        }

        self.custom_operators = new_operators;

        let mut docs_to_reparse = Vec::new();
        self.documents.retain(|uri, doc| {
            if !doc.is_def {
                // Remove the source from the HIR.
                if let Some(src) = self.hir.source_by_url(&uri.clone().normalize()) {
                    self.hir.remove_source(src);
                }

                docs_to_reparse.push((doc.uri.clone(), doc.is_open, doc.parse.green.to_string()));
            }

            doc.is_def
        });

        for (uri, is_open, text) in docs_to_reparse {
            self.add_document(uri.clone(), &text);
            self.set_open(&uri, is_open);
        }
    }
}

#[derive(Debug, Clone)]
pub struct Document {
    /// The URI that the client uses.
    pub(crate) uri: Url,
    /// The content is managed by the client, files on the disk must be ignored.
    pub(crate) is_open: bool,
    pub(crate) parse: Parse,
    pub(crate) mapper: Mapper,
    pub(crate) is_def: bool,
}
