use super::functions::Resolved;
use crate::{
    eval::Value,
    scope::ScopeParent,
    source::{Source, SourceInfo},
    symbol::{BinaryOpKind, BinarySymbol, ReferenceTarget, SymbolKind},
    ty::{Array, Function, Object, Type, TypeData},
    HashMap, HashSet, Hir, IndexMap, IndexSet, Scope, Symbol, TypeKind,
};
use rhai_rowan::T;

/// Information that is collected before types are resolved.
#[derive(Default)]
pub(super) struct TypeResolver {
    /// Every symbol is only processed once, it also prevents infinite recursion.
    seen: HashSet<Symbol>,
    /// (lhs, rhs, return type)
    pub(super) operators: HashMap<String, Vec<(Type, Option<Type>, Type)>>,
    /// All callable functions and property accessors in a scope.
    functions: HashMap<(Scope, String), Vec<Symbol>>,
    /// Values of `return` in functions and closures, and of `break` in loops.
    results: HashMap<Symbol, Vec<Option<Symbol>>>,
    /// Assignments of variables.
    assignments: HashMap<Symbol, Vec<Symbol>>,
    /// Symbols that are being called.
    callees: HashSet<Symbol>,
    /// Variables of `for` loops.
    loop_variables: HashMap<Symbol, (Option<Symbol>, usize)>,
    /// Closures that are arguments: the call, and the index of the argument.
    closure_args: HashMap<Symbol, (Symbol, usize)>,
    /// Parameters of these closures: the closure, and the index of the parameter.
    closure_params: HashMap<Symbol, (Symbol, usize)>,
    /// Files with imports.
    importing: HashSet<Source>,
}

impl Hir {
    pub(crate) fn resolve_types_for_all_symbols(&mut self) {
        let mut resolver = self.type_resolver();

        for symbol in self.symbols.keys().collect::<Vec<_>>() {
            self.resolve_type_for_symbol(&mut resolver, symbol);
        }
    }

    fn type_resolver(&mut self) -> TypeResolver {
        let mut resolver = TypeResolver::default();
        let mut uses_this = Vec::new();

        for (symbol, data) in &self.symbols {
            match &data.kind {
                SymbolKind::Fn(f) => resolver
                    .functions
                    .entry((data.parent_scope, f.name.clone()))
                    .or_default()
                    .push(symbol),
                SymbolKind::Op(op) => resolver
                    .operators
                    .entry(op.name.clone())
                    .or_default()
                    .push((op.lhs_ty, op.rhs_ty, op.ret_ty)),
                SymbolKind::Ref(r) if r.name == "this" => {
                    uses_this.extend(self.parent_symbol(symbol, |k| matches!(k, SymbolKind::Fn(_))))
                }
                SymbolKind::Return(r) => {
                    if let Some(f) = self.parent_symbol(symbol, is_function) {
                        resolver.results.entry(f).or_default().push(r.expr);
                    }
                }
                SymbolKind::Break(b) => {
                    if let Some(l) = self.parent_symbol(symbol, |k| {
                        matches!(
                            k,
                            SymbolKind::Loop(_) | SymbolKind::For(_) | SymbolKind::While(_)
                        ) || is_function(k)
                    }) {
                        resolver.results.entry(l).or_default().push(b.expr);
                    }
                }
                SymbolKind::Import(_) => resolver.importing.extend(data.source.source),
                SymbolKind::Call(call) => {
                    resolver.callees.extend(call.lhs);

                    for (i, &arg) in call.arguments.iter().enumerate() {
                        if let SymbolKind::Closure(closure) = &self[arg].kind {
                            resolver.closure_args.insert(arg, (symbol, i));

                            for (i, param) in self.scope_params(closure.scope).enumerate() {
                                resolver.closure_params.insert(param, (arg, i));
                            }
                        }
                    }
                }
                SymbolKind::For(f) => {
                    let variables = self[f.scope]
                        .symbols
                        .iter()
                        .take_while(|&&s| self[s].kind.as_decl().map_or(false, |d| d.is_pat));

                    for (i, &variable) in variables.enumerate() {
                        resolver.loop_variables.insert(variable, (f.cursor, i));
                    }
                }
                SymbolKind::Binary(b) => {
                    let variable = b
                        .lhs
                        .filter(|_| is_assignment(b))
                        .and_then(|lhs| self[lhs].target())
                        .and_then(|target| target.as_symbol().copied());

                    if let Some(variable) = variable {
                        resolver
                            .assignments
                            .entry(variable)
                            .or_default()
                            .push(symbol);
                    }
                }
                _ => {}
            }
        }

        // The order of symbols is arbitrary after changes.
        for functions in resolver.functions.values_mut() {
            functions.sort_by_key(|&f| {
                let source = &self[f].source;
                (source.source, source.text_range.map(|r| r.start()))
            });
        }

        for data in self.symbols.values_mut() {
            if let SymbolKind::Fn(f) = &mut data.kind {
                f.uses_this = false;
            }
        }

        for symbol in uses_this {
            if let SymbolKind::Fn(f) = &mut self.symbol_mut(symbol).kind {
                f.uses_this = true;
            }
        }

        resolver
    }

