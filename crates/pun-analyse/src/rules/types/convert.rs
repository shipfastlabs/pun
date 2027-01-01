use std::collections::{HashMap, HashSet};
use std::hash::BuildHasher;

use mago_codex::misc::GenericParent;
use mago_codex::ttype::atomic::TAtomic;
use mago_codex::ttype::atomic::array::TArray;
use mago_codex::ttype::atomic::array::key::ArrayKey;
use mago_codex::ttype::atomic::callable::TCallable;
use mago_codex::ttype::atomic::generic::TGenericParameter;
use mago_codex::ttype::atomic::object::TObject;
use mago_codex::ttype::atomic::reference::TReference;
use mago_codex::ttype::atomic::scalar::TScalar;
use mago_codex::ttype::atomic::scalar::class_like_string::TClassLikeString;
use mago_codex::ttype::atomic::scalar::float::TFloat;
use mago_codex::ttype::atomic::scalar::int::TInteger;
use mago_codex::ttype::atomic::scalar::string::{TStringCasing, TStringLiteral};
use mago_codex::ttype::flags::UnionFlags;
use mago_codex::ttype::template::variance::Variance;
use mago_codex::ttype::union::TUnion;
use mago_span::{HasSpan, Span};
use mago_syntax::cst::{
    Access, ArrayElement, ClassConstantAccess, ClassLikeConstantSelector, Expression, Program,
    TokenSeparatedSequence,
};
use mago_syntax::walker::MutWalker;
use pun_phpstan::types::{
    ARRAY_COUNT_LIMIT, Accessory, ConstArray, NeverKind, Param, ShapeBuilder, Signature, Template,
    Tri, Type, intersect, mixed, oversized_array, union,
};

use super::super::{Checker, arrays, declared, infer};
use crate::text;

