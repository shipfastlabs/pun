//! Larastan 3.14's ArrGetDynamicStaticMethodReturnTypeExtension over ArrKeyLookup: `Arr::get()` and `Arr::pull()`
//! follow a key through the array as Arr::get() does, the literal key first, then its "dot" path.

use mago_analyzer::plugin::context::{InvocationInfo, ProviderContext};
use mago_analyzer::plugin::provider::method::{MethodReturnTypeProvider, MethodTarget};
use mago_analyzer::plugin::provider::{Provider, ProviderMeta};
use mago_codex::metadata::CodebaseMetadata;
use mago_codex::ttype::atomic::TAtomic;
use mago_codex::ttype::atomic::array::TArray;
use mago_codex::ttype::atomic::array::key::ArrayKey;
use mago_codex::ttype::atomic::object::TObject;
use mago_codex::ttype::union::TUnion;
use mago_codex::ttype::{get_mixed, get_null};
use mago_span::HasSpan;
use mago_syntax::cst::*;
use pun_phpstan::types::{Tri, Type};

use super::helpers;

static META: ProviderMeta = ProviderMeta::new(
    "pun-larastan-arr",
    "pun-larastan-arr",
    "Larastan's Arr::get()",
);

const ARR: &[u8] = b"Illuminate\\Support\\Arr";

pub(crate) struct ArrTypes;

impl Provider for ArrTypes {
    fn meta() -> &'static ProviderMeta {
        &META
    }
}

impl MethodReturnTypeProvider for ArrTypes {
    fn targets() -> &'static [MethodTarget] {
        static TARGETS: [MethodTarget; 2] = [
            MethodTarget::exact(ARR, b"get"),
            MethodTarget::exact(ARR, b"pull"),
        ];
        &TARGETS
    }

    /// ArrPullParameterOutTypeExtension: the array `Arr::pull()` leaves behind.
    fn get_parameter_unset_offset(
        &self,
        context: &ProviderContext<'_, '_, '_>,
        method: &[u8],
        invocation: &InvocationInfo<'_, '_, '_>,
        parameter: &[u8],
    ) -> Option<TUnion> {
        if !method.eq_ignore_ascii_case(b"pull") || parameter != b"$array" {
            return None;
        }
        let array = context.get_expression_type(invocation.get_argument(0, &[b"array"])?)?;
        if !array.types.iter().all(|a| matches!(a, TAtomic::Array(_))) {
            return None;
        }
        let key = context.get_expression_type(invocation.get_argument(1, &[b"key"])?)?;
        // Arr::forget() may remove a "dot" path instead of the literal key
        let lookups = find(context.codebase(), array, key)?;
        if lookups.iter().any(|candidates| candidates.len() > 1) {
            return None;
        }
        // unset() on a list mishandles numeric strings like '0', so the integer key is passed instead
        Some(TUnion::from_vec(
            key.types
                .iter()
                .map(|a| match a.get_literal_string_value() {
                    Some(s) => string_key(&String::from_utf8_lossy(s)).to_atomic(),
                    None => a.clone(),
                })
                .collect(),
        ))
    }

    fn get_return_type(
        &self,
        context: &ProviderContext<'_, '_, '_>,
        _class: &[u8],
        _method: &[u8],
        invocation: &InvocationInfo<'_, '_, '_>,
    ) -> Option<TUnion> {
        let codebase = context.codebase();
        let array = context.get_expression_type(invocation.get_argument(0, &[b"array"])?)?;
        let key = context.get_expression_type(invocation.get_argument(1, &[b"key"])?)?;
        let lookups = find(codebase, array, key)?;
        let mut types = Vec::new();
        let mut may_miss = false;
        for candidates in lookups {
            let mut exists = Tri::No;
            for Lookup { found, value, .. } in candidates {
                if !found.no() {
                    types.push(value);
                }
                exists = exists.or(found);
            }
            may_miss = may_miss || !exists.yes();
        }
        if may_miss {
            // Arr::get() returns value($default), which calls a Closure default.
            types.push(match invocation.get_argument(2, &[b"default"]) {
                None => get_null(),
                Some(default) => {
                    helpers::call_callables(codebase, context.get_expression_type(default)?)
                }
            });
        }
        Some(helpers::union(codebase, types))
    }
}