    /// Find the closest parent that matches.
    pub(super) fn parent_symbol(
        &self,
        symbol: Symbol,
        matches: impl Fn(&SymbolKind) -> bool,
    ) -> Option<Symbol> {
        let mut scope = self[symbol].parent_scope;

        loop {
            match self.scopes.get(scope)?.parent? {
                ScopeParent::Scope(parent) => scope = parent,
                ScopeParent::Symbol(parent) => {
                    if matches(&self[parent].kind) {
                        return Some(parent);
                    }
                    scope = self[parent].parent_scope;
                }
            }
        }
    }

    /// Replace the names of built-in types and aliases in declarations.
    pub(crate) fn resolve_type_names(&mut self) {
        // The aliases might be in another file that has changed.
        let outdated = self
            .types
            .iter()
            .filter_map(|(ty, data)| match &data.kind {
                TypeKind::Alias(name, target) if !self.types.contains_key(*target) => {
                    Some((ty, name.clone()))
                }
                _ => None,
            })
            .collect::<Vec<_>>();

        for (ty, name) in outdated {
            self.types[ty].kind = TypeKind::Unresolved(name);
        }

        let builtins = self
            .types
            .iter()
            .filter_map(|(ty, data)| match &data.kind {
                TypeKind::Unresolved(name) => Some((ty, self.builtin_type(name)?)),
                _ => None,
            })
            .collect::<Vec<_>>();

        for (ty, builtin) in builtins {
            self.types[ty].kind = self.types[builtin].kind.clone();
        }

        if self.symbols.values().any(|s| s.kind.is_type_decl()) {
            self.resolve_type_aliases();
        }
    }

    fn resolve_type_aliases(&mut self) {
        let mut aliases = Vec::new();

        for (symbol, data) in &self.symbols {
            let mut unresolved = Vec::new();

            match &data.kind {
                SymbolKind::Fn(f) => {
                    self.collect_unresolved(f.ret_ty, &mut unresolved);
                    if let Some(ty) = f.this_ty {
                        self.collect_unresolved(ty, &mut unresolved);
                    }
                }
                SymbolKind::Op(op) => {
                    self.collect_unresolved(op.lhs_ty, &mut unresolved);
                    self.collect_unresolved(op.ret_ty, &mut unresolved);
                    if let Some(ty) = op.rhs_ty {
                        self.collect_unresolved(ty, &mut unresolved);
                    }
                }
                SymbolKind::Decl(decl) => {
                    if let Some(ty) = decl.ty_decl {
                        self.collect_unresolved(ty, &mut unresolved);
                    }
                }
                SymbolKind::TypeDecl(decl) => {
                    if let TypeKind::Alias(_, ty) = &self[decl.ty].kind {
                        self.collect_unresolved(*ty, &mut unresolved);
                    }
                }
                _ => {}
            }

            if unresolved.is_empty() {
                continue;
            }

            let visible = self
                .visible_symbols_from_symbol(symbol)
                .chain([symbol])
                .filter_map(|s| self[s].kind.as_type_decl())
                .filter_map(|decl| match &self[decl.ty].kind {
                    TypeKind::Alias(name, ty) => Some((name.trim(), *ty)),
                    _ => None,
                })
                .collect::<Vec<_>>();

            for (ty, name) in unresolved {
                if let Some((name, target)) = visible.iter().find(|(n, _)| *n == name) {
                    if *target != ty {
                        aliases.push((ty, TypeKind::Alias((*name).to_string(), *target)));
                    }
                }
            }
        }

        for (ty, kind) in aliases {
            self.types[ty].kind = kind;
        }
    }

    fn collect_unresolved(&self, ty: Type, unresolved: &mut Vec<(Type, String)>) {
        match &self[ty].kind {
            TypeKind::Unresolved(name) => unresolved.push((ty, name.trim().to_string())),
            TypeKind::Array(array) => self.collect_unresolved(array.items, unresolved),
            TypeKind::Object(object) => {
                for ty in object.fields.values() {
                    self.collect_unresolved(*ty, unresolved);
                }
            }
            TypeKind::Union(types) => {
                for ty in types {
                    self.collect_unresolved(*ty, unresolved);
                }
            }
            TypeKind::Tuple(types) => {
                for ty in types {
                    self.collect_unresolved(*ty, unresolved);
                }
            }
            _ => {}
        }
    }