thread_local! {
    static KEEP_FILLED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static WITHOUT_SIGNATURE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn keeping_filled<R>(keep: bool, f: impl FnOnce() -> R) -> R {
    let previous = KEEP_FILLED.replace(keep);
    let result = f();
    KEEP_FILLED.set(previous);
    result
}

#[derive(Clone, Copy)]
enum ConversionScope {
    Current,
    Selected,
}

impl Checker<'_, '_> {
    pub(in super::super) fn phpstan_type(&self, e: &mago_syntax::cst::Expression) -> Option<Type> {
        Some(self.phpstan_type_from(e, self.type_of(e)?))
    }

    pub(in super::super) fn phpstan_type_in(
        &self,
        e: &Expression,
        types: &HashMap<Span, TUnion, impl BuildHasher>,
    ) -> Option<Type> {
        Some(self.phpstan_type_from_in(e, types.get(&e.span())?, types))
    }

    pub(in super::super) fn phpstan_type_at(&self, at: Span) -> Option<Type> {
        self.phpstan_type_at_in(at, &self.types)
    }

    pub(in super::super) fn phpstan_type_at_in(
        &self,
        at: Span,
        types: &HashMap<Span, TUnion, impl BuildHasher>,
    ) -> Option<Type> {
        let actual = types.get(&at)?;
        Some(keeping_filled(self.closure_parameter(at), || {
            declared::with_classes(self, || {
                let source = self.source_type(at, &self.origins, types);
                self.literal_class_name(
                    at,
                    self.restore_inferred(at, self.to_phpstan(actual), source.as_ref()),
                )
            })
        }))
    }

    pub(in super::super) fn phpstan_type_from(
        &self,
        e: &mago_syntax::cst::Expression,
        t: &TUnion,
    ) -> Type {
        self.phpstan_type_from_with(e, t, &self.types, ConversionScope::Current)
    }

    pub(in super::super) fn phpstan_type_from_in(
        &self,
        e: &Expression,
        t: &TUnion,
        types: &HashMap<Span, TUnion, impl BuildHasher>,
    ) -> Type {
        if std::ptr::eq(
            std::ptr::from_ref(types).cast::<()>(),
            std::ptr::from_ref(&self.native_types).cast::<()>(),
        ) {
            return self.native_type_from(e.span(), t);
        }
        self.phpstan_type_from_with(e, t, types, ConversionScope::Selected)
    }

    fn native_type_from(&self, at: Span, actual: &TUnion) -> Type {
        let actual = self.to_phpstan(actual);
        self.native_source_order(at)
            .map_or(actual.clone(), |source| {
                restore_metadata(actual, &source, false)
            })
    }

    fn native_source_order(&self, at: Span) -> Option<Type> {
        self.native_types.get(&at)?;
        match self.origins.get(&at)? {
            infer::Origin::Copy(from) => self.native_source_order(*from),
            infer::Origin::Array(items) => {
                let mut builder = ShapeBuilder::new();
                for (key, value) in items {
                    let key = match key {
                        Some(key) => Some(array_key(self.to_phpstan(self.native_types.get(key)?))?),
                        None => None,
                    };
                    let actual = self.native_types.get(value)?;
                    builder.set(key, self.native_type_from(*value, actual), false);
                }
                Some(builder.get())
            }
            infer::Origin::Offset(array, key) => {
                let Type::ConstArray(source) = self.native_source_order(*array)? else {
                    return None;
                };
                let key = array_key(self.to_phpstan(self.native_types.get(key)?))?;
                source
                    .keys
                    .iter()
                    .position(|k| *k == key)
                    .map(|i| source.values[i].clone())
            }
            _ => None,
        }
    }

    fn phpstan_type_from_with(
        &self,
        e: &Expression,
        t: &TUnion,
        types: &HashMap<Span, TUnion, impl BuildHasher>,
        scope: ConversionScope,
    ) -> Type {
        use mago_syntax::cst::Expression as E;
        keeping_filled(self.closure_parameter(e.span()), || {
            declared::with_classes(self, || {
                let source = self
                    .source_type(e.span(), &self.origins, types)
                    .or_else(|| match e.unparenthesized() {
                        E::Access(Access::ClassConstant(_)) => match scope {
                            ConversionScope::Current => {
                                arrays::key_type(self, e, self.names, self.class_scope())
                            }
                            ConversionScope::Selected => arrays::key_type_from(
                                self,
                                e,
                                self.names,
                                self.class_scope(),
                                types,
                                &|e, t| self.phpstan_type_from_in(e, t, types),
                            ),
                        },
                        _ => None,
                    });
                let ty = self.literal_array(e, types, scope).unwrap_or_else(|| {
                    source
                        .as_ref()
                        .and_then(|s| self.source_array(t, s))
                        .unwrap_or_else(|| self.to_phpstan(t))
                });
                let ty = source
                    .as_ref()
                    .and_then(|s| self.source_template(e.span(), &ty, s))
                    .unwrap_or(ty);
                let ty = match scope {
                    ConversionScope::Current => self.refine_method_guards(e, ty),
                    ConversionScope::Selected => self.refine_method_guards_in(e, ty, types),
                };
                self.literal_class_name(
                    e.span(),
                    self.restore_inferred(e.span(), ty, source.as_ref()),
                )
            })
        })
    }

    /// MutatingScope types `$o::class` as the class-string of `$o`'s object type with AccessoryLiteralStringType: the
    /// name a `::class` fetch gives is literal, which Mago's class-string of a type or template doesn't record.
    fn literal_class_name(&self, at: Span, ty: Type) -> Type {
        if matches!(ty, Type::ClassString(_)) && self.literal_class_names.contains(&at) {
            intersect(vec![ty, Type::Accessory(Accessory::LiteralString)])
        } else {
            ty
        }
    }

    fn restore_inferred(&self, at: Span, actual: Type, source: Option<&Type>) -> Type {
        let builtin = |t: &Template| {
            t.scope
                .strip_prefix("function ")
                .and_then(|name| name.strip_suffix("()"))
                .is_some_and(|name| {
                    self.builtins
                        .functions
                        .contains_key(&name.to_ascii_lowercase())
                })
        };
        let ty = inferred_argument_in(&actual, &[], &builtin);
        let restored = source.map_or(ty.clone(), |source| {
            if matches!(ty, Type::Mixed { explicit: false }) && self.callback_parameter(at) {
                return source.clone();
            }
            let restored = restore_metadata(ty, source, !self.source_is_mutated(at, &self.origins));
            if self.closure_parameter(at) {
                callable_arguments(restored, source)
            } else {
                self.unfilled(restored, source)
            }
        });
        self.array_access_mixed(at, restored)
    }

    /// An offset read of an `ArrayAccess` object is what its `offsetGet()` returns, which is a declared `mixed` where
    /// nothing narrows it (ArrayAccess's `@return TValue` is the bound of an unspecified template), and an offset of
    /// that `mixed` is one too: Mago's inferred one is not the declared `mixed` that level 9 checks.
    fn array_access_mixed(&self, at: Span, ty: Type) -> Type {
        let Type::Mixed { explicit: false } = ty else {
            return ty;
        };
        let mut origin = self.origins.get(&at);
        while let Some(infer::Origin::Copy(from)) = origin {
            origin = self.origins.get(from);
        }
        let Some(infer::Origin::Offset(array, _)) = origin else {
            return ty;
        };
        let Some(holder) = self.phpstan_type_at(*array) else {
            return ty;
        };
        let names = holder.object_class_names();
        let declared = matches!(holder, Type::Mixed { explicit: true })
            || (holder.is_object().yes()
                && !names.is_empty()
                && names
                    .iter()
                    .all(|n| self.codebase.is_instance_of(n.as_bytes(), b"ArrayAccess")));

        if declared {
            Type::Mixed { explicit: true }
        } else {
            ty
        }
    }

    fn callback_parameter(&self, at: Span) -> bool {
        let mut origin = self.origins.get(&at);
        while let Some(infer::Origin::Copy(from)) = origin {
            origin = self.origins.get(from);
        }
        matches!(origin, Some(infer::Origin::Callback(..)))
    }

    fn closure_parameter(&self, at: Span) -> bool {
        let mut origin = self.origins.get(&at);
        while let Some(infer::Origin::Copy(from)) = origin {
            origin = self.origins.get(from);
        }
        if matches!(origin, Some(infer::Origin::Callback(..))) {
            fn has_arguments(t: &Type) -> bool {
                match t {
                    Type::Object(_, args, _) => !args.is_empty(),
                    Type::Union(ts) | Type::Intersection(ts) => ts.iter().any(has_arguments),
                    _ => false,
                }
            }
            WITHOUT_SIGNATURE.set(false);
            let source =
                declared::with_classes(self, || self.source_type(at, &self.origins, &self.types));
            return source.map_or(!WITHOUT_SIGNATURE.replace(false), |t| has_arguments(&t));
        }
        let Some(infer::Origin::Parameter(key, _, true)) = origin else {
            return false;
        };
        self.codebase.function_likes.get(key).is_some_and(|f| {
            matches!(
                f.kind,
                mago_codex::metadata::function_like::FunctionLikeKind::Closure
                    | mago_codex::metadata::function_like::FunctionLikeKind::ArrowFunction
            )
        })
    }

    fn source_array(&self, actual: &TUnion, source: &Type) -> Option<Type> {
        match source {
            Type::ConstArray(_) => match actual.types.as_ref() {
                [TAtomic::Array(a)] => Some(self.array(a)),
                _ => None,
            },
            Type::Template(t) => {
                if let [TAtomic::GenericParameter(g)] = actual.types.as_ref() {
                    return self
                        .source_array(&g.constraint, &t.bound)
                        .map(|bound| self.generic_parameter(g, bound));
                }
                self.source_array(actual, &t.bound)
            }
            Type::Union(parts) => actual
                .types
                .iter()
                .map(|a| {
                    let actual = TUnion::from_atomic(a.clone());
                    parts.iter().find_map(|s| self.source_array(&actual, s))
                })
                .collect::<Option<Vec<_>>>()
                .map(union),
            Type::Intersection(parts) => parts.iter().find_map(|s| self.source_array(actual, s)),
            _ => None,
        }
    }

    fn source_template(&self, at: Span, actual: &Type, source: &Type) -> Option<Type> {
        let mut origin = self.origins.get(&at)?;
        let key = loop {
            match origin {
                infer::Origin::Copy(from) | infer::Origin::Unset(from, _) => {
                    origin = self.origins.get(from)?;
                }
                infer::Origin::AfterMethodCall(_, previous) => origin = previous,
                infer::Origin::Parameter(key, ..) | infer::Origin::Annotation(_, _, Some(key)) => {
                    break key;
                }
                _ => return None,
            }
        };
        let (Type::Object(name, args, false), Type::Template(template)) = (actual, source) else {
            return None;
        };
        let function = self.codebase.function_likes.get(key)?;
        let scope = declared::value_scope(
            self,
            function,
            self.codebase.get_class_like(key.0.as_bytes()),
        );
        let expected = scope
            .names
            .resolve(
                mago_names::kind::NameKind::Default,
                template.name.as_bytes(),
            )
            .0;
        (args.is_empty() && template.bound.is_array().yes()
            && name.as_bytes().eq_ignore_ascii_case(&expected)
            && matches!(scope.templates.get(&template.name), Some(Type::Template(t)) if t.scope == template.scope))
        .then(|| source.clone())
    }

    fn source_type(
        &self,
        span: Span,
        origins: &std::collections::HashMap<Span, infer::Origin>,
        types: &HashMap<Span, TUnion, impl BuildHasher>,
    ) -> Option<Type> {
        if !std::ptr::eq(
            std::ptr::from_ref(types).cast::<()>(),
            std::ptr::from_ref(&self.types).cast::<()>(),
        ) {
            return self.uncached_source_type(span, origins, types);
        }
        let key = (span, KEEP_FILLED.get(), self.class_scope().map(|k| k.name));
        let cached = self
            .source_types
            .lock()
            .expect("source types")
            .get(&key)
            .cloned();
        if let Some((source, without_signature)) = cached {
            if without_signature {
                WITHOUT_SIGNATURE.set(true);
            }
            return source;
        }
        let outer = WITHOUT_SIGNATURE.replace(false);
        let source = self.uncached_source_type(span, origins, types);
        let without_signature = WITHOUT_SIGNATURE.get();
        WITHOUT_SIGNATURE.set(outer || without_signature);
        self.source_types
            .lock()
            .expect("source types")
            .insert(key, (source.clone(), without_signature));
        source
    }

    fn uncached_source_type(
        &self,
        span: Span,
        origins: &std::collections::HashMap<Span, infer::Origin>,
        types: &HashMap<Span, TUnion, impl BuildHasher>,
    ) -> Option<Type> {
        let source = self.origin_type(origins.get(&span)?, origins, types);
        match types
            .get(&span)
            .filter(|t| super::super::return_types::is_benevolent(t))
        {
            Some(observed) => {
                let actual = self.to_phpstan(observed);
                Some(source.map_or(actual.clone(), |source| restore(actual, &source)))
            }
            None => source,
        }
    }

    fn source_is_mutated(&self, span: Span, origins: &infer::Origins) -> bool {
        let mut origin = origins.get(&span);
        while let Some(infer::Origin::AfterMethodCall(_, previous)) = origin {
            origin = Some(previous);
        }
        match origin {
            Some(infer::Origin::Unset(..)) => true,
            Some(infer::Origin::Copy(from) | infer::Origin::Offset(from, _)) => {
                self.source_is_mutated(*from, origins)
            }
            Some(infer::Origin::Array(items)) => items
                .iter()
                .any(|(_, value)| self.source_is_mutated(*value, origins)),
            Some(infer::Origin::Call(call))
                if call.receiver.is_none()
                    && call.class.is_none()
                    && matches!(call.name.as_str(), "array_slice" | "array_unique") =>
            {
                call.args
                    .iter()
                    .find(|(name, _)| name.as_deref().is_none_or(|name| name == "array"))
                    .is_some_and(|(_, span)| self.source_is_mutated(*span, origins))
            }
            _ => false,
        }
    }

    fn origin_type(
        &self,
        origin: &infer::Origin,
        origins: &std::collections::HashMap<Span, infer::Origin>,
        types: &HashMap<Span, TUnion, impl BuildHasher>,
    ) -> Option<Type> {
        let function = |key: &(mago_word::Word, mago_word::Word)| {
            Some((
                self.codebase.function_likes.get(key)?.as_ref(),
                self.codebase.get_class_like(key.0.as_bytes()),
            ))
        };
        match origin {
            infer::Origin::Parameter(key, i, _) => {
                let (f, k) = function(key)?;
                declared::codex_params(self, f, k)
                    .into_iter()
                    .nth(*i)
                    .map(|t| inferred_argument(&t))
            }
            infer::Origin::Annotation(at, name, key) => {
                let (_, entry, _) = declared::doc_at(self, *at)?;
                let scope = key.and_then(|key| function(&key)).map_or_else(
                    || declared::scope_at(self, *at, self.class_scope()),
                    |(f, k)| declared::value_scope(self, f, k),
                );
                entry
                    .doc
                    .var_types(&scope)
                    .into_iter()
                    .find(|(n, _)| n.is_empty() || n == name)
                    .map(|(_, t)| t)
            }
            infer::Origin::Copy(from) => self.source_type(*from, origins, types),
            infer::Origin::Unset(from, offsets) => {
                let source = self.source_type(*from, origins, types)?;
                let keys = offsets
                    .iter()
                    .map(|span| types.get(span).and_then(|t| array_key(self.to_phpstan(t))))
                    .collect::<Vec<_>>();
                Some(unset_order(source, &keys))
            }
            infer::Origin::Array(items) => {
                let mut builder = ShapeBuilder::new();
                for (key, value) in items {
                    let key = match key {
                        Some(key) => Some(array_key(self.to_phpstan(types.get(key)?))?),
                        None => None,
                    };
                    if key == Some(Type::ConstInt(i64::MAX)) {
                        return None;
                    }
                    let actual = self.to_phpstan(types.get(value)?);
                    let value = self
                        .source_type(*value, origins, types)
                        .map_or(actual.clone(), |source| restore(actual, &source));
                    builder.set(key, value, false);
                }
                Some(builder.get())
            }
            infer::Origin::Offset(array, key) => {
                let Type::ConstArray(source) = self.source_type(*array, origins, types)? else {
                    return None;
                };
                let key = array_key(self.to_phpstan(types.get(key)?))?;
                source
                    .keys
                    .iter()
                    .position(|k| *k == key)
                    .map(|i| source.values[i].clone())
            }
            infer::Origin::AfterMethodCall(call, previous) => {
                let actual = self.to_phpstan(types.get(&call.receiver)?);
                let classes = actual.object_class_names();
                let safe = !call.has_arguments
                    || !classes.is_empty()
                        && classes.iter().all(|name| {
                            self.codebase
                                .get_class_like(name.as_bytes())
                                .and_then(|class| {
                                    super::super::members::method(self, class, call.name.as_bytes())
                                })
                                .is_some_and(|method| {
                                    let variants = method.variants();
                                    variants
                                        .all
                                        .iter()
                                        .chain(variants.named.iter().flatten())
                                        .all(|v| {
                                            v.by_ref
                                                .iter()
                                                .all(|b| *b == pun_phpstan::symbols::ByRef::No)
                                        })
                                })
                        });
                safe.then(|| self.origin_type(previous, origins, types))
                    .flatten()
            }
            infer::Origin::Call(call) | infer::Origin::Callback(call, ..) => {
                let (name, args) = (&call.name, &call.args);
                if self.larastan.is_some()
                    && call.receiver.is_none()
                    && call.class.is_none()
                    && matches!(origin, infer::Origin::Call(_))
                    && name.eq_ignore_ascii_case("literal")
                {
                    let std_class = |shape: Type| {
                        intersect(vec![shape, Type::Object("stdClass".into(), vec![], false)])
                    };
                    let shape = |t: &Type| match t {
                        Type::ConstArray(a) => Some(std_class(Type::ObjectShape(
                            a.keys
                                .iter()
                                .zip(&a.values)
                                .map(|(k, v)| {
                                    let key = match k {
                                        Type::ConstInt(i) => i.to_string(),
                                        Type::ConstString(s) => {
                                            String::from_utf8_lossy(s).into_owned()
                                        }
                                        _ => return None,
                                    };
                                    Some((key, v.clone(), false))
                                })
                                .collect::<Option<Vec<_>>>()?,
                        ))),
                        _ => None,
                    };
                    match args.as_slice() {
                        [(None, span)] => return self.source_type(*span, origins, types),
                        [(Some(unpacked), span)] if unpacked == "..." => {
                            return Some(match self.source_type(*span, origins, types)? {
                                Type::Union(parts) => Type::Union(
                                    parts
                                        .iter()
                                        .map(|p| shape(p).unwrap_or_else(|| p.clone()))
                                        .collect(),
                                ),
                                t => shape(&t).unwrap_or(t),
                            });
                        }
                        _ => {}
                    }
                    return Some(Type::ObjectShape(
                        args.iter()
                            .enumerate()
                            .map(|(i, (n, span))| {
                                let t = self.to_phpstan(types.get(span)?);
                                Some((n.clone().unwrap_or_else(|| i.to_string()), t, false))
                            })
                            .collect::<Option<Vec<_>>>()?,
                    ));
                }
                if self.larastan.is_some()
                    && matches!(origin, infer::Origin::Call(_))
                    && name.eq_ignore_ascii_case("only")
                    && let Some(receiver) = call.receiver
                    && self
                        .to_phpstan(types.get(&receiver)?)
                        .object_class_names()
                        .iter()
                        .any(|n| {
                            super::super::larastan::is_a(
                                self,
                                n.as_bytes(),
                                b"illuminate\\database\\eloquent\\model",
                            )
                        })
                {
                    let mut builder = ShapeBuilder::new();
                    for (_, span) in args {
                        let actual = self.to_phpstan(types.get(span)?);
                        let t = self
                            .source_type(*span, origins, types)
                            .map_or(actual.clone(), |source| restore(actual, &source));
                        let mut strings = t.constant_strings();
                        if strings.is_empty()
                            && let Type::ConstArray(a) = &t
                        {
                            strings = a.values.iter().flat_map(Type::constant_strings).collect();
                        }
                        for key in strings {
                            builder.set(
                                Some(Type::ConstString(key)),
                                Type::Mixed { explicit: false },
                                false,
                            );
                        }
                    }
                    return Some(builder.get());
                }
                // Larastan's CollectExtension types `collect()` itself when it returns its empty collection
                // (`Collection<(int|string), mixed>`), so the helper's declared `Collection<TKey, TValue>` is no
                // source there; for any other argument the declared templates stand, as in PHPStan
                if let Some(larastan) = self.larastan
                    && call.receiver.is_none()
                    && call.class.is_none()
                    && matches!(origin, infer::Origin::Call(_))
                    && name.eq_ignore_ascii_case("collect")
                {
                    let infer_from_usage = larastan
                        .switches
                        .contains(super::super::larastan::LarastanSwitches::INFER_FROM_USAGE);
                    let default = match args.iter().enumerate().find(|(i, (n, _))| {
                        n.as_deref() == Some("value") || (*i == 0 && n.is_none())
                    }) {
                        None => super::super::larastan::extensions::collect_is_default(
                            None,
                            infer_from_usage,
                        ),
                        Some((_, (_, span))) => types.get(span).is_some_and(|t| {
                            super::super::larastan::extensions::collect_is_default(
                                Some(t),
                                infer_from_usage,
                            )
                        }),
                    };
                    if default {
                        return None;
                    }
                }
                if call.receiver.is_none()
                    && call.class.is_none()
                    && matches!(origin, infer::Origin::Call(_))
                    && matches!(name.as_str(), "array_slice" | "array_unique")
                {
                    let (_, from) = args
                        .iter()
                        .enumerate()
                        .find(|(i, (n, _))| {
                            n.as_deref() == Some("array") || (*i == 0 && n.is_none())
                        })?
                        .1;
                    let source = self.source_type(*from, origins, types)?;
                    return Some(if matches!(source, Type::Mixed { .. }) {
                        Type::array(source.clone(), source)
                    } else {
                        source
                    });
                }
                let (f, declaring, receiver_map, called) = if call.receiver.is_some()
                    || call.class.is_some()
                {
                    let (mut receiver, class) = if let Some(span) = call.receiver {
                        let actual = self.to_phpstan(types.get(&span)?);
                        let mut receiver = self
                            .source_type(span, origins, types)
                            .map_or(actual.clone(), |source| restore(actual, &source));
                        while let Type::Template(template) = receiver {
                            receiver = template.bound;
                        }
                        let name = match &receiver {
                            Type::Object(name, _, _) | Type::Static(name, _) | Type::This(name) => {
                                name
                            }
                            _ => return None,
                        };
                        let class = self.codebase.get_class_like(name.as_bytes())?;
                        (receiver, class)
                    } else {
                        let written = call.class?;
                        let name = written.as_bytes();
                        let context = match name {
                            b"self" | b"static" | b"parent" => self.class_scope()?,
                            _ => self.codebase.get_class_like(name)?,
                        };
                        let class = if name == b"parent" {
                            self.codebase
                                .get_class_like(context.direct_parent_class?.as_bytes())?
                        } else {
                            context
                        };
                        let args = if matches!(name, b"self" | b"static" | b"parent") {
                            declared::class_templates(self, context)
                                .into_iter()
                                .map(|t| Type::Template(Box::new(t)))
                                .collect()
                        } else {
                            Vec::new()
                        };
                        (
                            Type::Object(declared::original_name(context), args, false),
                            class,
                        )
                    };
                    if matches!(receiver, Type::This(_)) {
                        receiver = Type::Object(
                            declared::original_name(class),
                            declared::class_templates(self, class)
                                .into_iter()
                                .map(|t| Type::Template(Box::new(t)))
                                .collect(),
                            false,
                        );
                    }
                    let (receiver, class) = if call.receiver.is_none()
                        && matches!(origin, infer::Origin::Callback(..))
                        && self.larastan.is_some()
                        && super::super::larastan::is_model(self, class)
                        && super::super::members::method(self, class, name.as_bytes()).is_none()
                    {
                        let builder = super::super::larastan::builder_name(
                            self.codebase,
                            class.name.as_bytes(),
                        );
                        let model = Type::Object(declared::original_name(class), vec![], false);
                        let builder_class = self.codebase.get_class_like(builder.as_bytes())?;
                        (
                            Type::Object(
                                declared::original_name(builder_class),
                                vec![model],
                                false,
                            ),
                            builder_class,
                        )
                    } else {
                        (receiver, class)
                    };
                    let (receiver, class) = if matches!(origin, infer::Origin::Callback(..))
                        && self.larastan.is_some()
                        && let Type::Object(relation, args, _) = &receiver
                        && super::super::larastan::is_a(
                            self,
                            class.name.as_bytes(),
                            b"illuminate\\database\\eloquent\\relations\\relation",
                        )
                        && super::super::members::method(self, class, name.as_bytes()).is_none()
                        && let Some(Type::Object(related, ..)) =
                            declared::with_classes(self, || {
                                pun_phpstan::symbols::lookup(relation).and_then(|k| {
                                    pun_phpstan::types::ancestor_args(
                                        &k,
                                        "Illuminate\\Database\\Eloquent\\Relations\\Relation",
                                        args,
                                    )
                                })
                            })
                            .and_then(|a| a.into_iter().next())
                    {
                        let builder =
                            super::super::larastan::builder_name(self.codebase, related.as_bytes());
                        let builder_class = self.codebase.get_class_like(builder.as_bytes())?;
                        let model = Type::Object(related, vec![], false);
                        (
                            Type::Object(
                                declared::original_name(builder_class),
                                vec![model],
                                false,
                            ),
                            builder_class,
                        )
                    } else {
                        (receiver, class)
                    };
                    let (receiver, class) = if matches!(origin, infer::Origin::Callback(..))
                        && super::super::members::method(self, class, name.as_bytes()).is_none()
                    {
                        self.method_mixins(class, &receiver)
                            .into_iter()
                            .find_map(|mixin| {
                                let Type::Object(n, ..) = &mixin else {
                                    return None;
                                };
                                let k = self.codebase.get_class_like(n.as_bytes())?;
                                super::super::members::method(self, k, name.as_bytes())
                                    .is_some()
                                    .then_some((mixin, k))
                            })
                            .unwrap_or((receiver, class))
                    } else {
                        (receiver, class)
                    };
                    let super::super::members::Method::User { declaring, f, .. } =
                        super::super::members::method(self, class, name.as_bytes())?
                    else {
                        return None;
                    };
                    let pattern = Type::Object(
                        declared::original_name(declaring),
                        declared::class_templates(self, declaring)
                            .into_iter()
                            .map(|t| Type::Template(Box::new(t)))
                            .collect(),
                        false,
                    );
                    // ClassReflection::getActiveTemplateTypeMap(): a generic class written without its
                    // arguments resolves each template to its default or bound (an explicit `mixed` when it
                    // has none), so `Collection::all()` on a raw `Collection` is `array<mixed>`
                    let bounded = match &receiver {
                        Type::Object(name, actual, exact) if actual.is_empty() => {
                            let templates = declared::class_templates(self, class);
                            (!templates.is_empty()).then(|| {
                                Type::Object(
                                    name.clone(),
                                    templates
                                        .into_iter()
                                        .map(|t| t.default.unwrap_or(t.bound))
                                        .collect(),
                                    *exact,
                                )
                            })
                        }
                        _ => None,
                    };
                    let inferred = bounded.as_ref().unwrap_or(&receiver);
                    let mut map = pun_phpstan::types::infer_template_types(&pattern, inferred);
                    if let Type::Object(receiver_name, actual, _) = inferred
                        && !receiver_name.eq_ignore_ascii_case(&declared::original_name(declaring))
                    {
                        let ancestor = declared::with_classes(self, || {
                            pun_phpstan::symbols::lookup(receiver_name).and_then(|k| {
                                pun_phpstan::types::ancestor_args(
                                    &k,
                                    &declared::original_name(declaring),
                                    actual,
                                )
                            })
                        });
                        if let Some(args) = ancestor {
                            let ancestor =
                                Type::Object(declared::original_name(declaring), args, false);
                            map = map.union(pun_phpstan::types::infer_template_types(
                                &pattern, &ancestor,
                            ));
                        }
                    }
                    (f, Some(declaring), map, Some(receiver))
                } else {
                    (
                        self.codebase.get_function(name.as_bytes())?,
                        None,
                        pun_phpstan::types::TemplateMap::default(),
                        None,
                    )
                };
                // CalledOnTypeUnresolvedMethodPrototypeReflection::getTransformedMethod(): `static` is the receiver
                // before the class's template arguments apply, so a `$this(Post)` argument stays the model
                let called_on = |t: &Type| match &called {
                    Some(receiver) => super::super::method_reflection::called_on(t, receiver),
                    None => t.clone(),
                };
                let params: Vec<_> = declared::codex_params(self, f, declaring)
                    .iter()
                    .map(|t| {
                        pun_phpstan::types::resolve_template_types(&called_on(t), &receiver_map)
                    })
                    .collect();
                let positions: Vec<_> = args
                    .iter()
                    .enumerate()
                    .map(|(i, (name, _))| match name {
                        Some(n) => f
                            .parameters
                            .iter()
                            .position(|p| &p.name.0.as_bytes()[1..] == n.as_bytes()),
                        None => Some(i),
                    })
                    .collect();
                let infer::Origin::Callback(_, argument, parameter) = origin else {
                    // GenericParametersAcceptorResolver::resolve(): a call's template that its arguments infer
                    // as `mixed` is that `mixed`, implicit or explicit; only one left unresolved is its bound
                    let mut map = pun_phpstan::types::TemplateMap::default();
                    for (i, (_, span)) in args.iter().enumerate() {
                        let (Some(p), Some(actual)) =
                            (positions[i].and_then(|i| params.get(i)), types.get(span))
                        else {
                            continue;
                        };
                        // A closure written as the argument is typed with the callable's parameters while the
                        // templates are inferred, so what it returns from its own parameters is the bound
                        if self.returns_own_parameter(*span, origins) {
                            continue;
                        }
                        let actual = self.to_phpstan(actual);
                        let actual = self
                            .source_type(*span, origins, types)
                            .map_or(actual.clone(), |source| restore(actual, &source));
                        map = map.union(declared::with_classes(self, || {
                            pun_phpstan::types::infer_template_types(p, &actual)
                        }));
                    }
                    let inferred = map.types();
                    fn mixed(t: &Type, inferred: &[(&str, &str, &Type)]) -> Type {
                        match t {
                            Type::Template(tt)
                                if !tt.argument && super::arguments::is_callees(tt) =>
                            {
                                inferred
                                    .iter()
                                    .find(|(n, s, _)| *n == tt.name && *s == tt.scope)
                                    .map(|(_, _, t)| *t)
                                    .filter(|t| {
                                        matches!(
                                            t,
                                            Type::Mixed { .. } | Type::SubtractedMixed { .. }
                                        )
                                    })
                                    .map_or_else(|| t.clone(), Clone::clone)
                            }
                            t => t.traverse(&|i| mixed(i, inferred)),
                        }
                    }
                    return declared::codex_return(self, f, declaring).map(|t| {
                        inferred_argument(&mixed(
                            &pun_phpstan::types::resolve_template_types(
                                &called_on(&t),
                                &receiver_map,
                            ),
                            &inferred,
                        ))
                    });
                };
                let callable = params.get(positions[*argument]?)?;
                let mut map = pun_phpstan::types::TemplateMap::default();
                for (i, (_, span)) in args.iter().enumerate().filter(|(i, _)| i != argument) {
                    let Some(p) = positions[i].and_then(|i| params.get(i)) else {
                        continue;
                    };
                    let actual = types.get(span)?;
                    let actual = self.to_phpstan(actual);
                    let actual = self
                        .source_type(*span, origins, types)
                        .map_or(actual.clone(), |source| restore(actual, &source));
                    map = map.union(declared::with_classes(self, || {
                        pun_phpstan::types::infer_template_types(p, &actual)
                    }));
                }
                fn signatures(t: &Type) -> Option<Vec<&Signature>> {
                    match t {
                        Type::Callable(Some(s)) | Type::Closure(s) => Some(vec![s]),
                        Type::Union(ts) => {
                            let callables: Vec<_> =
                                ts.iter().filter(|t| t.is_callable().yes()).collect();
                            if callables.is_empty() {
                                return None;
                            }
                            callables
                                .into_iter()
                                .map(signatures)
                                .collect::<Option<Vec<_>>>()
                                .map(|s| s.concat())
                        }
                        _ => None,
                    }
                }
                let resolved = pun_phpstan::types::resolve_template_types(callable, &map);
                let Some(signatures) = signatures(&resolved) else {
                    WITHOUT_SIGNATURE.set(true);
                    return None;
                };
                fn bounds(t: &Type) -> Type {
                    match t {
                        Type::Template(t)
                            if t.scope.starts_with("method ")
                                || t.scope.starts_with("function ") =>
                        {
                            bounds(&t.bound)
                        }
                        t => t.traverse(&bounds),
                    }
                }
                let types: Vec<_> = signatures
                    .iter()
                    .filter_map(|s| s.params.get(*parameter))
                    .map(|p| bounds(&p.ty))
                    .collect();
                (!types.is_empty()).then(|| union(types))
            }
        }
    }

    /// Whether the argument at `span` is a closure that returns a value of one of its own parameters with a native
    /// type, which PHPStan intersects with the callable's unresolved parameter type while it infers the templates.
    /// A `function`'s returns aren't followed: one with such a parameter counts.
    fn returns_own_parameter(&self, span: Span, origins: &infer::Origins) -> bool {
        fn derived(span: Span, origins: &infer::Origins, closure: Span) -> Option<usize> {
            match origins.get(&span)? {
                infer::Origin::Callback(call, argument, parameter) => {
                    (call.args.get(*argument)?.1 == closure).then_some(*parameter)
                }
                infer::Origin::Copy(from)
                | infer::Origin::Offset(from, _)
                | infer::Origin::Unset(from, _) => derived(*from, origins, closure),
                infer::Origin::Array(items) => items
                    .iter()
                    .find_map(|(_, value)| derived(*value, origins, closure)),
                _ => None,
            }
        }
        let text = self.written(span);
        let mut code = text.as_str();
        loop {
            code = code.trim_start();
            if let Some(rest) = code.strip_prefix('(') {
                code = rest;
            } else if let Some((_, rest)) = code.strip_prefix("/*").and_then(|c| c.split_once("*/"))
            {
                code = rest;
            } else {
                break;
            }
        }
        let code = code.strip_prefix("static").map_or(code, str::trim_start);
        let keyword = |word: &str| {
            code.strip_prefix(word)
                .is_some_and(|rest| rest.starts_with(|c: char| c == '(' || c.is_whitespace()))
        };
        let arrow = keyword("fn");
        if !arrow && !keyword("function") {
            return false;
        }
        let Some(open) = code.find('(') else {
            return false;
        };
        // the parameter list, split at its own commas
        let mut depth = 0usize;
        let mut typed = Vec::new();
        let mut from = open + 1;
        let mut close = None;
        for (i, c) in code[open..].char_indices() {
            match c {
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => depth = depth.saturating_sub(1),
                _ => {}
            }
            let at = open + i;
            if (c == ',' && depth == 1) || depth == 0 {
                let parameter = code[from..at].trim();
                let parameter = parameter
                    .strip_prefix('&')
                    .unwrap_or(parameter)
                    .trim_start();
                let parameter = parameter.strip_prefix("...").unwrap_or(parameter);
                if !parameter.is_empty() {
                    typed.push(!parameter.starts_with('$'));
                }
                from = at + 1;
            }
            if depth == 0 {
                close = Some(at);
                break;
            }
        }
        let Some(close) = close else {
            return false;
        };
        if !arrow {
            return typed.contains(&true);
        }
        // the arrow function's body starts after the `=>` that follows its parameter list
        let Some(at) = code[close..].find("=>") else {
            return false;
        };
        let after = code[close + at + 2..].trim_start();
        let start = span.start.offset + u32::try_from(text.len() - after.len()).unwrap_or(u32::MAX);
        origins
            .keys()
            .filter(|s| s.start.offset == start && s.end.offset <= span.end.offset)
            .max_by_key(|s| s.end.offset)
            .and_then(|body| derived(*body, origins, span))
            .is_some_and(|parameter| typed.get(parameter).copied().unwrap_or(false))
    }

    fn literal_array(
        &self,
        e: &Expression,
        types: &HashMap<Span, TUnion, impl BuildHasher>,
        scope: ConversionScope,
    ) -> Option<Type> {
        let elements = literal_elements(e)?;
        let convert = |e: &Expression| {
            types
                .get(&e.span())
                .map(|t| self.phpstan_type_from_with(e, t, types, scope))
        };
        // InitializerExprTypeResolver::getArrayType
        if elements.len() > ARRAY_COUNT_LIMIT {
            let mut entries = Vec::with_capacity(elements.len());
            for element in elements {
                let value = convert(element.get_value()?)?;
                match element {
                    ArrayElement::KeyValue(kv) => entries.push((Some(convert(kv.key)?), value)),
                    ArrayElement::Variadic(_) => match value {
                        // PHPStan: OversizedArrayBuilder::build() expands every key of an
                        // unpacked constant array, optional or not.
                        Type::ConstArray(a) => {
                            entries.extend(a.keys.into_iter().zip(a.values).map(|(key, value)| {
                                ((!key.is_string().no()).then_some(key), value)
                            }));
                        }
                        value => {
                            entries.push((
                                Some(value.iterable_key_type()),
                                value.iterable_value_type(),
                            ));
                        }
                    },
                    _ => entries.push((None, value)),
                }
            }
            return Some(oversized_array(entries));
        }
        let mut builder = ShapeBuilder::new();
        for element in elements {
            let value = convert(element.get_value()?)?;
            match element {
                ArrayElement::KeyValue(kv) => {
                    let key = array_key(convert(kv.key)?)?;
                    if key == Type::ConstInt(i64::MAX) {
                        return None;
                    }
                    builder.set(Some(key), value, false);
                }
                ArrayElement::Variadic(v) => {
                    literal_elements(v.value)?;
                    let Type::ConstArray(a) = value else {
                        return None;
                    };
                    if !a.optional.is_empty() || a.unsealed.is_some() {
                        return None;
                    }
                    for (key, value) in a.keys.iter().zip(&a.values) {
                        let key = matches!(key, Type::ConstString(_)).then(|| key.clone());
                        builder.set(key, value.clone(), false);
                    }
                }
                _ => builder.set(None, value, false),
            }
        }
        Some(builder.get())
    }

    pub(in super::super) fn to_phpstan(&self, t: &TUnion) -> Type {
        if let Some(kind) = t.never_kind() {
            return Type::Never(match kind {
                mago_codex::ttype::union::NeverKind::Implicit => NeverKind::Implicit,
                mago_codex::ttype::union::NeverKind::Explicit => NeverKind::Explicit,
                mago_codex::ttype::union::NeverKind::NonAccepting => NeverKind::NonAccepting,
            });
        }
        declared::with_classes(self, || {
            let types = union(t.types.iter().map(|a| self.atom(a)).collect());
            if super::super::return_types::is_benevolent(t) {
                return pun_phpstan::types::to_benevolent(types);
            }
            types
        })
    }

    #[expect(
        clippy::unnecessary_box_returns,
        reason = "every caller stores it in a boxed `Type` field"
    )]
    fn signature(
        &self,
        s: &mago_codex::ttype::atomic::callable::TCallableSignature,
    ) -> Box<Signature> {
        let mut signature = Signature {
            params: s
                .parameters
                .iter()
                .map(|p| Param {
                    name: p
                        .get_name()
                        .map(|n| String::from_utf8_lossy(&n.0.as_bytes()[1..]).into_owned())
                        .unwrap_or_default(),
                    ty: p
                        .get_type_signature()
                        .map_or_else(mixed, |t| self.to_phpstan(t)),
                    optional: p.has_default(),
                    by_ref: p.is_by_reference(),
                    variadic: p.is_variadic(),
                })
                .collect(),
            ret: s
                .return_type
                .as_deref()
                .map_or_else(mixed, |t| self.to_phpstan(t)),
            templates: vec![],
            is_static: Tri::Maybe,
        };
        if let Some(id) = s.get_source()
            && let Some(f) = self.codebase.get_function_like(&id)
        {
            // only a closure expression says whether it is static; a first-class callable does not
            if s.is_closure
                && matches!(
                    id,
                    mago_codex::identifier::function_like::FunctionLikeIdentifier::Closure(..)
                )
            {
                signature.is_static = Tri::from(f.flags.is_static());
            }
            let class = match id {
                mago_codex::identifier::function_like::FunctionLikeIdentifier::Method(class, _) => {
                    self.codebase.get_class_like(class.as_bytes())
                }
                _ => None,
            };
            let scope = declared::value_scope(self, f, class);
            signature.templates = f
                .template_types
                .keys()
                .filter_map(|name| match scope.templates.get(&text(name.as_bytes())) {
                    Some(Type::Template(t)) => Some((**t).clone()),
                    _ => None,
                })
                .collect();
            for (param, source) in signature
                .params
                .iter_mut()
                .zip(declared::codex_params(self, f, class))
            {
                param.ty = self.unfilled(restore(param.ty.clone(), &source), &source);
            }
            signature.ret = restore(
                signature.ret,
                &declared::codex_return_type(self, f, class, &text(f.original_name.as_bytes())),
            );
        }
        Box::new(signature)
    }

    fn unfilled(&self, actual: Type, source: &Type) -> Type {
        match (actual, source) {
            (Type::Union(members), Type::Union(_)) => Type::Union(
                members
                    .into_iter()
                    .map(|m| self.unfilled(m, source))
                    .collect(),
            ),
            (Type::Object(name, args, exact), source) => {
                let written = match source {
                    Type::Union(sources) => sources.iter().find(
                        |s| matches!(s, Type::Object(n, ..) if n.eq_ignore_ascii_case(&name)),
                    ),
                    s => Some(s),
                };
                match written {
                    Some(written @ Type::Object(n, none, _))
                        if none.is_empty()
                            && n.eq_ignore_ascii_case(&name)
                            && self
                                .codebase
                                .get_class_like(name.as_bytes())
                                .is_some_and(|k| {
                                    let templates = declared::class_templates(self, k);
                                    templates.len() == args.len()
                                        && templates.iter().zip(&args).all(|(t, a)| {
                                            let same = |b: &Type| {
                                                b == a
                                                    || matches!(
                                                        (b, a),
                                                        (Type::Mixed { .. }, Type::Mixed { .. })
                                                    )
                                            };
                                            same(t.default.as_ref().unwrap_or(&t.bound))
                                                || same(&t.bound)
                                        })
                                }) =>
                    {
                        written.clone()
                    }
                    _ => Type::Object(name, args, exact),
                }
            }
            (actual, _) => actual,
        }
    }

    fn builtin_closures(
        &self,
        s: &mago_codex::ttype::atomic::callable::TCallableSignature,
    ) -> Option<Type> {
        use mago_codex::identifier::function_like::FunctionLikeIdentifier;
        use pun_phpstan::{resolve::resolve_str, symbols::ByRef};

        let FunctionLikeIdentifier::Function(name) = s.get_source()? else {
            return None;
        };
        let source = self.codebase.get_function(name.as_bytes())?;
        if !source.flags.is_built_in() {
            return None;
        }
        let function = self
            .builtins
            .functions
            .get(&text(name.as_bytes()).to_ascii_lowercase())?;
        let signature = self.signature(s);
        Some(union(
            function
                .variants
                .iter()
                .map(|variant| {
                    let mut signature = signature.clone();
                    signature.params = variant
                        .params
                        .iter()
                        .map(|p| Param {
                            name: p.name.clone(),
                            ty: resolve_str(&p.ty, None),
                            optional: p.optional,
                            by_ref: p.by_ref != ByRef::No,
                            variadic: p.variadic,
                        })
                        .collect();
                    signature.ret = resolve_str(&variant.ret, None);
                    signature.templates.clear();
                    Type::Closure(signature)
                })
                .collect(),
        ))
    }

    pub(super) fn reflected_name(&self, name: &[u8]) -> String {
        match self.codebase.get_class_like(name) {
            Some(k) if k.name.as_bytes().starts_with(b"{anonymous-class:") => self.display(k),
            Some(k) => text(k.original_name.as_bytes()),
            None => text(name),
        }
    }

    fn atom(&self, a: &TAtomic) -> Type {
        match a {
            TAtomic::Never => Type::Never(NeverKind::Implicit),
            TAtomic::Null => Type::Null,
            TAtomic::Void => Type::Void,
            TAtomic::Scalar(s) => self.scalar(s),
            TAtomic::Mixed(m) if m.is_error() => Type::Error,
            TAtomic::Mixed(m) => m.effective_subtracted_type().map_or_else(
                || Type::Mixed {
                    explicit: m.is_explicit(),
                },
                |excluded| Type::mixed_subtracted(m.is_explicit(), self.to_phpstan(&excluded)),
            ),
            TAtomic::Resource(_) => Type::Resource,
            TAtomic::Object(o) => self.object(o),
            TAtomic::Array(a) => match a.callable() {
                Some(callable) => intersect(vec![self.array(a), self.atom(callable)]),
                None => self.array(a),
            },
            TAtomic::Iterable(i) => {
                let it = Type::Iterable(
                    Box::new(self.to_phpstan(&i.key_type)),
                    Box::new(self.to_phpstan(&i.value_type)),
                );
                self.with_intersections(it, i.intersection_types.as_deref())
            }
            TAtomic::Callable(TCallable::Signature(s)) => {
                if s.is_closure {
                    self.builtin_closures(s).unwrap_or_else(|| {
                        let signature = self.signature(s);
                        if unspecified_callable(&signature) {
                            Type::Object("Closure".to_string(), vec![], false)
                        } else {
                            Type::Closure(signature)
                        }
                    })
                } else if unspecified_callable(&self.signature(s)) {
                    Type::Callable(None)
                } else {
                    Type::Callable(Some(self.signature(s)))
                }
            }
            TAtomic::Callable(TCallable::Alias(id)) => {
                mago_codex::ttype::expander::get_signature_of_function_like_identifier(
                    id,
                    self.codebase,
                )
                .map_or(Type::Callable(None), |s| {
                    self.builtin_closures(&s)
                        .unwrap_or_else(|| Type::Closure(self.signature(&s)))
                })
            }
            TAtomic::Reference(TReference::Symbol {
                name, parameters, ..
            }) => Type::Object(
                self.reflected_name(name.as_bytes()),
                parameters
                    .iter()
                    .flatten()
                    .map(|p| self.to_phpstan(p))
                    .collect(),
                false,
            ),
            TAtomic::GenericParameter(g) => {
                self.generic_parameter(g, explicit_mixed(self.to_phpstan(&g.constraint)))
            }
            _ => mixed(),
        }
    }

    fn generic_parameter(&self, g: &TGenericParameter, bound: Type) -> Type {
        let scope = self.template_scope(&g.defining_entity);
        let name = text(g.parameter_name.as_bytes());
        let source = match &g.defining_entity {
            GenericParent::FunctionLike(key) => self.codebase.function_likes.get(key).map(|f| {
                declared::value_scope(self, f, self.codebase.get_class_like(key.0.as_bytes()))
            }),
            GenericParent::ClassLike(n) => self
                .codebase
                .get_class_like(n.as_bytes())
                .map(|k| declared::class_scope(self, k.span, k)),
            GenericParent::ArrayKey => None,
        };
        let default = source.and_then(|s| {
            s.templates.into_values().find_map(|t| match t {
                Type::Template(t) if t.name == name && t.scope == scope => t.default,
                _ => None,
            })
        });
        let t = Type::Template(Box::new(Template {
            name,
            scope,
            bound,
            default,
            argument: false,
        }));
        self.with_intersections(t, g.intersection_types.as_deref())
    }

    fn with_intersections(&self, t: Type, more: Option<&[TAtomic]>) -> Type {
        match more {
            Some(more) if !more.is_empty() => intersect(
                std::iter::once(t)
                    .chain(more.iter().map(|m| self.atom(m)))
                    .collect(),
            ),
            _ => t,
        }
    }

    fn template_scope(&self, parent: &GenericParent) -> String {
        match parent {
            GenericParent::ArrayKey => pun_phpstan::types::ARRAY_KEY_SCOPE.to_string(),
            GenericParent::ClassLike(name) => {
                format!("class {}", self.reflected_name(name.as_bytes()))
            }
            GenericParent::FunctionLike((class, function)) if class.is_empty() => {
                let name = self
                    .codebase
                    .get_function(function.as_bytes())
                    .map_or(function.as_bytes(), |f| f.original_name.as_bytes());
                format!("function {}()", text(name))
            }
            GenericParent::FunctionLike((class, method)) => {
                let name = self
                    .codebase
                    .get_method(class.as_bytes(), method.as_bytes())
                    .map_or(method.as_bytes(), |m| m.original_name.as_bytes());
                let owner = match &self.trait_context {
                    Some(t)
                        if t.trait_name
                            .as_bytes()
                            .eq_ignore_ascii_case(class.as_bytes()) =>
                    {
                        t.class.as_bytes()
                    }
                    _ => class.as_bytes(),
                };
                format!("method {}::{}()", self.reflected_name(owner), text(name))
            }
        }
    }

    fn scalar(&self, s: &TScalar) -> Type {
        match s {
            TScalar::Bool(b) => b.value.map_or(Type::Bool, Type::ConstBool),
            TScalar::Integer(i) => match i {
                TInteger::Literal(v) => Type::ConstInt(*v),
                TInteger::From(v) => Type::int_range(Some(*v), None),
                TInteger::To(v) => Type::int_range(None, Some(*v)),
                TInteger::Range(a, b) => Type::int_range(Some(*a), Some(*b)),
                _ => Type::Int,
            },
            TScalar::Float(TFloat::Literal(f)) => Type::ConstFloat(f.0),
            TScalar::Float(TFloat::PositiveInfinite) => Type::ConstFloat(f64::INFINITY),
            TScalar::Float(TFloat::NegativeInfinite) => Type::ConstFloat(f64::NEG_INFINITY),
            TScalar::Float(TFloat::Nan) => Type::ConstFloat(f64::NAN),
            TScalar::Float(_) => Type::Float,
            TScalar::String(s) => {
                if let Some(TStringLiteral::Value(v)) = &s.literal {
                    return Type::ConstString(v.as_bytes().to_vec());
                }
                let mut accessories = Vec::new();
                if let Some(decimal) = s.is_decimal_int {
                    accessories.push(Accessory::DecimalIntString { inverse: !decimal });
                }
                if s.is_numeric && s.is_decimal_int != Some(true) {
                    accessories.push(Accessory::NumericString);
                }
                if s.has_non_falsy_accessory() {
                    accessories.push(Accessory::NonFalsyString);
                } else if s.has_non_empty_accessory() {
                    accessories.push(Accessory::NonEmptyString);
                }
                if matches!(s.literal, Some(TStringLiteral::Unspecified)) {
                    accessories.push(Accessory::LiteralString);
                }
                match s.casing {
                    TStringCasing::Lowercase => accessories.push(Accessory::LowercaseString),
                    TStringCasing::Uppercase => accessories.push(Accessory::UppercaseString),
                    TStringCasing::Both => {
                        accessories.push(Accessory::LowercaseString);
                        accessories.push(Accessory::UppercaseString);
                    }
                    TStringCasing::Unspecified => {}
                }
                if s.is_callable {
                    let mut members = vec![Type::String, Type::Callable(None)];
                    members.extend(accessories.into_iter().filter_map(|accessory| {
                        matches!(
                            accessory,
                            Accessory::LowercaseString
                                | Accessory::UppercaseString
                                | Accessory::DecimalIntString { .. }
                                | Accessory::LiteralString
                                | Accessory::NonEmptyString
                                | Accessory::NonFalsyString
                        )
                        .then_some(Type::Accessory(accessory))
                    }));
                    return Type::Intersection(members);
                }
                if accessories.is_empty() {
                    Type::String
                } else {
                    intersect(
                        std::iter::once(Type::String)
                            .chain(accessories.into_iter().map(Type::Accessory))
                            .collect(),
                    )
                }
            }
            TScalar::ClassLikeString(c) => match c {
                TClassLikeString::LiteralAny => intersect(vec![
                    Type::ClassString(None),
                    Type::Accessory(Accessory::LiteralString),
                ]),
                TClassLikeString::Literal { value } => {
                    Type::ConstString(self.reflected_name(value.as_bytes()).into_bytes())
                }
                // `class-string&hasMethod(x)`, which conditions read from the analyzer's type
                TClassLikeString::OfType { constraint, .. }
                    if matches!(**constraint, TAtomic::Object(TObject::HasMethod(_))) =>
                {
                    Type::ClassString(None)
                }
                TClassLikeString::OfType { constraint, .. } => {
                    Type::ClassString(Some(Box::new(self.atom(constraint))))
                }
                TClassLikeString::Generic {
                    parameter_name,
                    defining_entity,
                    constraint,
                    ..
                } => Type::ClassString(Some(Box::new(Type::Template(Box::new(Template {
                    name: text(parameter_name.as_bytes()),
                    scope: self.template_scope(defining_entity),
                    bound: explicit_mixed(self.atom(constraint)),
                    default: None,
                    argument: false,
                }))))),
                TClassLikeString::Any { .. } => Type::ClassString(None),
            },
            TScalar::ArrayKey => Type::Benevolent(vec![Type::Int, Type::String]),
            TScalar::Numeric => Type::Union(vec![
                Type::Int,
                Type::Float,
                Type::Intersection(vec![
                    Type::String,
                    Type::Accessory(Accessory::NumericString),
                ]),
            ]),
            TScalar::Generic => Type::Union(vec![Type::Int, Type::Float, Type::String, Type::Bool]),
        }
    }

    fn object(&self, o: &TObject) -> Type {
        match o {
            TObject::NonexistentParent => Type::NonexistentParent,
            TObject::Any => Type::ObjectWithoutClass,
            TObject::Named(n) => {
                let mut name = self.reflected_name(n.name.as_bytes());
                if (n.is_this || n.is_static)
                    && self
                        .codebase
                        .get_class_like(n.name.as_bytes())
                        .is_some_and(|k| k.kind == mago_codex::symbol::SymbolKind::Trait)
                    && let Some(k) = self.class_scope()
                {
                    name = self.reflected_name(k.name.as_bytes());
                }
                let args: Vec<Type> = n
                    .type_parameters
                    .iter()
                    .flat_map(|p| p.iter())
                    .enumerate()
                    .map(|(i, p)| {
                        let argument = self.to_phpstan(p);
                        let argument = if n.is_exact {
                            pun_phpstan::types::remove_final_by_keyword_overrides(&argument)
                        } else {
                            argument
                        };
                        // a call-site variance (`Items<covariant Animal>`) stays on the argument, as in PHPStan's
                        // GenericObjectType
                        match n.get_variance(i) {
                            Some(Variance::Covariant) => Type::Projection(true, Box::new(argument)),
                            Some(Variance::Contravariant) => {
                                Type::Projection(false, Box::new(argument))
                            }
                            Some(Variance::Bivariant) => Type::Wildcard,
                            _ => argument,
                        }
                    })
                    .collect();
                let unfilled = !n.is_exact
                    && !KEEP_FILLED.get()
                    && n.type_parameters.as_ref().is_some_and(|p| {
                        !p.is_empty() && p.iter().all(TUnion::from_template_fallback)
                    });
                let mut args = if unfilled { Vec::new() } else { args };
                if !n.is_exact
                    && !KEEP_FILLED.get()
                    && let Some(p) = n.type_parameters.as_ref()
                {
                    let written = p
                        .iter()
                        .rposition(|p| !p.from_unspecified_template())
                        .map_or(0, |i| i + 1);
                    args.truncate(written);
                }
                // Mago's stubs give these built-in classes a template that PHPStan's do not have
                if matches!(
                    String::from_utf8_lossy(n.name.as_bytes())
                        .to_ascii_lowercase()
                        .as_str(),
                    "reflectionclassconstant"
                        | "reflectionfiber"
                        | "reflectionmethod"
                        | "reflectionproperty"
                        | "recursivetreeiterator"
                ) && self
                    .codebase
                    .get_class_like(n.name.as_bytes())
                    .is_some_and(|k| k.flags.is_built_in())
                {
                    args.clear();
                }
                // TypeNodeResolver: `Foo<Item>` on an iterable class with more templates is `Foo&iterable<Item>`
                let value_only = !n.is_this
                    && !n.is_static
                    && args.len() == 1
                    && self
                        .codebase
                        .get_class_like(n.name.as_bytes())
                        .is_some_and(|k| k.template_types.len() > 1)
                    && self
                        .codebase
                        .is_instance_of(n.name.as_bytes(), b"Traversable");
                let t = if value_only {
                    intersect(vec![
                        Type::Object(name, vec![], false),
                        Type::Iterable(
                            Box::new(Type::Mixed { explicit: true }),
                            Box::new(args.pop().expect("one argument")),
                        ),
                    ])
                } else if n.is_this {
                    Type::This(name)
                } else if n.is_static && !n.name.as_bytes().eq_ignore_ascii_case(b"static") {
                    Type::Static(name, args)
                } else {
                    let exact = n.is_exact
                        && self
                            .codebase
                            .get_class_like(n.name.as_bytes())
                            .is_some_and(|class| {
                                class.kind.is_class()
                                    && !class.flags.is_abstract()
                                    && !class.flags.is_final()
                                    && (args.is_empty()
                                        || self
                                            .codebase
                                            .get_method(n.name.as_bytes(), b"__construct")
                                            .is_none())
                            });
                    Type::Object(name, args, exact)
                };
                let t = n.subtracted_type.as_ref().map_or_else(
                    || t.clone(),
                    |excluded| Type::SubtractedObject {
                        object: Box::new(t.clone()),
                        excluded: Box::new(self.to_phpstan(excluded)),
                    },
                );
                self.with_intersections(t, n.intersection_types.as_deref().map(Vec::as_slice))
            }
            TObject::Enum(e) => match &e.case {
                Some(case) => Type::EnumCase(
                    self.reflected_name(e.name.as_bytes()),
                    text(case.as_bytes()),
                ),
                None => Type::Object(self.reflected_name(e.name.as_bytes()), vec![], false),
            },
            TObject::WithProperties(p) => Type::ObjectShape(
                p.known_properties
                    .iter()
                    .map(|(name, (optional, t))| {
                        (text(name.as_bytes()), self.to_phpstan(t), *optional)
                    })
                    .collect(),
            ),
            _ => Type::ObjectWithoutClass,
        }
    }

    fn key(&self, k: &ArrayKey) -> Type {
        match k {
            ArrayKey::Integer(i) => Type::ConstInt(*i),
            ArrayKey::String(s) => Type::ConstString(s.as_bytes().to_vec()),
            k => super::super::enums::constant_value(self, &k.to_atomic()).unwrap_or(Type::Error),
        }
    }

    fn array(&self, a: &TArray) -> Type {
        match a {
            TArray::List(l) => {
                if l.element_type.is_never()
                    && let Some(known) = &l.known_elements
                    && known.len() > ARRAY_COUNT_LIMIT
                {
                    // PHPStan: an oversized array is built from a literal
                    // (OversizedArrayBuilder::build()), whose items are never
                    // optional, so the optional flag is dropped.
                    return oversized_array(
                        known.iter().map(|(i, (_, v))| {
                            (Some(Type::ConstInt(*i as i64)), self.to_phpstan(v))
                        }),
                    );
                }
                if l.element_type.is_never() && l.known_elements.is_some() {
                    let mut shape = ConstArray::empty();
                    for (i, (optional, v)) in l.known_elements.iter().flat_map(|k| k.iter()) {
                        if *optional {
                            shape.optional.push(shape.keys.len());
                        }
                        shape.keys.push(Type::ConstInt(*i as i64));
                        shape.values.push(self.to_phpstan(v));
                    }
                    shape.is_list = Tri::Yes;
                    return intersect(vec![finish_shape(shape), Type::Accessory(Accessory::List)]);
                }
                let mut item = self.to_phpstan(&l.element_type);
                if let Some(known) = &l.known_elements {
                    item = union(
                        std::iter::once(item)
                            .chain(known.values().map(|(_, v)| self.to_phpstan(v)))
                            .collect(),
                    );
                }
                let mut parts = vec![Type::list(item)];
                if l.non_empty
                    || l.known_elements
                        .as_ref()
                        .is_some_and(|k| k.values().any(|(o, _)| !o))
                {
                    parts.push(Type::Accessory(Accessory::NonEmptyArray));
                }
                if l.callable.is_some() {
                    parts.extend(
                        l.known_elements
                            .iter()
                            .flat_map(|elements| elements.iter())
                            .filter(|&(_key, (optional, _value))| !optional)
                            .map(|(key, (_optional, value))| {
                                Type::Accessory(Accessory::HasOffsetValue(
                                    Box::new(Type::ConstInt(*key as i64)),
                                    Box::new(self.to_phpstan(value)),
                                ))
                            }),
                    );
                }
                intersect(parts)
            }
            TArray::Keyed(k) => match &k.parameters {
                Some((key, value)) if !key.is_never() && !k.is_constant_shape() => {
                    let mut keys = vec![self.to_phpstan(key)];
                    let mut values = vec![self.to_phpstan(value)];
                    let declares_template = k.get_key_template().is_some();
                    for (k, (_, v)) in k.known_items.iter().flat_map(|k| k.iter()) {
                        if declares_template {
                            // `array<K of string, Box<K>>&hasOffsetValue('one', Box<'one'>)`
                            continue;
                        }
                        // An entry `isset()` or `??` asserted on `array<TKey, V>` is one of the `TKey` keys:
                        // PHPStan's `array<TKey, V>&hasOffsetValue('kind', V)` (shipfastlabs/pun#255).
                        if !v.flags.contains(UnionFlags::TEMPLATE_KEY_OFFSET) {
                            keys.push(self.key(k));
                        }
                        values.push(self.to_phpstan(v));
                    }
                    let mut parts = vec![Type::array(union(keys), union(values))];
                    if k.non_empty
                        || k.known_items
                            .as_ref()
                            .is_some_and(|i| i.values().any(|(o, _)| !o))
                    {
                        parts.push(Type::Accessory(Accessory::NonEmptyArray));
                    }
                    parts.extend(
                        k.known_items
                            .iter()
                            .flat_map(|k| k.iter())
                            .filter(|&(_key, (optional, _value))| !optional)
                            .map(|(key, (_optional, value))| {
                                Type::Accessory(Accessory::HasOffsetValue(
                                    Box::new(self.key(key)),
                                    Box::new(self.to_phpstan(value)),
                                ))
                            }),
                    );
                    intersect(parts)
                }
                None if k
                    .known_items
                    .as_ref()
                    .is_some_and(|i| i.len() > ARRAY_COUNT_LIMIT) =>
                {
                    // PHPStan: as for lists above, an oversized array comes from a
                    // literal, whose items are never optional.
                    oversized_array(
                        k.known_items
                            .iter()
                            .flat_map(|i| i.iter())
                            .map(|(key, (_, v))| (Some(self.key(key)), self.to_phpstan(v))),
                    )
                }
                parameters => {
                    let mut shape = ConstArray::empty();
                    for (key, (optional, v)) in k.known_items.iter().flat_map(|k| k.iter()) {
                        if *optional {
                            shape.optional.push(shape.keys.len());
                        }
                        shape.keys.push(self.key(key));
                        shape.values.push(self.to_phpstan(v));
                    }
                    if let Some((key, value)) = parameters
                        && !key.is_never()
                    {
                        let key = self.to_phpstan(key);
                        if shape.keys.is_empty() {
                            shape.is_list = if key.is_integer().yes() {
                                Tri::Maybe
                            } else {
                                Tri::No
                            };
                        }
                        shape.unsealed = Some((key, self.to_phpstan(value)));
                    }
                    if shape.keys.is_empty() && shape.unsealed.is_some() {
                        Type::ConstArray(Box::new(shape))
                    } else {
                        let non_empty = k.non_empty
                            && !shape.keys.is_empty()
                            && shape.optional.len() == shape.keys.len();
                        let shape = finish_shape(shape);
                        if non_empty {
                            intersect(vec![shape, Type::Accessory(Accessory::NonEmptyArray)])
                        } else {
                            shape
                        }
                    }
                }
            },
        }
    }
}