/// A key Arr::get() looks up as written: a literal integer or string, or any integer.
#[derive(Clone)]
pub(super) enum Key {
    Int(i64),
    Str(String),
    AnyInt,
}

impl Key {
    /// The key an array stores it under: a canonical decimal integer string such as `'0'` is an integer.
    fn array_key(&self) -> Option<ArrayKey> {
        match self {
            Key::Int(i) => Some(ArrayKey::Integer(*i)),
            Key::Str(s) => Some(string_key(s)),
            Key::AnyInt => None,
        }
    }
}

/// ArrKeyLookup::find(): for each possible key, the lookups Arr::get() may take, the literal key then its "dot" path
/// unless the literal key always exists, each whether it finds a value and the value it reads. `None` when the key is
/// neither an integer nor a constant string.
pub(super) fn find(
    codebase: &CodebaseMetadata,
    array: &TUnion,
    key: &TUnion,
) -> Option<Vec<Vec<Lookup>>> {
    if !key.types.is_empty() && key.types.iter().all(TAtomic::is_int) {
        let keys = match key
            .types
            .iter()
            .map(TAtomic::get_literal_int_value)
            .collect::<Option<Vec<_>>>()
        {
            Some(ints) if ints.len() == 1 => vec![Key::Int(ints[0])],
            _ => vec![Key::AnyInt],
        };
        return Some(vec![vec![lookup(codebase, array, &keys)]]);
    }
    let strings = key
        .types
        .iter()
        .map(|a| {
            a.get_literal_string_value()
                .map(|v| String::from_utf8_lossy(v).into_owned())
        })
        .collect::<Option<Vec<_>>>()
        .filter(|s| !s.is_empty())?;
    Some(
        strings
            .into_iter()
            .map(|value| {
                let literal = lookup(codebase, array, &[Key::Str(value.clone())]);
                if literal.found.yes() || !value.contains('.') {
                    vec![literal]
                } else {
                    let path: Vec<Key> =
                        value.split('.').map(|s| Key::Str(s.to_string())).collect();
                    vec![literal, lookup(codebase, array, &path)]
                }
            })
            .collect(),
    )
}

/// A literal string key as an array casts it: a canonical decimal integer string such as `'0'` is an integer.
fn string_key(s: &str) -> ArrayKey {
    let canonical = s == "0"
        || s.strip_prefix('-')
            .unwrap_or(s)
            .bytes()
            .next()
            .is_some_and(|b| (b'1'..=b'9').contains(&b))
            && s.strip_prefix('-')
                .unwrap_or(s)
                .bytes()
                .all(|b| b.is_ascii_digit());
    match s.parse::<i64>() {
        Ok(i) if canonical => ArrayKey::Integer(i),
        _ => ArrayKey::String(mago_word::word(s.as_bytes())),
    }
}

/// One lookup: whether it finds a value, the value it reads, and its first missing access (the array it reads and
/// the key), as ArrKeyLookup::lookup() returns the access.
pub(super) struct Lookup {
    pub(super) found: Tri,
    value: TUnion,
    pub(super) missing: Option<(TUnion, Key)>,
}

/// ArrKeyLookup::lookup(): whether every key exists in turn, and the value the last key read.
fn lookup(codebase: &CodebaseMetadata, array: &TUnion, keys: &[Key]) -> Lookup {
    let mut found = Tri::Yes;
    let mut value = array.clone();
    for key in keys {
        found = found.and(key_exists(codebase, &value, key));
        if found.no() {
            return Lookup {
                found,
                value: get_mixed(),
                missing: Some((value, key.clone())),
            };
        }
        value = offset_value(codebase, &value, key);
    }
    Lookup {
        found,
        value,
        missing: None,
    }
}

/// ArrKeyExistenceRule: when no lookup can find a value, the missing access of each key's last lookup (its "dot" path
/// when it has one), for PHPStan's offset rule to report.
pub(super) fn missing(
    codebase: &CodebaseMetadata,
    array: &TUnion,
    key: &TUnion,
) -> Vec<(TUnion, Key)> {
    let lookups = find(codebase, array, key).unwrap_or_default();
    if lookups.iter().flatten().any(|l| !l.found.no()) {
        return Vec::new();
    }
    lookups
        .into_iter()
        .filter_map(|candidates| candidates.into_iter().last()?.missing)
        .collect()
}