    /// Names of built-in types in Rhai and in Rust.
    fn builtin_type(&self, name: &str) -> Option<Type> {
        let types = &self.builtin_types;

        let name = name.trim();
        let name = name.strip_prefix('&').unwrap_or(name).trim_start();
        let name = name.strip_prefix("mut ").unwrap_or(name).trim_start();

        Some(match name {
            "module" => types.module,
            "int" | "INT" | "i64" => types.int,
            "float" | "FLOAT" | "f64" => types.float,
            "bool" => types.bool,
            "char" => types.char,
            "string" | "String" | "str" | "ImmutableString" => types.string,
            "timestamp" | "Instant" => types.timestamp,
            "array" | "Array" => types.array,
            "map" | "Map" => types.map,
            "blob" | "Blob" => types.blob,
            "Fn" | "FnPtr" => types.fn_ptr,
            "range" | "Range<int>" => types.range,
            "range=" | "RangeInclusive<int>" => types.range_inclusive,
            "void" | "()" => types.void,
            "?" | "" | "Dynamic" | "RhaiResult" => types.unknown,
            "!" => types.never,
            _ => return None,
        })
    }

    /// Resolve and set the type of a symbol, along with the types of everything it depends on.
    fn resolve_type_for_symbol(&mut self, resolver: &mut TypeResolver, symbol: Symbol) -> Type {
        if !resolver.seen.insert(symbol) {
            return self[symbol].ty;
        }

        let types = self.builtin_types;
        let kind = &self[symbol].kind;

        #[allow(clippy::match_same_arms)]
        let ty = match kind {
            SymbolKind::Lit(lit) => match &lit.value {
                Value::Int(_) => types.int,
                Value::Float(_) => types.float,
                Value::Bool(_) => types.bool,
                Value::String(_) => types.string,
                Value::Char(_) => types.char,
                Value::Unknown => types.unknown,
            },
            SymbolKind::Ref(r) => match r.target {
                // The properties and methods are already resolved with the parent expression.
                _ if r.field_access => return self[symbol].ty,
                Some(ReferenceTarget::Symbol(target)) => {
                    self.resolve_type_for_symbol(resolver, target)
                }
                Some(ReferenceTarget::Module(_)) => types.module,
                None if r.name == "this" => match self.parent_symbol(symbol, is_function) {
                    Some(f) => match &self[f].kind {
                        SymbolKind::Fn(f) => f.this_ty.unwrap_or(types.unknown),
                        _ => self.resolve_closure_type(resolver, f, ClosureValue::This),
                    },
                    None => types.unknown,
                },
                None => types.unknown,
            },
            SymbolKind::Decl(decl) => {
                if let Some(ty) = decl.ty_decl {
                    ty
                } else if let Some(&(iterable, index)) = resolver.loop_variables.get(&symbol) {
                    match (iterable, index) {
                        (Some(iterable), 0) => {
                            let ty = self.resolve_type_for_symbol(resolver, iterable);
                            self.item_type(ty)
                        }
                        // The second variable is a counter.
                        (_, 1) => types.int,
                        _ => types.unknown,
                    }
                } else if let Some(&(closure, index)) = resolver.closure_params.get(&symbol) {
                    self.resolve_closure_type(resolver, closure, ClosureValue::Param(index))
                } else if decl.is_param || decl.is_pat || decl.is_import {
                    types.unknown
                } else {
                    let ty = match decl.value {
                        Some(value) => self.resolve_type_for_symbol(resolver, value),
                        None => types.void,
                    };
                    self.resolve_assignments(resolver, symbol, ty)
                }
            }
            SymbolKind::Block(block) => {
                let scope = block.scope;
                self.resolve_scope_type(resolver, scope)
            }
            SymbolKind::Switch(switch) => {
                let mut has_default = false;
                let values = switch
                    .arms
                    .iter()
                    .filter_map(|arm| {
                        has_default |= arm.condition_expr.is_none()
                            && arm
                                .pat_expr
                                .map_or(false, |p| matches!(&self[p].kind, SymbolKind::Discard(_)));
                        arm.value_expr
                    })
                    .collect::<Vec<_>>();

                let mut value_types = values
                    .into_iter()
                    .map(|value| self.resolve_type_for_symbol(resolver, value))
                    .collect::<Vec<_>>();

                if !has_default {
                    value_types.push(types.void);
                }

                self.union_type(value_types)
            }
            SymbolKind::If(if_symbol) => {
                let has_else = if_symbol
                    .branches
                    .last()
                    .map_or(false, |(condition, _)| condition.is_none())
                    && if_symbol.branches.len() > 1;

                let branches = if_symbol
                    .branches
                    .iter()
                    .map(|(_, scope)| *scope)
                    .collect::<Vec<_>>();

                let mut branch_types = branches
                    .into_iter()
                    .map(|scope| self.resolve_scope_type(resolver, scope))
                    .collect::<Vec<_>>();

                if !has_else {
                    branch_types.push(types.void);
                }

                self.union_type(branch_types)
            }
            SymbolKind::Fn(f) => {
                let (scope, is_def, ret_ty) = (f.scope, f.is_def, f.ret_ty);
                let params = self.resolve_params(resolver, scope);

                let ret = if is_def {
                    ret_ty
                } else {
                    let last = self.resolve_scope_type(resolver, scope);
                    self.resolve_results(resolver, symbol, last)
                };

                self.infer(TypeKind::Fn(Function {
                    is_closure: false,
                    params,
                    ret,
                }))
            }
            SymbolKind::Closure(f) => {
                let (scope, expr) = (f.scope, f.expr);
                let params = self.resolve_params(resolver, scope);

                let last = match expr {
                    Some(expr) => self.resolve_value(resolver, expr),
                    None => types.void,
                };
                let ret = self.resolve_results(resolver, symbol, last);

                self.infer(TypeKind::Fn(Function {
                    is_closure: false,
                    params,
                    ret,
                }))
            }
            SymbolKind::Call(call) => {
                let (lhs, arguments) = (call.lhs, call.arguments.clone());
                let args = arguments
                    .into_iter()
                    .map(|arg| self.resolve_type_for_symbol(resolver, arg))
                    .collect::<Vec<_>>();

                match lhs {
                    Some(lhs) => self.resolve_call(resolver, lhs, &args),
                    None => types.unknown,
                }
            }
            SymbolKind::Index(index) => {
                let (base, index) = (index.base, index.index);
                let base_ty =
                    base.map_or(types.unknown, |s| self.resolve_type_for_symbol(resolver, s));
                let index_ty =
                    index.map_or(types.unknown, |s| self.resolve_type_for_symbol(resolver, s));

                self.resolve_index(resolver, symbol, (base_ty, index_ty), index)
            }
            SymbolKind::Array(array) => {
                let values = array.values.clone();

                if values.is_empty() {
                    types.array
                } else {
                    let items = values
                        .into_iter()
                        .map(|value| self.resolve_type_for_symbol(resolver, value))
                        .collect();
                    let items = self.union_type(items);
                    self.infer(TypeKind::Array(Array { items }))
                }
            }
            SymbolKind::Object(object) => {
                let fields = object
                    .fields
                    .iter()
                    .filter_map(|(name, field)| Some((name.clone(), field.value?)))
                    .collect::<Vec<_>>();

                let fields = fields
                    .into_iter()
                    .map(|(name, value)| (name, self.resolve_type_for_symbol(resolver, value)))
                    .collect::<IndexMap<_, _>>();

                self.infer(TypeKind::Object(Object { fields }))
            }
            SymbolKind::Path(p) => match p.segments.last().copied() {
                Some(segment) => self.resolve_type_for_symbol(resolver, segment),
                None => types.unknown,
            },
            SymbolKind::Binary(b) => {
                let (lhs, rhs) = (b.lhs, b.rhs);

                if b.is_field_access() {
                    let receiver = lhs.map_or(types.unknown, |lhs| {
                        self.resolve_type_for_symbol(resolver, lhs)
                    });

                    match rhs {
                        // This is done with the call.
                        Some(_) if resolver.callees.contains(&symbol) => types.unknown,
                        Some(property) => self.resolve_property(resolver, receiver, property),
                        None => types.unknown,
                    }
                } else {
                    let is_assignment = is_assignment(b);
                    let name = b.lookup_text.clone();
                    let lhs = lhs.map(|s| self.resolve_type_for_symbol(resolver, s));
                    let rhs = rhs.map(|s| self.resolve_type_for_symbol(resolver, s));

                    if is_assignment {
                        types.void
                    } else {
                        self.resolve_operator(
                            resolver,
                            &name,
                            lhs.unwrap_or(types.unknown),
                            rhs.unwrap_or(types.unknown),
                        )
                    }
                }
            }
            SymbolKind::Unary(u) => {
                let (name, rhs) = (u.lookup_text.clone(), u.rhs);
                let rhs = rhs.map_or(types.unknown, |s| self.resolve_type_for_symbol(resolver, s));

                match (name.as_str(), &self[self.unalias(rhs)].kind) {
                    ("!", _) => types.bool,
                    ("-" | "+", TypeKind::Int | TypeKind::Float) => rhs,
                    _ => self
                        .select_operator(resolver, &name, rhs, None)
                        .unwrap_or(types.unknown),
                }
            }
            SymbolKind::Loop(_) => self.resolve_results(resolver, symbol, types.never),
            SymbolKind::For(_) | SymbolKind::While(_) => {
                self.resolve_results(resolver, symbol, types.void)
            }
            SymbolKind::Throw(_)
            | SymbolKind::Break(_)
            | SymbolKind::Continue(_)
            | SymbolKind::Return(_)
            | SymbolKind::Virtual(_)
            | SymbolKind::Discard(_)
            | SymbolKind::Op(_)
            | SymbolKind::TypeDecl(_) => types.never,
            SymbolKind::Try(t) => {
                let (try_scope, catch_scope) = (t.try_scope, t.catch_scope);
                let try_ty = self.resolve_scope_type(resolver, try_scope);
                let catch_ty = self.resolve_scope_type(resolver, catch_scope);
                self.union_type(vec![try_ty, catch_ty])
            }
            SymbolKind::Import(_) | SymbolKind::Export(_) => types.void,
        };

        self.symbol_mut(symbol).ty = ty;
        ty
    }