fn unset_order(source: Type, keys: &[Option<Type>]) -> Type {
    match source {
        Type::ConstArray(mut shape) => {
            let (key, path) = keys.split_first().expect("an offset unset has a key");
            let Some(key) = key else {
                return Type::ConstArray(shape);
            };
            let position = shape.keys.iter().position(|k| k == key);
            if path.is_empty() {
                if let Some(i) = position {
                    shape.keys.remove(i);
                    shape.values.remove(i);
                    shape.optional = shape
                        .optional
                        .into_iter()
                        .filter(|&p| p != i)
                        .map(|p| if p > i { p - 1 } else { p })
                        .collect();
                }
            } else {
                let i = position.unwrap_or_else(|| {
                    shape.keys.push(key.clone());
                    shape.values.push(shape.unsealed.as_ref().map_or_else(
                        || Type::ConstArray(Box::new(ConstArray::empty())),
                        |(_, value)| value.clone(),
                    ));
                    shape.keys.len() - 1
                });
                shape.values[i] = unset_order(shape.values[i].clone(), path);
            }
            Type::ConstArray(shape)
        }
        Type::Union(parts) => {
            Type::Union(parts.into_iter().map(|t| unset_order(t, keys)).collect())
        }
        source => source,
    }
}

fn restore(actual: Type, source: &Type) -> Type {
    restore_metadata(actual, source, true)
}

