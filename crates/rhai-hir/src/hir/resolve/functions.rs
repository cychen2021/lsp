//! Lookup of functions, methods, properties and operators based on types.

use super::types::TypeResolver;
use crate::{
    source::Source,
    symbol::SymbolKind,
    ty::{Type, TypeKind},
    HashSet, Hir, Module, Scope, Symbol,
};
use rhai_rowan::TextSize;

/// How well the type of an argument matches the type of a parameter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TypeMatch {
    /// The types are the same.
    Exact,
    /// The parameter accepts anything.
    Any,
    /// The type of the argument is not known.
    Unknown,
}

/// A function that can be called as `x.foo()`, or an accessor of a property.
#[derive(Debug, Clone, Copy)]
pub struct Method {
    pub symbol: Symbol,
    pub type_match: TypeMatch,
}

/// The function that is called, or all the possible ones if there is not enough information.
#[derive(Debug, Default)]
pub(super) struct Resolved {
    /// The best match, only if it is certain.
    pub target: Option<Symbol>,
    /// All possible functions, the best match is the first.
    pub candidates: Vec<Symbol>,
    pub ty: Option<Type>,
}

impl Hir {
    /// Check whether a value of the type `arg` can be passed to a parameter with the type `param`.
    #[must_use]
    pub fn match_type(&self, param: Type, arg: Type) -> Option<TypeMatch> {
        let param = self.unalias(param);
        let arg = self.unalias(arg);

        if param == arg && !self[arg].kind.is_unknown() {
            return Some(TypeMatch::Exact);
        }

        #[allow(clippy::match_same_arms)]
        match (&self[param].kind, &self[arg].kind) {
            (_, TypeKind::Unknown) => Some(TypeMatch::Unknown),
            (TypeKind::Unknown, _) => Some(TypeMatch::Any),
            (_, TypeKind::Union(types)) => types
                .iter()
                .filter_map(|&ty| self.match_type(param, ty))
                .min(),
            (TypeKind::Union(types), _) => types
                .iter()
                .filter_map(|&ty| self.match_type(ty, arg))
                .min(),
            (TypeKind::Array(p), TypeKind::Array(a)) => {
                self.match_type(p.items, a.items).map(|m| match m {
                    TypeMatch::Any => TypeMatch::Exact,
                    m => m,
                })
            }
            (TypeKind::Object(p), TypeKind::Object(a)) => Some(
                if p.fields.iter().all(|(name, ty)| {
                    a.fields
                        .get(name)
                        .map_or(false, |a| self.match_type(*ty, *a).is_some())
                }) {
                    TypeMatch::Exact
                } else {
                    TypeMatch::Unknown
                },
            ),
            (TypeKind::Primitive(name), TypeKind::Fn(_)) if name == "Fn" => Some(TypeMatch::Exact),
            (TypeKind::Fn(_), TypeKind::Primitive(name)) if name == "Fn" => {
                Some(TypeMatch::Unknown)
            }
            (
                TypeKind::Primitive(p) | TypeKind::Unresolved(p),
                TypeKind::Primitive(a) | TypeKind::Unresolved(a),
            ) => (p == a).then_some(TypeMatch::Exact),
            _ => param.is(self, arg, true).then_some(TypeMatch::Exact),
        }
    }

    pub(crate) fn unalias(&self, mut ty: Type) -> Type {
        // Aliases might be recursive.
        for _ in 0..16 {
            match &self[ty].kind {
                TypeKind::Alias(_, target) => ty = *target,
                _ => return ty,
            }
        }

        self.builtin_types.unknown
    }

    /// Whether the function is defined in a script, then `x` is `this` in `x.foo()`.
    ///
    /// Otherwise `x` is the first parameter.
    #[must_use]
    pub fn has_this(&self, function: Symbol) -> bool {
        self[function].kind.as_fn().map_or(false, |f| !f.is_def)
    }