/// ArrKeyLookup::keyExists(): Arr::get() reads arrays and ArrayAccess objects, never string offsets:
/// `$type->isArray()->and($type->hasOffsetValueType($key))->or(ArrayAccess's isSuperTypeOf($type)->and(...))`.
fn key_exists(codebase: &CodebaseMetadata, ty: &TUnion, key: &Key) -> Tri {
    let has = Tri::extreme_identity(ty.types.iter().map(|a| member(codebase, a, key).0));
    let is_array = Tri::extreme_identity(ty.types.iter().map(|a| match a {
        TAtomic::Array(_) => Tri::Yes,
        TAtomic::Mixed(_) => Tri::Maybe,
        _ => Tri::No,
    }));
    let array_access = Tri::extreme_identity(ty.types.iter().map(|a| match a {
        TAtomic::Object(TObject::Named(n)) => {
            Tri::from(codebase.is_instance_of(n.name.as_bytes(), b"ArrayAccess"))
        }
        TAtomic::Object(_) | TAtomic::Mixed(_) => Tri::Maybe,
        _ => Tri::No,
    }));
    is_array.and(has).or(array_access.and(has))
}

/// The value `$value[$key]` reads: the union over the members that may hold the key.
fn offset_value(codebase: &CodebaseMetadata, ty: &TUnion, key: &Key) -> TUnion {
    let values: Vec<TUnion> = (ty.types.iter())
        .map(|a| member(codebase, a, key))
        .filter(|(has, _)| !has.no())
        .filter_map(|(_, value)| value)
        .collect();
    if values.is_empty() {
        get_mixed()
    } else {
        helpers::union(codebase, values)
    }
}

/// `hasOffsetValueType()` and `getOffsetValueType()` of one member.
fn member(codebase: &CodebaseMetadata, atomic: &TAtomic, key: &Key) -> (Tri, Option<TUnion>) {
    match atomic {
        TAtomic::Array(TArray::Keyed(k)) => {
            let known = k.known_items.as_deref();
            match key.array_key() {
                Some(literal) => {
                    if let Some((optional, value)) = known.and_then(|items| items.get(&literal)) {
                        return (
                            if *optional { Tri::Maybe } else { Tri::Yes },
                            Some(value.clone()),
                        );
                    }
                    match &k.parameters {
                        Some((keys, value)) if key_fits(keys, &literal) => {
                            (Tri::Maybe, Some((**value).clone()))
                        }
                        _ => (Tri::No, None),
                    }
                }
                None => {
                    let mut values: Vec<TUnion> =
                        (known.into_iter().flat_map(|items| items.iter()))
                            .filter(|(k, _)| matches!(k, ArrayKey::Integer(_)))
                            .map(|(_, (_, value))| value.clone())
                            .collect();
                    if let Some((keys, value)) = &k.parameters
                        && keys
                            .types
                            .iter()
                            .any(|a| a.is_int() || a.is_mixed() || is_array_key(a))
                    {
                        values.push((**value).clone());
                    }
                    if values.is_empty() {
                        (Tri::No, None)
                    } else {
                        (Tri::Maybe, Some(helpers::union(codebase, values)))
                    }
                }
            }
        }
        TAtomic::Array(TArray::List(l)) => {
            let known = l.known_elements.as_deref();
            match key.array_key() {
                Some(ArrayKey::Integer(i)) => {
                    if let Some((optional, value)) =
                        usize::try_from(i).ok().and_then(|i| known?.get(&i))
                    {
                        return (
                            if *optional { Tri::Maybe } else { Tri::Yes },
                            Some(value.clone()),
                        );
                    }
                    if l.element_type.is_never() || i < 0 {
                        (Tri::No, None)
                    } else {
                        (Tri::Maybe, Some((*l.element_type).clone()))
                    }
                }
                Some(_) => (Tri::No, None),
                None => {
                    let mut values: Vec<TUnion> =
                        (known.into_iter().flat_map(|items| items.values()))
                            .map(|(_, value)| value.clone())
                            .collect();
                    if !l.element_type.is_never() {
                        values.push((*l.element_type).clone());
                    }
                    if values.is_empty() {
                        (Tri::No, None)
                    } else {
                        (Tri::Maybe, Some(helpers::union(codebase, values)))
                    }
                }
            }
        }
        TAtomic::Object(TObject::Named(n))
            if codebase.is_instance_of(n.name.as_bytes(), b"ArrayAccess") =>
        {
            (
                Tri::Maybe,
                Some(
                    super::method_type(codebase, n.name.as_bytes(), n, b"offsetGet", None)
                        .unwrap_or_else(get_mixed),
                ),
            )
        }
        TAtomic::Mixed(_) => (Tri::Maybe, Some(get_mixed())),
        _ => (Tri::No, None),
    }
}