fn callable_arguments(actual: Type, source: &Type) -> Type {
    match (actual, source) {
        (actual, Type::Union(source)) => {
            let Type::Object(name, ..) = &actual else {
                return actual;
            };
            match source
                .iter()
                .find(|s| matches!(s, Type::Object(n, ..) if n.eq_ignore_ascii_case(name)))
            {
                Some(s) => callable_arguments(actual, s),
                None => actual,
            }
        }
        (Type::Object(name, args, exact), Type::Object(source_name, source, _))
            if name.eq_ignore_ascii_case(source_name) && args.len() == source.len() =>
        {
            Type::Object(name, source.clone(), exact)
        }
        (actual, _) => actual,
    }
}

fn restore_metadata(actual: Type, source: &Type, restore_list: bool) -> Type {
    let matching = |actual: &Type, source: &[Type]| {
        source.iter().position(|s| {
            pun_phpstan::types::is_super_type_of(s, actual).yes()
                || same_shape_properties(actual, s)
                || ((matches!(actual, Type::Callable(None))
                    || matches!(actual, Type::Callable(Some(a)) if unspecified_callable(a)))
                    && matches!(s, Type::Callable(Some(_))))
        })
    };
    match (actual, source) {
        (Type::String, Type::Intersection(parts))
            if parts.iter().any(|p| {
                matches!(
                    p,
                    Type::Accessory(Accessory::ModelProperty(_) | Accessory::ViewString)
                )
            }) =>
        {
            source.clone()
        }
        (Type::Template(mut actual), Type::Template(source))
            if actual.name == source.name && actual.scope == source.scope =>
        {
            actual.argument = source.argument;
            actual.default.clone_from(&source.default);
            actual.bound = if matches!(actual.bound, Type::Mixed { .. }) {
                source.bound.clone()
            } else {
                restore_metadata(actual.bound, &source.bound, restore_list)
            };
            Type::Template(actual)
        }
        (Type::Union(actual), Type::Template(source))
            if matches!(&source.bound, Type::Benevolent(bound)
                if !(actual.len() == bound.len() && actual.iter().all(|a| bound.contains(a)))) =>
        {
            Type::Union(actual)
        }
        (actual, Type::Template(source)) => restore_metadata(
            pun_phpstan::types::remove_final_by_keyword_overrides(&actual),
            &source.bound,
            restore_list,
        ),
        (Type::Union(actual) | Type::Benevolent(actual), Type::Benevolent(source)) => {
            pun_phpstan::types::to_benevolent(restore_metadata(
                Type::Union(actual),
                &Type::Union(source.clone()),
                restore_list,
            ))
        }
        (Type::Union(mut actual), Type::Union(source)) => {
            actual.sort_by_key(|a| matching(a, source).unwrap_or(usize::MAX));
            Type::Union(
                actual
                    .into_iter()
                    .map(|a| {
                        matching(&a, source).map_or_else(
                            || a.clone(),
                            |i| restore_metadata(a.clone(), &source[i], restore_list),
                        )
                    })
                    .collect(),
            )
        }
        (actual, Type::Union(source)) => matching(&actual, source).map_or_else(
            || actual.clone(),
            |i| restore_metadata(actual.clone(), &source[i], restore_list),
        ),
        (Type::Mixed { .. }, Type::Wildcard) => Type::Wildcard,
        (Type::Mixed { explicit: inferred }, Type::Mixed { explicit }) => Type::Mixed {
            explicit: inferred || *explicit,
        },
        (
            Type::SubtractedMixed {
                explicit: inferred,
                excluded,
            },
            Type::Mixed { explicit },
        ) => Type::SubtractedMixed {
            explicit: inferred || *explicit,
            excluded,
        },
        (Type::Callable(None), source @ Type::Callable(Some(_))) => source.clone(),
        (Type::Callable(Some(actual)), source) if unspecified_callable(&actual) => {
            if matches!(source, Type::Callable(Some(_))) {
                source.clone()
            } else {
                Type::Callable(Some(actual))
            }
        }
        (Type::Object(name, actual, _), Type::Object(source_name, source, exact))
            if name.eq_ignore_ascii_case(source_name) && actual.len() == source.len() =>
        {
            Type::Object(
                name,
                actual
                    .into_iter()
                    .zip(source)
                    .map(|(a, s)| {
                        if matches!(s, Type::Benevolent(_))
                            && !pun_phpstan::types::is_super_type_of(&a, s).yes()
                        {
                            a
                        } else {
                            restore(a, s)
                        }
                    })
                    .collect(),
                *exact,
            )
        }
        (Type::Union(parts), source @ Type::ConstArray(_)) => union(
            parts
                .into_iter()
                .map(|t| restore_metadata(t, source, restore_list))
                .collect(),
        ),
        (Type::ConstArray(mut actual), Type::ConstArray(source))
            if actual.keys.iter().all(|k| source.keys.contains(k)) =>
        {
            let positions: Vec<_> = source
                .keys
                .iter()
                .enumerate()
                .filter_map(|(i, k)| actual.keys.iter().position(|a| a == k).map(|p| (i, p)))
                .collect();
            actual.values = positions
                .iter()
                .map(|(i, p)| {
                    restore_metadata(actual.values[*p].clone(), &source.values[*i], restore_list)
                })
                .collect();
            actual.optional = positions
                .iter()
                .enumerate()
                .filter_map(|(i, (_, p))| actual.optional.contains(p).then_some(i))
                .collect();
            actual.keys = positions
                .iter()
                .map(|(i, _)| source.keys[*i].clone())
                .collect();
            if restore_list
                && actual.keys.len() == source.keys.len()
                && actual.optional == source.optional
            {
                actual.is_list = source.is_list;
            } else if !restore_list {
                actual.is_list = actual
                    .is_list
                    .and(finish_shape((*actual).clone()).is_list());
            }
            actual.unsealed = match (&actual.unsealed, &source.unsealed) {
                (Some((k, v)), Some((sk, sv))) => {
                    Some((restore(k.clone(), sk), restore(v.clone(), sv)))
                }
                (None, Some((Type::Never(NeverKind::Explicit | NeverKind::NonAccepting), _))) => {
                    Some((
                        Type::Never(NeverKind::Explicit),
                        Type::Never(NeverKind::Explicit),
                    ))
                }
                _ => actual.unsealed,
            };
            Type::ConstArray(actual)
        }
        (Type::Array(k, v), Type::Array(sk, sv) | Type::Iterable(sk, sv)) => {
            Type::array(restore(*k, sk), restore(*v, sv))
        }
        (Type::Iterable(k, v), Type::Array(sk, sv) | Type::Iterable(sk, sv)) => {
            Type::Iterable(Box::new(restore(*k, sk)), Box::new(restore(*v, sv)))
        }
        (Type::Intersection(parts), source) => {
            // an array narrowed to hold an offset keeps its own key and value types: `array_key_exists()` leaves an
            // implicit mixed where the declared `array<mixed>` says explicit
            let holds_offset = parts
                .iter()
                .any(|p| matches!(p, Type::Accessory(Accessory::HasOffsetValue(..))));
            intersect(
                parts
                    .into_iter()
                    .map(|t| match t {
                        Type::Array(k, v)
                            if holds_offset && matches!(*v, Type::Mixed { explicit: false }) =>
                        {
                            Type::Array(k, v)
                        }
                        t => restore_metadata(t, source, restore_list),
                    })
                    .collect(),
            )
        }
        (Type::Mixed { .. }, source @ (Type::Intersection(_) | Type::ConstArray(_)))
            if source.is_array().yes() && source.is_callable().yes() =>
        {
            source.clone()
        }
        (actual @ Type::ConstArray(_), source @ Type::Intersection(parts))
            if source.is_array().yes() && source.is_callable().yes() =>
        {
            let actual = parts.iter().fold(actual, |actual, source| {
                restore_metadata(actual, source, restore_list)
            });
            intersect(
                std::iter::once(actual)
                    .chain(
                        parts
                            .iter()
                            .filter(|part| matches!(part, Type::Callable(_)))
                            .cloned(),
                    )
                    .collect(),
            )
        }
        (actual @ Type::Array(..), source @ Type::Intersection(_))
            if source.is_array().yes() && source.is_callable().yes() =>
        {
            intersect(vec![actual, source.clone()])
        }
        (actual, Type::Intersection(parts)) => parts.iter().fold(actual, |actual, source| {
            restore_metadata(actual, source, restore_list)
        }),
        (Type::ObjectShape(mut actual), Type::ObjectShape(source)) => {
            actual.sort_by_key(|(name, ..)| {
                source
                    .iter()
                    .position(|(s, ..)| s == name)
                    .unwrap_or(usize::MAX)
            });
            Type::ObjectShape(actual)
        }
        (actual, _) => actual,
    }
}

