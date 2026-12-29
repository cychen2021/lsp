use std::{sync::Arc, time::Duration};

use arc_swap::ArcSwapOption;
use futures::{
    future::{AbortHandle, Abortable},
    Future,
};
use rhai_hir::{
    symbol::{ReferenceTarget, SymbolKind},
    Hir, Symbol,
};

use rhai_common::environment::Environment;

/// Format signatures and definitions of symbols.
pub fn signature_of(hir: &Hir, symbol: Symbol) -> String {
    let sym_data = &hir[symbol];

    match &sym_data.kind {
        SymbolKind::Decl(decl) => {
            format!(
                "{}{}: {}",
                if decl.is_param {
                    ""
                } else if decl.is_const {
                    "const "
                } else {
                    "let "
                },
                decl.name,
                sym_data.ty.fmt(hir)
            )
        }
        SymbolKind::Fn(_) => fn_signature(hir, symbol, false).label,
        _ => {
            format!("{}", sym_data.ty.fmt(hir))
        }
    }
}

pub struct FnSignature {
    pub label: String,
    /// Offsets in UTF-16 code units.
    pub params: Vec<[u32; 2]>,
}

/// Format a function like its definition.
///
/// If it is called as a method, the first parameter is omitted in case it is the receiver.
pub fn fn_signature(hir: &Hir, symbol: Symbol, is_method: bool) -> FnSignature {
    let mut signature = FnSignature {
        label: String::from("fn "),
        params: Vec::new(),
    };
    let label = &mut signature.label;

    let f = match hir[symbol].kind.as_fn() {
        Some(f) => f,
        None => return signature,
    };

    if f.getter {
        label.push_str("get ");
    } else if f.setter {
        label.push_str("set ");
    }

    let mut params = hir.params(symbol).peekable();

    if let Some(ty) = f.this_ty {
        label.push_str(&format!("{}.", ty.fmt(hir)));
    } else if is_method && !hir.has_this(symbol) {
        if let Some((_, ty)) = params.next() {
            if !hir[ty].kind.is_unknown() {
                label.push_str(&format!("{}.", ty.fmt(hir)));
            }
        }
    }

    label.push_str(&f.name);
    label.push('(');

    while let Some((param, ty)) = params.next() {
        let start = utf16_len(label);
        label.push_str(&format!(
            "{}: {}",
            hir[param].name(hir).unwrap_or("_"),
            ty.fmt(hir)
        ));
        signature.params.push([start, utf16_len(label)]);

        if params.peek().is_some() {
            label.push_str(", ");
        }
    }

    let ret = if f.is_def {
        f.ret_ty
    } else {
        hir[hir[symbol].ty]
            .kind
            .as_fn()
            .map_or(hir.builtin_types().unknown, |f| f.ret)
    };

    label.push_str(&format!(") -> {}", ret.fmt(hir)));
    signature
}

#[allow(clippy::cast_possible_truncation)]
fn utf16_len(s: &str) -> u32 {
    s.encode_utf16().count() as u32
}

/// The declarations that the symbol refers to, or the symbol itself if it is one.
///
/// There can be more than one if the type of the receiver of a method is unknown.
pub fn targets_of(hir: &Hir, symbol: Symbol) -> Vec<Symbol> {
    match &hir[symbol].kind {
        SymbolKind::Ref(r) => match r.target {
            Some(ReferenceTarget::Symbol(target)) => vec![target],
            _ => r.candidates.clone(),
        },
        SymbolKind::Fn(_) | SymbolKind::Decl(_) => vec![symbol],
        _ => Vec::new(),
    }
}

pub fn documentation_for(hir: &Hir, symbol: Symbol, signature: bool) -> String {
    if let Some(m) = hir.target_module(symbol) {
        return hir[m].docs.clone();
    }

    let mut documentation = if signature {
        signature_of(hir, symbol).wrap_rhai_markdown()
    } else {
        String::new()
    };

    if let Some(docs) = hir[symbol].docs() {
        if !docs.is_empty() {
            if signature {
                documentation.push('\n');
            }
            documentation.push_str(docs);
        }
    }

    documentation
}

pub trait RhaiStringExt {
    fn wrap_rhai_markdown(&self) -> String;
}

impl<T: AsRef<str>> RhaiStringExt for T {
    fn wrap_rhai_markdown(&self) -> String {
        format!("```rhai\n{}\n```", self.as_ref().trim_end())
    }
}

pub struct Debouncer<E: Environment> {
    duration: Duration,
    handle: ArcSwapOption<AbortHandle>,
    env: E,
}

impl<E: Environment> Debouncer<E> {
    pub fn new(duration: Duration, env: E) -> Self {
        Self {
            duration,
            handle: Default::default(),
            env,
        }
    }

    pub fn spawn(&self, fut: impl Future + 'static) {
        let prev_handle = self.handle.swap(None);

        if let Some(handle) = prev_handle {
            handle.abort();
        }

        let (abort_handle, abort_reg) = AbortHandle::new_pair();

        let duration = self.duration;
        let env = self.env.clone();

        let fut = Abortable::new(
            async move {
                env.sleep(duration).await;
                fut.await;
            },
            abort_reg,
        );

        self.handle.store(Some(Arc::new(abort_handle)));
        self.env.spawn_local(fut);
    }
}