    /// The type of a statement if it is used as a value.
    fn resolve_value(&mut self, resolver: &mut TypeResolver, symbol: Symbol) -> Type {
        let ty = self.resolve_type_for_symbol(resolver, symbol);

        match &self[symbol].kind {
            SymbolKind::Decl(_) | SymbolKind::Fn(_) => self.builtin_types.void,
            _ => ty,
        }
    }

    /// The value of a scope is always the value of the last statement.
    fn resolve_scope_type(&mut self, resolver: &mut TypeResolver, scope: Scope) -> Type {
        let last = self[scope]
            .symbols
            .last()
            .copied()
            .filter(|&s| !self[s].is_param());

        match last {
            Some(last) => self.resolve_value(resolver, last),
            None => self.builtin_types.void,
        }
    }

    /// Add the types of the `return` or `break` statements.
    fn resolve_results(&mut self, resolver: &mut TypeResolver, symbol: Symbol, ty: Type) -> Type {
        let mut result_types = vec![ty];

        for result in resolver.results.get(&symbol).cloned().unwrap_or_default() {
            result_types.push(match result {
                Some(result) => self.resolve_type_for_symbol(resolver, result),
                None => self.builtin_types.void,
            });
        }

        self.union_type(result_types)
    }

    fn scope_params(&self, scope: Scope) -> impl Iterator<Item = Symbol> + '_ {
        self[scope]
            .symbols
            .iter()
            .copied()
            .take_while(|&s| self[s].is_param())
    }

    /// The type of a parameter or `this` in a closure that is passed to a function
    /// of the standard library, e.g. `x` in `[1, 2].map(|x| x + 1)`.
    ///
    /// Definitions only contain the type `Fn`, so the functions are listed here.
    fn resolve_closure_type(
        &mut self,
        resolver: &mut TypeResolver,
        closure: Symbol,
        value: ClosureValue,
    ) -> Type {
        let types = self.builtin_types;

        let (call, mut arg_index) = match resolver.closure_args.get(&closure) {
            Some(&(call, index)) => match self[call].kind.as_call() {
                Some(call) => (call.clone(), index),
                None => return types.unknown,
            },
            None => return types.unknown,
        };
        let mut args = call.arguments;

        // Both `array.map(..)` and `map(array, ..)` are possible.
        let (function, receiver) = match call.lhs.map(|lhs| (lhs, &self[lhs].kind)) {
            Some((_, SymbolKind::Binary(b))) if b.is_field_access() => (b.rhs, b.lhs),
            Some((lhs, SymbolKind::Ref(_))) if arg_index > 0 => {
                arg_index -= 1;
                (Some(lhs), Some(args.remove(0)))
            }
            _ => return types.unknown,
        };
        let (function, receiver) = match (function, receiver) {
            (Some(f), Some(r)) => (f, r),
            _ => return types.unknown,
        };
        let name = self[function].name(self).unwrap_or_default().to_string();

        // Functions of scripts can do anything.
        if self
            .functions_by_name(resolver, function, &name)
            .into_iter()
            .any(|f| self.has_this(f))
        {
            return types.unknown;
        }

        let param_count = match &self[closure].kind {
            SymbolKind::Closure(c) => self.scope_params(c.scope).count(),
            _ => 0,
        };

        let receiver_ty = self.resolve_type_for_symbol(resolver, receiver);

        match &self[self.unalias(receiver_ty)].kind {
            TypeKind::Array(array) => {
                let item = array.items;

                match (name.as_str(), arg_index, value) {
                    // The only parameter is the index.
                    ("for_each", 0, ClosureValue::Param(0)) => types.int,
                    ("for_each", 0, ClosureValue::This) => item,
                    (
                        "map" | "filter" | "some" | "all" | "find" | "find_map" | "index_of"
                        | "retain" | "drain",
                        0,
                        value,
                    ) => match value {
                        ClosureValue::Param(0) => item,
                        ClosureValue::Param(1) => types.int,
                        ClosureValue::This if param_count == 0 => item,
                        _ => types.unknown,
                    },
                    // The type of the result can be different each time.
                    ("reduce" | "reduce_rev", 0, ClosureValue::Param(1)) => item,
                    ("reduce" | "reduce_rev", 0, ClosureValue::Param(2)) => types.int,
                    (
                        "sort" | "sort_by" | "order" | "order_by" | "dedup",
                        0,
                        ClosureValue::Param(0 | 1),
                    ) => item,
                    ("zip", 1, ClosureValue::Param(0)) => item,
                    ("zip", 1, ClosureValue::Param(1)) => {
                        let other = self.resolve_type_for_symbol(resolver, args[0]);

                        match &self[self.unalias(other)].kind {
                            TypeKind::Array(array) => array.items,
                            _ => types.unknown,
                        }
                    }
                    ("zip", 1, ClosureValue::Param(2)) => types.int,
                    _ => types.unknown,
                }
            }
            TypeKind::Object(object)
                if arg_index == 0
                    && matches!(name.as_str(), "map" | "filter" | "retain" | "drain") =>
            {
                match value {
                    ClosureValue::Param(0) => types.string,
                    ClosureValue::Param(1) => {
                        let values = object.fields.values().copied().collect::<Vec<_>>();
                        self.known_union_type(values)
                    }
                    ClosureValue::This if param_count == 1 => {
                        let values = object.fields.values().copied().collect::<Vec<_>>();
                        self.known_union_type(values)
                    }
                    _ => types.unknown,
                }
            }
            _ => types.unknown,
        }
    }

    /// Nothing is known if there are no types.
    fn known_union_type(&mut self, types: Vec<Type>) -> Type {
        if types.is_empty() {
            self.builtin_types.unknown
        } else {
            self.union_type(types)
        }
    }

    fn resolve_params(&mut self, resolver: &mut TypeResolver, scope: Scope) -> Vec<(String, Type)> {
        let params = self.scope_params(scope).collect::<Vec<_>>();

        params
            .into_iter()
            .map(|param| {
                let ty = self.resolve_type_for_symbol(resolver, param);
                (self[param].name(self).unwrap_or_default().to_string(), ty)
            })
            .collect()
    }

    /// A variable can have any of the types that were assigned to it.
    fn resolve_assignments(
        &mut self,
        resolver: &mut TypeResolver,
        variable: Symbol,
        initial: Type,
    ) -> Type {
        let assignments = match resolver.assignments.get(&variable) {
            Some(a) => a.clone(),
            None => return initial,
        };

        // The variable might be used in the new value, e.g. `i = i + 1`.
        self.symbol_mut(variable).ty = initial;

        let mut assigned_types = vec![initial];

        for assignment in assignments {
            let (name, value) = match self[assignment].kind.as_binary() {
                Some(b) => (b.lookup_text.clone(), b.rhs),
                None => continue,
            };

            let value = match value {
                Some(value) => self.resolve_type_for_symbol(resolver, value),
                None => continue,
            };

            if name == "=" {
                assigned_types.push(value);
            } else {
                // `a += b` normally does not change the type, except for e.g. integers and floats.
                let ty =
                    self.resolve_operator(resolver, name.trim_end_matches('='), initial, value);

                if !self[ty].kind.is_unknown() {
                    assigned_types.push(ty);
                }
            }
        }

        self.union_type(assigned_types)
    }

    fn resolve_operator(
        &mut self,
        resolver: &TypeResolver,
        name: &str,
        lhs: Type,
        rhs: Type,
    ) -> Type {
        let types = self.builtin_types;

        if let Some(ty) = self.select_operator(resolver, name, lhs, Some(rhs)) {
            return ty;
        }

        match name {
            "&&" | "||" | "in" | "!in" | "==" | "!=" | "<" | "<=" | ">" | ">=" => types.bool,
            ".." => types.range,
            "..=" => types.range_inclusive,
            // The left side is not `()` if it is used.
            "??" => {
                let lhs = match &self[lhs].kind {
                    TypeKind::Union(types) => {
                        let types = types
                            .iter()
                            .copied()
                            .filter(|&ty| !self[ty].kind.is_void())
                            .collect();
                        self.union_type(types)
                    }
                    TypeKind::Void => return rhs,
                    _ => lhs,
                };
                self.union_type(vec![lhs, rhs])
            }
            // The most important built-in operators, in case they are not in a definition file.
            "+" | "-" | "*" | "/" | "%" | "**" => {
                let lhs = self.unalias(lhs);
                let rhs = self.unalias(rhs);

                match (&self[lhs].kind, &self[rhs].kind) {
                    (TypeKind::Int, TypeKind::Int) => types.int,
                    (TypeKind::Int | TypeKind::Float, TypeKind::Int | TypeKind::Float) => {
                        types.float
                    }
                    (TypeKind::String, TypeKind::String | TypeKind::Char)
                    | (TypeKind::Char, TypeKind::String)
                        if name == "+" =>
                    {
                        types.string
                    }
                    _ => types.unknown,
                }
            }
            _ => types.unknown,
        }
    }

    fn resolve_property(
        &mut self,
        resolver: &mut TypeResolver,
        receiver: Type,
        property: Symbol,
    ) -> Type {
        let unknown = self.builtin_types.unknown;

        let name = match self[property].kind.as_reference() {
            Some(r) if r.field_access => r.name.clone(),
            // This is not possible in Rhai.
            _ => return unknown,
        };

        if let TypeKind::Object(object) = &self[self.unalias(receiver)].kind {
            if let Some(&ty) = object.fields.get(&name) {
                self.symbol_mut(property).ty = ty;
                return ty;
            }
        }

        let accessors = self.functions_by_name(resolver, property, &name);
        let (getters, setters): (Vec<_>, Vec<_>) = accessors
            .into_iter()
            .filter(|&s| matches!(&self[s].kind, SymbolKind::Fn(f) if f.getter || f.setter))
            .partition(|&s| matches!(&self[s].kind, SymbolKind::Fn(f) if f.getter));

        let mut resolved = self.select_function(getters.into_iter(), Some(receiver), &[]);

        if resolved.candidates.is_empty() {
            resolved = self.select_function(setters.into_iter(), Some(receiver), &[unknown]);

            // Setters do not return the value.
            resolved.ty = resolved
                .target
                .and_then(|setter| self.params(setter).nth(1))
                .map(|(_, ty)| ty);
        }

        let ty = resolved.ty.unwrap_or(unknown);
        self.set_function(property, resolved);
        self.symbol_mut(property).ty = ty;
        ty
    }

    fn resolve_call(&mut self, resolver: &mut TypeResolver, callee: Symbol, args: &[Type]) -> Type {
        let unknown = self.builtin_types.unknown;
        let callee_ty = self.resolve_type_for_symbol(resolver, callee);

        // The last part of the callee, the receiver of a method, and all the functions.
        let (reference, receiver, functions) = match &self[callee].kind {
            SymbolKind::Binary(b) if b.is_field_access() => {
                let receiver = b.lhs.map_or(unknown, |lhs| self[lhs].ty);

                let method = match b.rhs {
                    Some(rhs) if self[rhs].kind.is_reference() => rhs,
                    _ => return unknown,
                };
                let name = self[method].name(self).unwrap_or_default().to_string();

                match &self[self.unalias(receiver)].kind {
                    // Functions in object maps can be called like methods.
                    TypeKind::Object(object) => match object.fields.get(&name) {
                        Some(&ty) if self[ty].kind.is_unknown() => return unknown,
                        Some(&ty) => {
                            if let TypeKind::Fn(f) = &self[ty].kind {
                                let ret = f.ret;
                                self.symbol_mut(method).ty = ty;
                                return ret;
                            }
                        }
                        None => {}
                    },
                    TypeKind::Fn(f) if name == "call" => return f.ret,
                    _ => {}
                }

                let functions = self.functions_by_name(resolver, method, &name);
                (method, Some(receiver), functions)
            }
            SymbolKind::Ref(_) | SymbolKind::Path(_) => {
                let reference = match &self[callee].kind {
                    SymbolKind::Path(p) => p.segments.last().copied(),
                    _ => Some(callee),
                };

                let function = reference
                    .and_then(|r| self[r].target())
                    .and_then(|t| t.as_symbol().copied())
                    .filter(|&s| self[s].kind.is_fn());

                match (reference, function) {
                    (Some(reference), Some(function)) => {
                        let name = self[function].name(self).unwrap_or_default().to_string();
                        let is_path = self[callee].kind.is_path();

                        // There might be other functions with the same name.
                        let functions = if is_path {
                            resolver
                                .functions
                                .get(&(self[function].parent_scope, name))
                                .cloned()
                                .unwrap_or_default()
                        } else {
                            self.functions_by_name(resolver, reference, &name)
                        };

                        (reference, None, functions)
                    }
                    _ => return self[callee_ty].kind.as_fn().map_or(unknown, |f| f.ret),
                }
            }
            _ => return self[callee_ty].kind.as_fn().map_or(unknown, |f| f.ret),
        };

        let functions = functions
            .into_iter()
            .filter(|&s| self[s].kind.as_fn().map_or(false, |f| f.is_callable()))
            .collect::<Vec<_>>();

        for &function in &functions {
            self.resolve_type_for_symbol(resolver, function);
        }

        let resolved = self.select_function(functions.into_iter(), receiver, args);
        let ty = resolved.ty.unwrap_or(unknown);

        if let Some(target) = resolved.target {
            self.symbol_mut(reference).ty = self[target].ty;
            self.symbol_mut(callee).ty = self[target].ty;
        }

        self.set_function(reference, resolved);
        ty
    }

    /// Functions that can be used from the file of the symbol, regardless of types.
    fn functions_by_name(
        &self,
        resolver: &TypeResolver,
        symbol: Symbol,
        name: &str,
    ) -> Vec<Symbol> {
        let is_method = matches!(&self[symbol].kind, SymbolKind::Ref(r) if r.field_access);

        let source = match self[symbol].source.source {
            Some(s) => s,
            None => return Vec::new(),
        };

        let imported = if resolver.importing.contains(&source) {
            self.imported_scopes(source, self.visible_symbols_from_symbol(symbol))
        } else {
            Vec::new()
        };

        let functions = |scope| resolver.functions.get(&(scope, name.to_string()));

        // The order matters if there is more than one with the same type.
        self.method_scopes(source)
            .filter_map(functions)
            .flatten()
            .chain(
                imported
                    .into_iter()
                    .filter_map(functions)
                    .flatten()
                    .filter(|&&f| is_method && self.is_imported_method(f)),
            )
            .copied()
            .collect()
    }

    fn set_function(&mut self, reference: Symbol, resolved: Resolved) {
        let previous = match &mut self.symbol_mut(reference).kind {
            SymbolKind::Ref(r) => {
                r.candidates = resolved.candidates;
                let previous = r.target;

                if let Some(target) = resolved.target {
                    r.target = Some(ReferenceTarget::Symbol(target));
                }

                previous
            }
            _ => return,
        };

        if let Some(target) = resolved.target {
            if let Some(ReferenceTarget::Symbol(previous)) = previous {
                if let SymbolKind::Fn(f) = &mut self.symbol_mut(previous).kind {
                    f.references.remove(&reference);
                }
            }

            if let SymbolKind::Fn(f) = &mut self.symbol_mut(target).kind {
                f.references.insert(reference);
            }
        }
    }

    fn resolve_index(
        &mut self,
        resolver: &TypeResolver,
        symbol: Symbol,
        (base_ty, index_ty): (Type, Type),
        index: Option<Symbol>,
    ) -> Type {
        let types = self.builtin_types;
        let is_range = matches!(&self[self.unalias(index_ty)].kind, TypeKind::Primitive(name) if name.starts_with("range"));

        match &self[self.unalias(base_ty)].kind {
            TypeKind::Array(array) if !is_range => array.items,
            TypeKind::String if is_range => types.string,
            TypeKind::String => types.char,
            TypeKind::Int if is_range => types.int,
            TypeKind::Int => types.bool,
            TypeKind::Primitive(name) if name == "blob" && !is_range => types.int,
            TypeKind::Object(object) => index
                .and_then(|index| self[index].value().as_string())
                .and_then(|name| object.fields.get(name))
                .copied()
                .unwrap_or(types.unknown),
            TypeKind::Unknown => types.unknown,
            _ => {
                let indexers = self.functions_by_name(resolver, symbol, "index$get$");
                self.select_function(indexers.into_iter(), Some(base_ty), &[index_ty])
                    .ty
                    .unwrap_or(types.unknown)
            }
        }
    }

    /// The type of the items if a value is used in a `for` loop.
    fn item_type(&self, ty: Type) -> Type {
        match &self[self.unalias(ty)].kind {
            TypeKind::Array(array) => array.items,
            TypeKind::String => self.builtin_types.char,
            TypeKind::Primitive(name) if matches!(name.as_str(), "range" | "range=" | "blob") => {
                self.builtin_types.int
            }
            _ => self.builtin_types.unknown,
        }
    }

    /// Any of the types, or unknown if one of them is unknown.
    fn union_type(&mut self, types: Vec<Type>) -> Type {
        let mut union = Vec::<Type>::new();
        let mut has_types = false;

        for ty in types {
            let members = match &self[ty].kind {
                TypeKind::Union(types) => types.iter().copied().collect(),
                _ => vec![ty],
            };

            for ty in members {
                has_types = true;

                match &self[ty].kind {
                    TypeKind::Unknown => return self.builtin_types.unknown,
                    // The value is never used.
                    TypeKind::Never => {}
                    _ => {
                        if !union.iter().any(|&other| other.is(self, ty, true)) {
                            union.push(ty);
                        }
                    }
                }
            }
        }

        match union.as_slice() {
            [] if has_types => self.builtin_types.never,
            [] => self.builtin_types.void,
            [ty] => *ty,
            _ => self.infer(TypeKind::Union(union.into_iter().collect::<IndexSet<_>>())),
        }
    }

    fn infer(&mut self, kind: TypeKind) -> Type {
        let ty = self.types.insert(TypeData {
            source: SourceInfo::default(),
            protected: false,
            kind,
        });
        self.inferred_types.push(ty);
        ty
    }
}

/// A value that is available in a closure.
#[derive(Debug, Clone, Copy)]
enum ClosureValue {
    Param(usize),
    This,
}

fn is_function(kind: &SymbolKind) -> bool {
    matches!(kind, SymbolKind::Fn(_) | SymbolKind::Closure(_))
}

fn is_assignment(b: &BinarySymbol) -> bool {
    matches!(
        &b.op,
        Some(BinaryOpKind::Regular(op)) if op.is_assignment_op() || *op == T!["="]
    )
}