fn same_shape_properties(a: &Type, b: &Type) -> bool {
    fn names(t: &Type) -> Option<Vec<&str>> {
        match t {
            Type::ObjectShape(props) => {
                let mut names: Vec<&str> = props.iter().map(|(n, ..)| n.as_str()).collect();
                names.sort_unstable();
                Some(names)
            }
            Type::Intersection(parts) => parts.iter().find_map(names),
            _ => None,
        }
    }
    names(a).is_some_and(|a| names(b) == Some(a))
}

fn unspecified_callable(s: &Signature) -> bool {
    matches!(s.params.as_slice(), [p] if p.name.is_empty() && !p.by_ref && p.variadic && p.optional && p.ty == mixed())
        && s.ret == mixed()
        && s.templates.is_empty()
}

fn explicit_mixed(t: Type) -> Type {
    if matches!(t, Type::Mixed { .. }) {
        Type::Mixed { explicit: true }
    } else {
        t
    }
}

fn inferred_argument(t: &Type) -> Type {
    inferred_argument_in(t, &[], &|_| false)
}

fn inferred_argument_in(t: &Type, owned: &[Template], kept: &dyn Fn(&Template) -> bool) -> Type {
    match t {
        Type::Template(t) => Type::Template(Box::new(Template {
            bound: inferred_argument_in(&t.bound, owned, kept),
            default: t
                .default
                .as_ref()
                .map(|t| inferred_argument_in(t, owned, kept)),
            argument: t.scope != "anonymous function"
                && !owned.iter().any(|o| o.name == t.name && o.scope == t.scope)
                && !kept(t),
            ..(**t).clone()
        })),
        Type::Callable(Some(s)) | Type::Closure(s) => {
            let owned: Vec<_> = owned.iter().chain(&s.templates).cloned().collect();
            t.traverse(&|t| inferred_argument_in(t, &owned, kept))
        }
        t => t.traverse(&|t| inferred_argument_in(t, owned, kept)),
    }
}