    /// The symbols and types of the parameters.
    pub fn params(&self, function: Symbol) -> impl Iterator<Item = (Symbol, Type)> + '_ {
        self[function]
            .kind
            .as_fn()
            .into_iter()
            .flat_map(|f| self[f.scope].symbols.iter().copied())
            .take_while(|&s| self[s].is_param())
            .map(|s| {
                let decl_ty = self[s].kind.as_decl().and_then(|d| d.ty_decl);
                (s, decl_ty.unwrap_or(self[s].ty))
            })
    }

    /// The type of `x` in `x.foo()`.
    fn receiver_type(&self, function: Symbol) -> Option<Type> {
        if self.has_this(function) {
            let f = self[function].kind.as_fn()?;
            Some(f.this_ty.unwrap_or(self.builtin_types.unknown))
        } else {
            self.params(function).next().map(|(_, ty)| ty)
        }
    }

    /// Whether the function can be a method of the given type.
    #[must_use]
    pub fn match_receiver(&self, function: Symbol, receiver: Type) -> Option<TypeMatch> {
        self.match_type(self.receiver_type(function)?, receiver)
    }

    /// All the methods and properties of a type, the best matches are the first.
    ///
    /// If the type is unknown, everything is returned.
    #[must_use]
    pub fn methods(&self, source: Source, offset: TextSize, receiver: Type) -> Vec<Method> {
        let imported = self
            .imported_scopes(
                source,
                self.visible_symbols_from_offset(source, offset, false),
            )
            .into_iter()
            .flat_map(|scope| self.scope_symbols(scope))
            .filter(|&s| self.is_imported_method(s));

        let mut methods = self
            .method_scopes(source)
            .flat_map(|scope| self.scope_symbols(scope))
            .chain(imported)
            .filter(|&s| {
                self[s]
                    .kind
                    .as_fn()
                    .map_or(false, |f| !f.name.is_empty() && !f.name.contains('$'))
            })
            .filter_map(|symbol| {
                Some(Method {
                    symbol,
                    type_match: if self[self.receiver_type(symbol)?].kind.is_unknown() {
                        TypeMatch::Any
                    } else {
                        self.match_receiver(symbol, receiver)?
                    },
                })
            })
            .collect::<Vec<_>>();

        methods.sort_by_key(|m| m.type_match);
        methods
    }

    /// The modules that are imported by any of the symbols, directly or indirectly.
    ///
    /// The last import is the first.
    pub(super) fn imported_scopes(
        &self,
        source: Source,
        visible_symbols: impl Iterator<Item = Symbol>,
    ) -> Vec<Scope> {
        let mut seen = HashSet::from_iter(self.module_by_source(source));
        let mut scopes = Vec::new();

        for symbol in visible_symbols {
            self.collect_imported_scopes(symbol, &mut seen, &mut scopes);
        }

        scopes
    }

    fn collect_imported_scopes(
        &self,
        symbol: Symbol,
        seen: &mut HashSet<Module>,
        scopes: &mut Vec<Scope>,
    ) {
        let module = match self[symbol].kind.as_import().and_then(|i| i.target) {
            Some(m) if seen.insert(m) => m,
            _ => return,
        };
        let scope = self[module].scope;
        scopes.push(scope);

        for symbol in self.scope_symbols_rev(scope) {
            self.collect_imported_scopes(symbol, seen, scopes);
        }
    }

    /// Only functions such as `fn int.foo()` can be called without the name of the module.
    pub(super) fn is_imported_method(&self, function: Symbol) -> bool {
        self[function].export
            && self[function]
                .kind
                .as_fn()
                .map_or(false, |f| !f.is_def && f.this_ty.is_some())
    }

    /// Methods can be in the global namespace, or in the same script.
    ///
    /// The ones in imported modules are special, see [`Self::imported_scopes`].
    pub(super) fn method_scopes(&self, source: Source) -> impl Iterator<Item = Scope> + '_ {
        let static_scope = self[self.static_module].scope;

        self.module_by_source(source)
            .map(|m| self[m].scope)
            .filter(move |&s| s != static_scope)
            .into_iter()
            .chain([static_scope])
    }

    /// Find the function that is called.
    ///
    /// All the candidates must have the same name.
    pub(super) fn select_function(
        &self,
        candidates: impl Iterator<Item = Symbol>,
        receiver: Option<Type>,
        args: &[Type],
    ) -> Resolved {
        /// Lower is better.
        type Rank = (bool, usize, bool, usize, usize);

        let mut functions = candidates
            .filter_map(|symbol| {
                // Parameter types without the ones that we can't know.
                let mut params = self.params(symbol).map(|(_, ty)| ty).collect::<Vec<_>>();
                let mut matches = Vec::with_capacity(args.len() + 1);

                if let Some(receiver) = receiver {
                    let receiver_match = self.match_receiver(symbol, receiver)?;

                    if self.has_this(symbol) {
                        let has_type = self[symbol]
                            .kind
                            .as_fn()
                            .map_or(false, |f| f.this_ty.is_some());

                        matches.push(if has_type {
                            receiver_match
                        } else {
                            TypeMatch::Any
                        });
                    } else {
                        matches.push(receiver_match);
                        params.remove(0);
                    }
                }

                let mismatched_args = params
                    .iter()
                    .zip(args)
                    // The parameters in scripts have no types.
                    .filter(|_| !self.has_this(symbol))
                    .filter(|(&param, &arg)| match self.match_type(param, arg) {
                        Some(m) => {
                            matches.push(m);
                            false
                        }
                        None => true,
                    })
                    .count();

                let count = |m| matches.iter().filter(|&&other| other == m).count();

                let rank: Rank = (
                    params.len() != args.len(),
                    mismatched_args,
                    // Functions in the script have priority.
                    !self.has_this(symbol),
                    count(TypeMatch::Unknown),
                    count(TypeMatch::Any),
                );

                Some((rank, symbol))
            })
            .collect::<Vec<_>>();

        functions.sort_by_key(|(rank, _)| *rank);

        let return_type = |symbol: Symbol| match &self[symbol].kind {
            SymbolKind::Fn(f) if f.is_def => f.ret_ty,
            _ => self[self[symbol].ty]
                .kind
                .as_fn()
                .map_or(self.builtin_types.unknown, |f| f.ret),
        };

        let possible = functions
            .iter()
            .filter(|((arity, mismatched, ..), _)| !arity && *mismatched == 0)
            .map(|(_, symbol)| *symbol)
            .collect::<Vec<_>>();

        let first = functions.first().copied();
        let is_certain = match first {
            Some(((false, 0, false, 0, _), _)) => {
                functions
                    .iter()
                    .all(|((arity, _, is_native, unknown, _), _)| {
                        *arity || *is_native || *unknown == 0
                    })
            }
            Some(((false, 0, true, 0, _), _)) => true,
            _ => functions.len() == 1,
        };

        // The type is still known if all of them return the same.
        let ty = match possible.split_first() {
            Some((&first, others))
                if is_certain
                    || others
                        .iter()
                        .all(|&other| return_type(first).is(self, return_type(other), true)) =>
            {
                Some(return_type(first))
            }
            _ => None,
        };

        Resolved {
            target: first.filter(|_| is_certain).map(|(_, s)| s),
            candidates: functions.into_iter().map(|(_, s)| s).collect(),
            ty,
        }
    }

    /// The return type of an operator, `rhs` is `None` for unary ones.
    pub(super) fn select_operator(
        &self,
        resolver: &TypeResolver,
        name: &str,
        lhs: Type,
        rhs: Option<Type>,
    ) -> Option<Type> {
        let mut operators = resolver
            .operators
            .get(name)?
            .iter()
            .filter(|(_, op_rhs, _)| op_rhs.is_some() == rhs.is_some())
            .filter_map(|&(op_lhs, op_rhs, ret)| {
                let lhs = self.match_type(op_lhs, lhs)?;
                let rhs = match (op_rhs, rhs) {
                    (Some(op_rhs), Some(rhs)) => self.match_type(op_rhs, rhs)?,
                    _ => TypeMatch::Exact,
                };
                // We cannot be sure that all operators are defined,
                // so nothing is known if an operand is unknown.
                (lhs != TypeMatch::Unknown && rhs != TypeMatch::Unknown).then_some((lhs, rhs, ret))
            })
            .collect::<Vec<_>>();

        operators.sort_by_key(|(lhs, rhs, _)| (*lhs, *rhs));
        operators.first().map(|(.., ret)| *ret)
    }
}