fn is_array_key(atomic: &TAtomic) -> bool {
    matches!(
        atomic,
        TAtomic::Scalar(mago_codex::ttype::atomic::scalar::TScalar::ArrayKey)
    )
}

/// Whether an unsealed or generic array's key type may hold `key`.
fn key_fits(keys: &TUnion, key: &ArrayKey) -> bool {
    keys.types.iter().any(|a| {
        a.is_mixed()
            || is_array_key(a)
            || match key {
                ArrayKey::Integer(i) => a.get_literal_int_value().map_or(a.is_int(), |v| v == *i),
                ArrayKey::String(s) => a
                    .get_literal_string_value()
                    .map_or(a.is_string(), |v| v == s.as_bytes()),
                _ => false,
            }
    })
}

/// `Node\Expr\StaticCall::getArg()`: the argument named `name`, or the positional one at `position`.
fn argument<'a, 'arena>(
    arguments: &'a ArgumentList<'arena>,
    position: usize,
    name: &[u8],
) -> Option<&'a Expression<'arena>> {
    arguments
        .arguments
        .iter()
        .enumerate()
        .find_map(|(i, arg)| match arg {
            Argument::Named(n) if n.name.value == name => Some(n.value),
            Argument::Positional(p) if p.ellipsis.is_none() && i == position => Some(p.value),
            _ => None,
        })
}

fn get_or_pull<'a>(call: &'a StaticMethodCall<'_>) -> Option<&'a [u8]> {
    let ClassLikeMemberSelector::Identifier(m) = &call.method else {
        return None;
    };
    (m.value.eq_ignore_ascii_case(b"get") || m.value.eq_ignore_ascii_case(b"pull"))
        .then_some(m.value)
}

/// The arguments ArrKeyExistenceRule reads the types of, for the checker to record: those of `Arr::get()` and
/// `Arr::pull()` only.
pub(super) fn checked_arguments<'a, 'arena>(
    call: &'a StaticMethodCall<'arena>,
    names: &mago_names::ResolvedNames<'arena>,
) -> Vec<&'a Expression<'arena>> {
    let Expression::Identifier(id) = call.class else {
        return Vec::new();
    };
    if get_or_pull(call).is_none() || !names.get(&id.span()).eq_ignore_ascii_case(ARR) {
        return Vec::new();
    }
    [
        argument(&call.argument_list, 0, b"array"),
        argument(&call.argument_list, 1, b"key"),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// Larastan 3.14's ArrKeyExistenceRule: on an `Arr::get()` or `Arr::pull()` whose key no lookup can find, PHPStan's
/// offset rule reports each key's missing access.
pub(super) fn key_existence<'arena>(
    c: &mut super::super::Checker<'_, 'arena>,
    call: &StaticMethodCall<'arena>,
) {
    let Expression::Identifier(id) = call.class else {
        return;
    };
    let Some(method) = get_or_pull(call) else {
        return;
    };
    let class = c.resolved_span(id.span());
    // A subclass may override the method.
    if (c
        .codebase
        .get_declaring_method_class(class.as_bytes(), method))
    .is_none_or(|declaring| !declaring.as_bytes().eq_ignore_ascii_case(ARR))
    {
        return;
    }
    let (Some(array), Some(key)) = (
        argument(&call.argument_list, 0, b"array")
            .and_then(|a| c.type_of(a))
            .cloned(),
        argument(&call.argument_list, 1, b"key")
            .and_then(|k| c.type_of(k))
            .cloned(),
    ) else {
        return;
    };
    for (holder, key) in missing(c.codebase, &array, &key) {
        let dim = match key {
            Key::Int(i) => Type::ConstInt(i),
            Key::Str(s) => Type::ConstString(s.into_bytes()),
            Key::AnyInt => Type::Int,
        };
        let holder = c.to_phpstan(&holder);
        if let Some(message) = super::super::types::missing_offset(c, holder, &dim) {
            c.report(call, "offsetAccess.notFound", message, None);
        }
    }
}