fn literal_elements<'e, 'arena>(
    e: &'e Expression<'arena>,
) -> Option<&'e TokenSeparatedSequence<'arena, ArrayElement<'arena>>> {
    match super::flow::unparen(e) {
        Expression::Array(a) => Some(&a.elements),
        Expression::LegacyArray(a) => Some(&a.elements),
        _ => None,
    }
}

fn array_key(t: Type) -> Option<Type> {
    Some(match t {
        Type::ConstInt(_) => t,
        Type::ConstString(s) => match std::str::from_utf8(&s)
            .ok()
            .and_then(|s| s.parse::<i64>().ok())
        {
            Some(i) if i.to_string().as_bytes() == s => Type::ConstInt(i),
            _ => Type::ConstString(s),
        },
        Type::ConstBool(b) => Type::ConstInt(i64::from(b)),
        Type::Null => Type::ConstString(Vec::new()),
        Type::ConstFloat(f) if f >= i64::MIN as f64 && f < -(i64::MIN as f64) => {
            Type::ConstInt(f.trunc() as i64)
        }
        _ => return None,
    })
}

fn finish_shape(shape: ConstArray) -> Type {
    let mut builder = pun_phpstan::types::ShapeBuilder::new();
    for (i, (k, v)) in shape.keys.iter().zip(&shape.values).enumerate() {
        builder.set(Some(k.clone()), v.clone(), shape.optional.contains(&i));
    }
    if let Some((k, v)) = shape.unsealed {
        builder.make_unsealed(k, v);
    }
    builder.get()
}

/// The spans of the `$value::class` fetches in `program`: a class name the fetch reads from an expression, not from a
/// name, `self`, `static` or `parent`.
pub(in super::super) fn literal_class_names(program: &Program) -> HashSet<Span> {
    struct Fetches(HashSet<Span>);
    impl<'ast, 'arena> MutWalker<'ast, 'arena, ()> for Fetches {
        fn walk_in_class_constant_access(
            &mut self,
            fetch: &'ast ClassConstantAccess<'arena>,
            (): &mut (),
        ) {
            let dynamic = !matches!(
                fetch.class.unparenthesized(),
                Expression::Identifier(_)
                    | Expression::Self_(_)
                    | Expression::Static(_)
                    | Expression::Parent(_)
            );
            if dynamic
                && matches!(&fetch.constant, ClassLikeConstantSelector::Identifier(name) if name.value.eq_ignore_ascii_case(b"class"))
            {
                self.0.insert(fetch.span());
            }
        }
    }
    let mut fetches = Fetches(HashSet::new());
    fetches.walk_program(program, &mut ());
    fetches.0
}

#[cfg(test)]
mod never_identity_tests {
    use std::collections::HashMap;
    use std::path::Path;

    use mago_codex::ttype::{get_explicit_never, get_never, get_non_accepting_never};
    use mago_word::{empty_word, word};
    use serde_json::Value;

    #[test]
    fn source_owned_bottom_metadata_round_trips_through_public_dump_types() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/never-identity");
        let file = root.join("conversion.php");
        let oracle: Value =
            serde_json::from_slice(&std::fs::read(root.join("expected-phpstan.json")).unwrap())
                .unwrap();
        let project = crate::Project::new(vec![file.clone()], Vec::new());
        let (mut codebase, sources) = crate::codebase::build(&project, None).unwrap();
        let mut expected = Vec::new();
        for (name, kind, ty) in [
            ("implicitValue", "implicit", get_never()),
            ("explicitValue", "explicit", get_explicit_never()),
            (
                "nonacceptingValue",
                "nonaccepting",
                get_non_accepting_never(),
            ),
        ] {
            let metadata = codebase
                .function_likes
                .get_mut(&(empty_word(), word(name.to_ascii_lowercase())))
                .unwrap();
            metadata.return_type_metadata.as_mut().unwrap().type_union = ty;
            expected.push(format!(
                "Dumped type: {}",
                oracle["types"][kind]["description"].as_str().unwrap()
            ));
        }
        let checks = crate::rules::Checks::of(
            &project,
            &codebase,
            crate::rules::Natives::load(project.php_version.id()),
        );
        let (errors, _) =
            crate::rules::check_file(&file, &codebase, &checks, &HashMap::new(), &sources);
        let actual: Vec<_> = errors
            .into_iter()
            .map(|error| {
                assert_eq!(error.identifier.as_deref(), Some("phpstan.dumpType"));
                error.message
            })
            .collect();
        assert_eq!(actual, expected);
    }
}

#[cfg(test)]
mod callable_metadata_tests {
    use super::*;

    #[test]
    fn erased_callable_metadata_retains_signatures_not_replaced_values() {
        let concrete = Type::Callable(Some(Box::new(Signature {
            params: vec![Param {
                name: String::new(),
                ty: Type::Int,
                optional: false,
                by_ref: false,
                variadic: false,
            }],
            ret: Type::String,
            templates: vec![],
            is_static: Tri::Maybe,
        })));
        let source = Type::Union(vec![concrete.clone(), Type::Null]);
        let erased = Type::Callable(Some(Box::new(Signature {
            params: vec![Param {
                name: String::new(),
                ty: mixed(),
                optional: true,
                by_ref: false,
                variadic: true,
            }],
            ret: mixed(),
            templates: vec![],
            is_static: Tri::Maybe,
        })));
        assert_eq!(restore(erased, &source), concrete);
        assert_eq!(restore(Type::Callable(None), &source), concrete);
        assert_eq!(restore(Type::Int, &source), Type::Int);
        assert_eq!(
            restore(Type::ConstBool(false), &source),
            Type::ConstBool(false)
        );
    }
}
