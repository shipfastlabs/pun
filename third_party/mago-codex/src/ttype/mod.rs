use std::borrow::Cow;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;

use mago_word::Word;
use mago_word::word;

use crate::metadata::CodebaseMetadata;
use crate::metadata::class_like::ClassLikeMetadata;
use crate::misc::GenericParent;
use crate::ttype::atomic::TAtomic;
use crate::ttype::atomic::array::TArray;
use crate::ttype::atomic::array::key::ArrayKey;
use crate::ttype::atomic::array::keyed::KnownItems;
use crate::ttype::atomic::array::keyed::TKeyedArray;
use crate::ttype::atomic::array::list::TList;
use crate::ttype::atomic::generic::TGenericParameter;
use crate::ttype::atomic::mixed::TMixed;
use crate::ttype::atomic::object::TObject;
use crate::ttype::atomic::object::named::TNamedObject;
use crate::ttype::atomic::scalar::TScalar;
use crate::ttype::atomic::scalar::class_like_string::TClassLikeString;
use crate::ttype::atomic::scalar::class_like_string::TClassLikeStringKind;
use crate::ttype::atomic::scalar::int::TInteger;
use crate::ttype::atomic::scalar::string::TString;
use crate::ttype::atomic::scalar::string::TStringCasing;
use crate::ttype::comparator::ComparisonResult;
use crate::ttype::comparator::union_comparator;
use crate::ttype::expander::StaticClassType;
use crate::ttype::expander::TypeExpansionOptions;
use crate::ttype::flags::UnionFlags;
use crate::ttype::resolution::TypeResolutionContext;
use crate::ttype::shared::ARRAYKEY_ATOMIC;
use crate::ttype::shared::BOOL_ATOMIC;
use crate::ttype::shared::CALLABLE_STRING_ATOMIC;
use crate::ttype::shared::CLASS_STRING_ATOMIC;
use crate::ttype::shared::CLOSED_RESOURCE_ATOMIC;
use crate::ttype::shared::EMPTY_ATOMIC_SLICE;
use crate::ttype::shared::EMPTY_KEYED_ARRAY_ATOMIC;
use crate::ttype::shared::EMPTY_SCALAR_ATOMIC_SLICE;
use crate::ttype::shared::EMPTY_STRING_ATOMIC;
use crate::ttype::shared::FALSE_ATOMIC;
use crate::ttype::shared::FLOAT_ATOMIC;
use crate::ttype::shared::INT_ATOMIC;
use crate::ttype::shared::INT_FLOAT_ATOMIC_SLICE;
use crate::ttype::shared::INT_STRING_ATOMIC_SLICE;
use crate::ttype::shared::ISSET_FROM_LOOP_MIXED_ATOMIC;
use crate::ttype::shared::LOWERCASE_CALLABLE_STRING_ATOMIC;
use crate::ttype::shared::LOWERCASE_STRING_ATOMIC;
use crate::ttype::shared::MINUS_ONE_INT_ATOMIC;
use crate::ttype::shared::MIXED_ATOMIC;
use crate::ttype::shared::MIXED_CALLABLE_ATOMIC;
use crate::ttype::shared::MIXED_CLOSURE_ATOMIC;
use crate::ttype::shared::MIXED_ITERABLE_ATOMIC;
use crate::ttype::shared::NEGATIVE_INT_ATOMIC;
use crate::ttype::shared::NEVER_ATOMIC;
use crate::ttype::shared::NON_EMPTY_LOWERCASE_STRING_ATOMIC;
use crate::ttype::shared::NON_EMPTY_STRING_ATOMIC;
use crate::ttype::shared::NON_EMPTY_UNSPECIFIED_LITERAL_STRING_ATOMIC;
use crate::ttype::shared::NON_EMPTY_UPPERCASE_STRING_ATOMIC;
use crate::ttype::shared::NON_NEGATIVE_INT_ATOMIC;
use crate::ttype::shared::NON_POSITIVE_INT_ATOMIC;
use crate::ttype::shared::NULL_ATOMIC;
use crate::ttype::shared::NULL_FLOAT_ATOMIC_SLICE;
use crate::ttype::shared::NULL_INT_ATOMIC_SLICE;
use crate::ttype::shared::NULL_OBJECT_ATOMIC_SLICE;
use crate::ttype::shared::NULL_SCALAR_ATOMIC_SLICE;
use crate::ttype::shared::NULL_STRING_ATOMIC_SLICE;
use crate::ttype::shared::NUMERIC_ATOMIC;
use crate::ttype::shared::NUMERIC_STRING_ATOMIC;
use crate::ttype::shared::NUMERIC_TRUTHY_STRING_ATOMIC;
use crate::ttype::shared::OBJECT_ATOMIC;
use crate::ttype::shared::ONE_INT_ATOMIC;
use crate::ttype::shared::OPEN_RESOURCE_ATOMIC;
use crate::ttype::shared::PLACEHOLDER_ATOMIC;
use crate::ttype::shared::POSITIVE_INT_ATOMIC;
use crate::ttype::shared::RESOURCE_ATOMIC;
use crate::ttype::shared::SCALAR_ATOMIC;
use crate::ttype::shared::SIGNUM_RESULT_SLICE;
use crate::ttype::shared::STRING_ATOMIC;
use crate::ttype::shared::TRUE_ATOMIC;
use crate::ttype::shared::TRUTHY_LOWERCASE_STRING_ATOMIC;
use crate::ttype::shared::TRUTHY_MIXED_ATOMIC;
use crate::ttype::shared::TRUTHY_STRING_ATOMIC;
use crate::ttype::shared::TRUTHY_UPPERCASE_STRING_ATOMIC;
use crate::ttype::shared::UNSPECIFIED_LITERAL_FLOAT_ATOMIC;
use crate::ttype::shared::UNSPECIFIED_LITERAL_INT_ATOMIC;
use crate::ttype::shared::UNSPECIFIED_LITERAL_STRING_ATOMIC;
use crate::ttype::shared::UPPERCASE_CALLABLE_STRING_ATOMIC;
use crate::ttype::shared::UPPERCASE_STRING_ATOMIC;
use crate::ttype::shared::VOID_ATOMIC;
use crate::ttype::shared::ZERO_INT_ATOMIC;
use crate::ttype::template::TemplateResult;
use crate::ttype::template::inferred_type_replacer;
use crate::ttype::union::TUnion;

pub mod atomic;
pub mod builder;
pub mod cast;
pub mod combination;
pub mod combiner;
pub mod comparator;
pub mod display;
pub mod error;
pub mod expander;
pub mod flags;
pub(crate) mod initializer;
mod read;
pub mod resolution;
pub mod shared;
pub mod template;
pub mod union;

pub use read::intersect_read_types;

/// A reference to a type in the type system, which can be either a union or an atomic type.
#[derive(Clone, Copy, Debug)]
pub enum TypeRef<'ty> {
    Union(&'ty TUnion),
    Atomic(&'ty TAtomic),
}

/// A trait to be implemented by all types in the type system.
pub trait TType {
    /// Returns a vector of child type nodes that this type contains.
    fn get_child_nodes(&self) -> Vec<TypeRef<'_>> {
        let mut children = Vec::new();
        self.append_child_nodes(&mut children);
        children
    }

    /// Appends direct children without allocating a separate vector.
    fn append_child_nodes<'types>(&'types self, _children: &mut Vec<TypeRef<'types>>) {}

    /// Returns a vector of all child type nodes, including nested ones.
    fn get_all_child_nodes(&self) -> Vec<TypeRef<'_>> {
        let mut child_nodes = self.get_child_nodes();
        let mut all_child_nodes = Vec::with_capacity(16);

        while let Some(child_node) = child_nodes.pop() {
            match child_node {
                TypeRef::Union(union) => union.append_child_nodes(&mut child_nodes),
                TypeRef::Atomic(atomic) => atomic.append_child_nodes(&mut child_nodes),
            }
            all_child_nodes.push(child_node);
        }

        all_child_nodes
    }

    /// Checks child type nodes in depth-first order, stopping at the first match.
    fn any_child_node(&self, mut predicate: impl FnMut(TypeRef<'_>) -> bool) -> bool
    where
        Self: Sized,
    {
        let mut child_nodes = self.get_child_nodes();

        while let Some(child_node) = child_nodes.pop() {
            if predicate(child_node) {
                return true;
            }

            match child_node {
                TypeRef::Union(union) => union.append_child_nodes(&mut child_nodes),
                TypeRef::Atomic(atomic) => atomic.append_child_nodes(&mut child_nodes),
            }
        }

        false
    }

    /// Checks if this type can have intersection types (`&B&S`).
    fn can_be_intersected(&self) -> bool {
        false
    }

    /// Returns a slice of the additional intersection types (`&B&S`), if any. Contains boxed atomic types.
    fn get_intersection_types(&self) -> Option<&[TAtomic]> {
        None
    }

    /// Returns a mutable slice of the additional intersection types (`&B&S`), if any. Contains boxed atomic types.
    fn get_intersection_types_mut(&mut self) -> Option<&mut Vec<TAtomic>> {
        None
    }

    /// Checks if this type has intersection types.
    fn has_intersection_types(&self) -> bool {
        false
    }

    /// Adds an intersection type to this type.
    ///
    /// Returns `true` if the intersection type was added successfully,
    ///  or `false` if this type does not support intersection types.
    fn add_intersection_type(&mut self, _intersection_type: TAtomic) -> bool {
        false
    }

    fn needs_population(&self) -> bool {
        false
    }

    fn is_expandable(&self) -> bool {
        false
    }

    /// Returns true if this type has complex structure that benefits from
    /// multiline formatting when used as a generic parameter.
    fn is_complex(&self) -> bool {
        false
    }

    /// Return a human-readable atom for this type, which is
    /// suitable for use in error messages or debugging.
    ///
    /// The resulting identifier must be unique for the type,
    /// but it does not have to be globally unique.
    fn get_id(&self) -> Word;

    fn get_pretty_id(&self) -> Word {
        self.get_pretty_id_with_indent(0)
    }

    fn get_pretty_id_with_indent(&self, _indent: usize) -> Word {
        self.get_id()
    }
}

/// Implements the `TType` trait for `TypeRef`.
impl<'ty> TType for TypeRef<'ty> {
    fn get_child_nodes(&self) -> Vec<TypeRef<'ty>> {
        match self {
            TypeRef::Union(ttype) => ttype.get_child_nodes(),
            TypeRef::Atomic(ttype) => ttype.get_child_nodes(),
        }
    }

    fn append_child_nodes<'types>(&'types self, children: &mut Vec<TypeRef<'types>>) {
        match self {
            TypeRef::Union(ttype) => ttype.append_child_nodes(children),
            TypeRef::Atomic(ttype) => ttype.append_child_nodes(children),
        }
    }

    fn can_be_intersected(&self) -> bool {
        match self {
            TypeRef::Union(ttype) => ttype.can_be_intersected(),
            TypeRef::Atomic(ttype) => ttype.can_be_intersected(),
        }
    }

    fn get_intersection_types(&self) -> Option<&[TAtomic]> {
        match self {
            TypeRef::Union(ttype) => ttype.get_intersection_types(),
            TypeRef::Atomic(ttype) => ttype.get_intersection_types(),
        }
    }

    fn has_intersection_types(&self) -> bool {
        match self {
            TypeRef::Union(ttype) => ttype.has_intersection_types(),
            TypeRef::Atomic(ttype) => ttype.has_intersection_types(),
        }
    }

    fn needs_population(&self) -> bool {
        match self {
            TypeRef::Union(ttype) => ttype.needs_population(),
            TypeRef::Atomic(ttype) => ttype.needs_population(),
        }
    }

    fn is_expandable(&self) -> bool {
        match self {
            TypeRef::Union(ttype) => ttype.is_expandable(),
            TypeRef::Atomic(ttype) => ttype.is_expandable(),
        }
    }

    fn is_complex(&self) -> bool {
        match self {
            TypeRef::Union(ttype) => ttype.is_complex(),
            TypeRef::Atomic(ttype) => ttype.is_complex(),
        }
    }

    fn get_id(&self) -> Word {
        match self {
            TypeRef::Union(ttype) => ttype.get_id(),
            TypeRef::Atomic(ttype) => ttype.get_id(),
        }
    }

    fn get_pretty_id_with_indent(&self, indent: usize) -> Word {
        match self {
            TypeRef::Union(ttype) => ttype.get_pretty_id_with_indent(indent),
            TypeRef::Atomic(ttype) => ttype.get_pretty_id_with_indent(indent),
        }
    }
}

impl<'ty> From<&'ty TUnion> for TypeRef<'ty> {
    fn from(reference: &'ty TUnion) -> Self {
        TypeRef::Union(reference)
    }
}

impl<'ty> From<&'ty TAtomic> for TypeRef<'ty> {
    fn from(reference: &'ty TAtomic) -> Self {
        TypeRef::Atomic(reference)
    }
}

/// Creates a `TUnion` from a `TInteger`, using a canonical static type where possible.
///
/// This function is a key optimization point. It checks if the provided `TInteger`
/// matches a common, reusable form (like "any integer" or "a positive integer").
/// If it does, it returns a zero-allocation `TUnion` that borrows a static,
/// shared instance.
///
/// For specific literal values or ranges that do not have a canonical static
/// representation, it falls back to creating a new, owned `TUnion`, which
/// involves a heap allocation.
#[must_use]
pub fn get_union_from_integer(integer: &TInteger) -> TUnion {
    if integer.is_unspecified() {
        return get_int();
    }

    if integer.is_positive() {
        return get_positive_int();
    }

    if integer.is_negative() {
        return get_negative_int();
    }

    if integer.is_non_negative() {
        return get_non_negative_int();
    }

    if integer.is_non_positive() {
        return get_non_positive_int();
    }

    TUnion::from_single(Cow::Owned(TAtomic::Scalar(TScalar::Integer(*integer))))
}

#[inline]
#[must_use]
pub fn wrap_atomic(tinner: TAtomic) -> TUnion {
    TUnion::from_single(Cow::Owned(tinner))
}

#[inline]
#[must_use]
pub fn get_int() -> TUnion {
    TUnion::from_single(Cow::Borrowed(INT_ATOMIC))
}

/// PHP stores a decimal integer string key such as `'12'` as the integer `12`, so a
/// non-literal `numeric-string` key may also be an `int`.
#[must_use]
pub fn widen_numeric_string_key(key: &TUnion) -> Option<TUnion> {
    let has_numeric_string = key.types.iter().any(|atomic| {
        matches!(atomic, TAtomic::Scalar(TScalar::String(string)) if string.is_numeric && string.literal.is_none())
    });

    if !has_numeric_string || key.types.contains(INT_ATOMIC) {
        return None;
    }

    let mut types = key.types.to_vec();
    types.push(INT_ATOMIC.clone());

    Some(key.clone_with_types(types))
}

#[inline]
#[must_use]
pub fn get_positive_int() -> TUnion {
    TUnion::from_single(Cow::Borrowed(POSITIVE_INT_ATOMIC))
}

#[inline]
#[must_use]
pub fn get_negative_int() -> TUnion {
    TUnion::from_single(Cow::Borrowed(NEGATIVE_INT_ATOMIC))
}

#[inline]
#[must_use]
pub fn get_non_positive_int() -> TUnion {
    TUnion::from_single(Cow::Borrowed(NON_POSITIVE_INT_ATOMIC))
}

#[inline]
#[must_use]
pub fn get_non_negative_int() -> TUnion {
    TUnion::from_single(Cow::Borrowed(NON_NEGATIVE_INT_ATOMIC))
}

#[inline]
#[must_use]
pub fn get_non_zero_int() -> TUnion {
    TUnion::from_vec(vec![
        TAtomic::Scalar(TScalar::Integer(TInteger::negative())),
        TAtomic::Scalar(TScalar::Integer(TInteger::positive())),
    ])
}

#[inline]
#[must_use]
pub fn get_unspecified_literal_int() -> TUnion {
    TUnion::from_single(Cow::Borrowed(UNSPECIFIED_LITERAL_INT_ATOMIC))
}

#[inline]
#[must_use]
pub fn get_unspecified_literal_float() -> TUnion {
    TUnion::from_single(Cow::Borrowed(UNSPECIFIED_LITERAL_FLOAT_ATOMIC))
}

#[inline]
#[must_use]
pub fn get_int_range(from: Option<i64>, to: Option<i64>) -> TUnion {
    let atomic = match (from, to) {
        (Some(from), Some(to)) => TAtomic::Scalar(TScalar::Integer(TInteger::Range(from, to))),
        (Some(from), None) => {
            if 0 == from {
                return get_non_negative_int();
            }

            if 1 == from {
                return get_positive_int();
            }

            TAtomic::Scalar(TScalar::Integer(TInteger::From(from)))
        }
        (None, Some(to)) => {
            if 0 == to {
                return get_non_positive_int();
            }

            if -1 == to {
                return get_negative_int();
            }

            TAtomic::Scalar(TScalar::Integer(TInteger::To(to)))
        }
        (None, None) => return get_int(),
    };

    TUnion::from_single(Cow::Owned(atomic))
}

/// Returns a zero-allocation `TUnion` for the type `-1|0|1`.
#[inline]
#[must_use]
pub fn get_signum_result() -> TUnion {
    TUnion::new(Cow::Borrowed(SIGNUM_RESULT_SLICE))
}

/// Returns a zero-allocation `TUnion` for the integer literal `1`.
#[inline]
#[must_use]
pub fn get_one_int() -> TUnion {
    TUnion::from_single(Cow::Borrowed(ONE_INT_ATOMIC))
}

/// Returns a zero-allocation `TUnion` for the integer literal `0`.
#[inline]
#[must_use]
pub fn get_zero_int() -> TUnion {
    TUnion::from_single(Cow::Borrowed(ZERO_INT_ATOMIC))
}

/// Returns a zero-allocation `TUnion` for the integer literal `-1`.
#[inline]
#[must_use]
pub fn get_minus_one_int() -> TUnion {
    TUnion::from_single(Cow::Borrowed(MINUS_ONE_INT_ATOMIC))
}

#[inline]
#[must_use]
pub fn get_literal_int(value: i64) -> TUnion {
    if value == 0 {
        return get_zero_int();
    }

    if value == 1 {
        return get_one_int();
    }

    if value == -1 {
        return get_minus_one_int();
    }

    TUnion::from_single(Cow::Owned(TAtomic::Scalar(TScalar::literal_int(value))))
}

#[inline]
#[must_use]
pub fn get_int_or_float() -> TUnion {
    TUnion::new(Cow::Borrowed(INT_FLOAT_ATOMIC_SLICE))
}

#[inline]
#[must_use]
pub fn get_int_or_string() -> TUnion {
    TUnion::new(Cow::Borrowed(INT_STRING_ATOMIC_SLICE))
}

#[inline]
#[must_use]
pub fn get_nullable_int() -> TUnion {
    TUnion::new(Cow::Borrowed(NULL_INT_ATOMIC_SLICE))
}

#[inline]
#[must_use]
pub fn get_nullable_float() -> TUnion {
    TUnion::new(Cow::Borrowed(NULL_FLOAT_ATOMIC_SLICE))
}

#[inline]
#[must_use]
pub fn get_nullable_object() -> TUnion {
    TUnion::new(Cow::Borrowed(NULL_OBJECT_ATOMIC_SLICE))
}

#[inline]
#[must_use]
pub fn get_nullable_string() -> TUnion {
    TUnion::new(Cow::Borrowed(NULL_STRING_ATOMIC_SLICE))
}

#[inline]
#[must_use]
pub fn get_string() -> TUnion {
    TUnion::from_single(Cow::Borrowed(STRING_ATOMIC))
}

/// Returns a `TUnion` for a `string` with the specified properties.
///
/// Common combinations borrow canonical static atomics. Other combinations retain
/// their independent casing guarantees in an owned atomic.
#[must_use]
#[allow(clippy::fn_params_excessive_bools)]
pub fn get_string_with_props(
    is_numeric: bool,
    is_truthy: bool,
    is_non_empty: bool,
    is_callable: bool,
    casing: TStringCasing,
) -> TUnion {
    // These refinements do not have a shared static atomic. Do not erase casing
    // or an independent non-empty accessory just because the string is numeric.
    if is_numeric && (!casing.is_unspecified() || is_non_empty) {
        return TUnion::from_atomic(TAtomic::Scalar(TScalar::String(TString::general_with_props(
            is_numeric, is_truthy, is_non_empty, is_callable, casing,
        ))));
    }
    // Pun: the shared callable atoms carry only the guarantees callability implies; an explicit
    // non-empty-string or non-falsy-string accessory beside callable-string needs its own atomic.
    if is_callable {
        return match casing {
            _ if is_truthy || is_non_empty => TUnion::from_atomic(TAtomic::Scalar(TScalar::String(
                TString::general_with_props(is_numeric, is_truthy, is_non_empty, is_callable, casing),
            ))),
            TStringCasing::Lowercase => TUnion::from_single(Cow::Borrowed(LOWERCASE_CALLABLE_STRING_ATOMIC)),
            TStringCasing::Uppercase => TUnion::from_single(Cow::Borrowed(UPPERCASE_CALLABLE_STRING_ATOMIC)),
            TStringCasing::Unspecified => TUnion::from_single(Cow::Borrowed(CALLABLE_STRING_ATOMIC)),
            TStringCasing::Both => TUnion::from_atomic(TAtomic::Scalar(TScalar::String(TString::general_with_props(
                is_numeric, is_truthy, is_non_empty, is_callable, casing,
            )))),
        };
    }

    let atomic_ref = match (is_numeric, is_truthy, is_non_empty, casing) {
        // is_numeric = true
        (true, true, _, _) => NUMERIC_TRUTHY_STRING_ATOMIC,
        (true, false, _, _) => NUMERIC_STRING_ATOMIC,
        // is_numeric = false, is_truthy = true
        (false, true, _, TStringCasing::Unspecified) => TRUTHY_STRING_ATOMIC,
        (false, true, _, TStringCasing::Uppercase) => TRUTHY_UPPERCASE_STRING_ATOMIC,
        (false, true, _, TStringCasing::Lowercase) => TRUTHY_LOWERCASE_STRING_ATOMIC,
        // is_numeric = false, is_truthy = false
        (false, false, false, TStringCasing::Unspecified) => STRING_ATOMIC,
        (false, false, false, TStringCasing::Uppercase) => UPPERCASE_STRING_ATOMIC,
        (false, false, false, TStringCasing::Lowercase) => LOWERCASE_STRING_ATOMIC,
        (false, false, true, TStringCasing::Unspecified) => NON_EMPTY_STRING_ATOMIC,
        (false, false, true, TStringCasing::Uppercase) => NON_EMPTY_UPPERCASE_STRING_ATOMIC,
        (false, false, true, TStringCasing::Lowercase) => NON_EMPTY_LOWERCASE_STRING_ATOMIC,
        (false, _, _, TStringCasing::Both) => {
            return TUnion::from_atomic(TAtomic::Scalar(TScalar::String(TString::general_with_props(
                is_numeric, is_truthy, is_non_empty, is_callable, casing,
            ))));
        }
    };

    TUnion::from_single(Cow::Borrowed(atomic_ref))
}

#[inline]
#[must_use]
pub fn get_class_string() -> TUnion {
    TUnion::from_single(Cow::Borrowed(CLASS_STRING_ATOMIC))
}

#[inline]
#[must_use]
pub fn get_literal_string(value: Word) -> TUnion {
    TUnion::from_single(Cow::Owned(TAtomic::Scalar(TScalar::literal_string(value))))
}

#[inline]
#[must_use]
pub fn get_float() -> TUnion {
    TUnion::from_single(Cow::Borrowed(FLOAT_ATOMIC))
}

#[inline]
#[must_use]
pub fn get_literal_float(v: f64) -> TUnion {
    TUnion::from_single(Cow::Owned(TAtomic::Scalar(TScalar::literal_float(v))))
}

#[inline]
#[must_use]
pub fn get_mixed() -> TUnion {
    TUnion::from_single(Cow::Borrowed(MIXED_ATOMIC))
}

/// PHPStan's declared `mixed`, distinct from an absent or unknown type.
#[inline]
#[must_use]
pub fn get_explicit_mixed() -> TUnion {
    TUnion::from_atomic(TAtomic::Mixed(TMixed::new().with_is_explicit(true)))
}

/// Returns PHPStan's `ErrorType`: unconstrained mixed with distinct error identity.
#[inline]
#[must_use]
pub fn get_error() -> TUnion {
    TUnion::from_atomic(TAtomic::Mixed(TMixed::error()))
}

#[inline]
#[must_use]
pub fn get_truthy_mixed() -> TUnion {
    TUnion::from_single(Cow::Borrowed(TRUTHY_MIXED_ATOMIC))
}

#[inline]
#[must_use]
pub fn get_isset_from_mixed_mixed() -> TUnion {
    TUnion::from_single(Cow::Borrowed(ISSET_FROM_LOOP_MIXED_ATOMIC))
}

#[must_use]
pub fn get_mixed_maybe_from_loop(from_loop_isset: bool) -> TUnion {
    if from_loop_isset { get_isset_from_mixed_mixed() } else { get_mixed() }
}

#[inline]
#[must_use]
pub fn get_never() -> TUnion {
    TUnion::from_single(Cow::Borrowed(NEVER_ATOMIC))
}

/// An explicitly specified accepting bottom (PHPStan's `NeverType(true)`).
#[must_use]
pub fn get_explicit_never() -> TUnion {
    get_never().with_never_kind(union::NeverKind::Explicit)
}

/// A declared PHP/PHPDoc `never` (PHPStan's `NonAcceptingNeverType`).
#[must_use]
pub fn get_non_accepting_never() -> TUnion {
    get_never().with_never_kind(union::NeverKind::NonAccepting)
}

#[inline]
#[must_use]
pub fn get_resource() -> TUnion {
    TUnion::from_single(Cow::Borrowed(RESOURCE_ATOMIC))
}

#[inline]
#[must_use]
pub fn get_closed_resource() -> TUnion {
    TUnion::from_single(Cow::Borrowed(CLOSED_RESOURCE_ATOMIC))
}

#[inline]
#[must_use]
pub fn get_open_resource() -> TUnion {
    TUnion::from_single(Cow::Borrowed(OPEN_RESOURCE_ATOMIC))
}

#[inline]
#[must_use]
pub fn get_placeholder() -> TUnion {
    TUnion::from_single(Cow::Borrowed(PLACEHOLDER_ATOMIC))
}

#[inline]
#[must_use]
pub fn get_void() -> TUnion {
    TUnion::from_single(Cow::Borrowed(VOID_ATOMIC))
}

#[inline]
#[must_use]
pub fn get_null() -> TUnion {
    TUnion::from_single(Cow::Borrowed(NULL_ATOMIC))
}

#[inline]
#[must_use]
pub fn get_undefined_null() -> TUnion {
    let mut null = TUnion::from_single(Cow::Borrowed(NULL_ATOMIC));
    null.set_possibly_undefined(true, None);
    null
}

#[inline]
#[must_use]
pub fn get_arraykey() -> TUnion {
    TUnion::from_single(Cow::Borrowed(ARRAYKEY_ATOMIC))
}

#[inline]
#[must_use]
pub fn get_bool() -> TUnion {
    TUnion::from_single(Cow::Borrowed(BOOL_ATOMIC))
}

#[inline]
#[must_use]
pub fn get_false() -> TUnion {
    TUnion::from_single(Cow::Borrowed(FALSE_ATOMIC))
}

#[inline]
#[must_use]
pub fn get_true() -> TUnion {
    TUnion::from_single(Cow::Borrowed(TRUE_ATOMIC))
}

#[inline]
#[must_use]
pub fn get_object() -> TUnion {
    TUnion::from_single(Cow::Borrowed(OBJECT_ATOMIC))
}

#[inline]
#[must_use]
pub fn get_numeric() -> TUnion {
    TUnion::from_single(Cow::Borrowed(NUMERIC_ATOMIC))
}

#[inline]
#[must_use]
pub fn get_callable_string() -> TUnion {
    TUnion::from_single(Cow::Borrowed(CALLABLE_STRING_ATOMIC))
}

#[must_use]
pub fn get_numeric_string() -> TUnion {
    TUnion::from_single(Cow::Borrowed(NUMERIC_STRING_ATOMIC))
}

#[inline]
#[must_use]
pub fn get_lowercase_string() -> TUnion {
    TUnion::from_single(Cow::Borrowed(LOWERCASE_STRING_ATOMIC))
}

#[inline]
#[must_use]
pub fn get_non_empty_lowercase_string() -> TUnion {
    TUnion::from_single(Cow::Borrowed(NON_EMPTY_LOWERCASE_STRING_ATOMIC))
}

#[inline]
#[must_use]
pub fn get_uppercase_string() -> TUnion {
    TUnion::from_single(Cow::Borrowed(UPPERCASE_STRING_ATOMIC))
}

#[inline]
#[must_use]
pub fn get_non_empty_uppercase_string() -> TUnion {
    TUnion::from_single(Cow::Borrowed(NON_EMPTY_UPPERCASE_STRING_ATOMIC))
}

/// The `callable-array` type: `list{object|class-string, non-empty-string}`.
#[must_use]
pub fn get_callable_array() -> TAtomic {
    TAtomic::Array(TArray::List(TList {
        element_type: Arc::new(get_never()),
        known_elements: Some(Arc::new(std::collections::BTreeMap::from([
            (
                0,
                (
                    false,
                    TUnion::from_vec(vec![TAtomic::Object(TObject::Any), TAtomic::Scalar(TScalar::class_string())]),
                ),
            ),
            (1, (false, get_non_empty_string())),
        ]))),
        known_count: None,
        non_empty: true,
        callable: None,
    }))
}

#[inline]
#[must_use]
pub fn get_non_empty_string() -> TUnion {
    TUnion::from_single(Cow::Borrowed(NON_EMPTY_STRING_ATOMIC))
}

#[inline]
#[must_use]
pub fn get_empty_string() -> TUnion {
    TUnion::from_single(Cow::Borrowed(&EMPTY_STRING_ATOMIC))
}

#[inline]
#[must_use]
pub fn get_truthy_string() -> TUnion {
    TUnion::from_single(Cow::Borrowed(TRUTHY_STRING_ATOMIC))
}

#[inline]
#[must_use]
pub fn get_unspecified_literal_string() -> TUnion {
    TUnion::from_single(Cow::Borrowed(UNSPECIFIED_LITERAL_STRING_ATOMIC))
}

#[inline]
#[must_use]
pub fn get_non_empty_unspecified_literal_string() -> TUnion {
    TUnion::from_single(Cow::Borrowed(NON_EMPTY_UNSPECIFIED_LITERAL_STRING_ATOMIC))
}

#[inline]
#[must_use]
pub fn get_scalar() -> TUnion {
    TUnion::from_single(Cow::Borrowed(SCALAR_ATOMIC))
}

#[inline]
#[must_use]
pub fn get_nullable_scalar() -> TUnion {
    TUnion::new(Cow::Borrowed(NULL_SCALAR_ATOMIC_SLICE))
}

#[inline]
#[must_use]
pub fn get_mixed_iterable() -> TUnion {
    TUnion::from_single(Cow::Borrowed(&MIXED_ITERABLE_ATOMIC))
}

#[inline]
#[must_use]
pub fn get_empty_keyed_array() -> TUnion {
    TUnion::from_single(Cow::Borrowed(&EMPTY_KEYED_ARRAY_ATOMIC))
}

/// The `empty` type: every value for which PHP's `empty()` returns true,
/// i.e. `null|0|0.0|'0'|''|false|array{}`.
#[inline]
#[must_use]
pub fn get_empty() -> TUnion {
    TUnion::new(Cow::Borrowed(EMPTY_ATOMIC_SLICE.as_slice()))
}

/// The `empty-scalar` type: every scalar for which PHP's `empty()` returns
/// true, i.e. `0|0.0|'0'|''|false`.
#[inline]
#[must_use]
pub fn get_empty_scalar() -> TUnion {
    TUnion::new(Cow::Borrowed(EMPTY_SCALAR_ATOMIC_SLICE.as_slice()))
}

#[inline]
#[must_use]
pub fn get_mixed_list() -> TUnion {
    get_list(get_mixed())
}

#[inline]
#[must_use]
pub fn get_mixed_keyed_array() -> TUnion {
    get_keyed_array(get_arraykey(), get_mixed())
}

#[inline]
#[must_use]
pub fn get_mixed_callable() -> TUnion {
    TUnion::from_single(Cow::Borrowed(&MIXED_CALLABLE_ATOMIC))
}

#[inline]
#[must_use]
pub fn get_mixed_closure() -> TUnion {
    TUnion::from_single(Cow::Borrowed(&MIXED_CLOSURE_ATOMIC))
}

#[inline]
#[must_use]
pub fn get_named_object(name: Word, type_resolution_context: Option<&TypeResolutionContext>) -> TUnion {
    if let Some(type_resolution_context) = type_resolution_context
        && let Some(defining_entities) = type_resolution_context.get_template_definition(name)
    {
        let first = &defining_entities[0];
        return wrap_atomic(TAtomic::Scalar(TScalar::ClassLikeString(TClassLikeString::Generic {
            kind: TClassLikeStringKind::Class,
            parameter_name: name,
            defining_entity: first.defining_entity,
            constraint: Arc::new((*(first.constraint.get_single())).clone()),
        })));
    }

    wrap_atomic(TAtomic::Object(TObject::Named(TNamedObject::new(name))))
}

#[inline]
#[must_use]
pub fn get_list(element_type: TUnion) -> TUnion {
    wrap_atomic(TAtomic::Array(TArray::List(TList::new(Arc::new(element_type)))))
}

#[inline]
#[must_use]
pub fn get_non_empty_list(element_type: TUnion) -> TUnion {
    wrap_atomic(TAtomic::Array(TArray::List(TList::new_non_empty(Arc::new(element_type)))))
}

#[inline]
#[must_use]
pub fn get_keyed_array(key_parameter: TUnion, value_parameter: TUnion) -> TUnion {
    wrap_atomic(TAtomic::Array(TArray::Keyed(TKeyedArray::new_with_parameters(
        Arc::new(key_parameter),
        Arc::new(value_parameter),
    ))))
}

#[inline]
#[must_use]
pub fn add_optional_union_type(base_type: TUnion, maybe_type: Option<&TUnion>, codebase: &CodebaseMetadata) -> TUnion {
    if let Some(type_2) = maybe_type {
        add_union_type(base_type, type_2, codebase, combiner::CombinerOptions::default())
    } else {
        base_type
    }
}

/// Reference-counted variant of [`add_optional_union_type`].
#[must_use]
pub fn add_optional_union_type_rc(
    base_type: &Rc<TUnion>,
    maybe_type: Option<&TUnion>,
    codebase: &CodebaseMetadata,
) -> Rc<TUnion> {
    match maybe_type {
        Some(type_2) if base_type.as_ref() == type_2 => Rc::clone(base_type),
        Some(type_2) => Rc::new(add_unequal_union_type_inner(
            (**base_type).clone(),
            type_2,
            codebase,
            combiner::CombinerOptions::default(),
            false,
        )),
        None => Rc::clone(base_type),
    }
}

#[inline]
#[must_use]
pub fn combine_optional_union_types(
    type_1: Option<&TUnion>,
    type_2: Option<&TUnion>,
    codebase: &CodebaseMetadata,
) -> TUnion {
    match (type_1, type_2) {
        (Some(type_1), Some(type_2)) => {
            combine_union_types(type_1, type_2, codebase, combiner::CombinerOptions::default())
        }
        (Some(type_1), None) => type_1.clone(),
        (None, Some(type_2)) => type_2.clone(),
        (None, None) => get_mixed(),
    }
}

/// Reference-counted variant of [`combine_union_types`].
#[inline]
#[must_use]
pub fn combine_union_types_rc(
    type_1: &Rc<TUnion>,
    type_2: &Rc<TUnion>,
    codebase: &CodebaseMetadata,
    options: combiner::CombinerOptions,
) -> Rc<TUnion> {
    if type_1 == type_2 {
        return Rc::clone(type_1);
    }

    Rc::new(combine_unequal_union_types_inner(type_1, type_2, codebase, options, false))
}

/// Combines types, moving the first union's atoms when it has one owner.
#[inline]
#[must_use]
pub fn combine_owned_union_types_rc(
    type_1: Rc<TUnion>,
    type_2: &Rc<TUnion>,
    codebase: &CodebaseMetadata,
    options: combiner::CombinerOptions,
) -> Rc<TUnion> {
    if type_1 == *type_2 {
        return type_1;
    }

    let combined = match Rc::try_unwrap(type_1) {
        Ok(type_1) => combine_unequal_union_types_cow(Cow::Owned(type_1), type_2, codebase, options, false),
        Err(type_1) => combine_unequal_union_types_inner(&type_1, type_2, codebase, options, false),
    };

    Rc::new(combined)
}

#[inline]
#[must_use]
pub fn combine_union_types(
    type_1: &TUnion,
    type_2: &TUnion,
    codebase: &CodebaseMetadata,
    options: combiner::CombinerOptions,
) -> TUnion {
    combine_union_types_inner(type_1, type_2, codebase, options, false)
}

#[inline]
#[must_use]
pub fn combine_union_types_preserving_array_shapes(
    type_1: &TUnion,
    type_2: &TUnion,
    codebase: &CodebaseMetadata,
    options: combiner::CombinerOptions,
) -> TUnion {
    combine_union_types_inner(type_1, type_2, codebase, options, true)
}

fn combine_union_types_inner(
    type_1: &TUnion,
    type_2: &TUnion,
    codebase: &CodebaseMetadata,
    options: combiner::CombinerOptions,
    preserve_array_shapes: bool,
) -> TUnion {
    if type_1 == type_2 {
        return type_1.clone();
    }

    combine_unequal_union_types_inner(type_1, type_2, codebase, options, preserve_array_shapes)
}

fn combine_unequal_union_types_inner(
    type_1: &TUnion,
    type_2: &TUnion,
    codebase: &CodebaseMetadata,
    options: combiner::CombinerOptions,
    preserve_array_shapes: bool,
) -> TUnion {
    combine_unequal_union_types_cow(Cow::Borrowed(type_1), type_2, codebase, options, preserve_array_shapes)
}

fn combine_unequal_union_types_cow(
    type_1: Cow<'_, TUnion>,
    type_2: &TUnion,
    codebase: &CodebaseMetadata,
    options: combiner::CombinerOptions,
    preserve_array_shapes: bool,
) -> TUnion {
    let flags_1 = type_1.flags;
    // PHPStan's TypeCombinator::union(): the union is benevolent when every member of the result is a member of a
    // benevolent input (`'Hi'|(array|string)` is `(array|string)`)
    let benevolent_flags = UnionFlags::IGNORE_NULLABLE_ISSUES.union(UnionFlags::IGNORE_FALSABLE_ISSUES);
    let mut benevolent_members: Vec<TAtomic> = Vec::new();
    if flags_1.contains(benevolent_flags) {
        benevolent_members.extend(type_1.types.iter().cloned());
    }
    if type_2.flags.contains(benevolent_flags) {
        benevolent_members.extend(type_2.types.iter().cloned());
    }
    let mut combined_type = if type_1.is_never() && type_2.is_never() {
        let kind = type_1.never_kind().unwrap().max(type_2.never_kind().unwrap());
        type_1.into_owned().with_never_kind(kind)
    } else if type_1.is_never() || type_1.is_never_template() {
        type_2.clone()
    } else if type_2.is_never() || type_2.is_never_template() {
        type_1.into_owned()
    } else if type_1.is_vanilla_mixed() && type_2.is_vanilla_mixed() && !type_1.is_error() && !type_2.is_error() {
        get_mixed()
    } else {
        let mut all_atomic_types = match type_1 {
            Cow::Borrowed(type_1) => type_1.types.to_vec(),
            Cow::Owned(type_1) => type_1.types.into_owned(),
        };

        all_atomic_types.extend(type_2.types.iter().cloned());

        let types = if preserve_array_shapes {
            combiner::combine_preserving_array_shapes(all_atomic_types, codebase, options)
        } else {
            combiner::combine(all_atomic_types, codebase, options)
        };

        let mut result = TUnion::from_vec(types);

        if flags_1.contains(UnionFlags::HAD_TEMPLATE) && type_2.had_template() {
            result.set_had_template(true);
        }

        if flags_1.contains(UnionFlags::REFERENCE_FREE) && type_2.reference_free() {
            result.set_reference_free(true);
        }

        result.flags.set(
            UnionFlags::CONSTANT_ARRAY_KEY,
            flags_1.contains(UnionFlags::CONSTANT_ARRAY_KEY) && type_2.flags.contains(UnionFlags::CONSTANT_ARRAY_KEY),
        );

        result
    };

    if flags_1.contains(UnionFlags::POSSIBLY_UNDEFINED) || type_2.possibly_undefined() {
        combined_type.set_possibly_undefined(true, None);
    }

    if flags_1.contains(UnionFlags::POSSIBLY_UNDEFINED_FROM_TRY) || type_2.possibly_undefined_from_try() {
        combined_type.set_possibly_undefined_from_try(true);
    }

    if flags_1.contains(UnionFlags::IGNORE_FALSABLE_ISSUES) || type_2.ignore_falsable_issues() {
        combined_type.set_ignore_falsable_issues(true);
    }

    if !benevolent_members.is_empty()
        && combined_type.types.len() > 1
        && combined_type.types.iter().all(|atomic| benevolent_members.contains(atomic))
    {
        combined_type.flags.insert(benevolent_flags);
    }

    combined_type
}

#[inline]
#[must_use]
pub fn add_union_type(
    base_type: TUnion,
    other_type: &TUnion,
    codebase: &CodebaseMetadata,
    options: combiner::CombinerOptions,
) -> TUnion {
    add_union_type_inner(base_type, other_type, codebase, options, false)
}

#[inline]
#[must_use]
pub fn add_union_type_preserving_array_shapes(
    base_type: TUnion,
    other_type: &TUnion,
    codebase: &CodebaseMetadata,
    options: combiner::CombinerOptions,
) -> TUnion {
    add_union_type_inner(base_type, other_type, codebase, options, true)
}

fn add_union_type_inner(
    base_type: TUnion,
    other_type: &TUnion,
    codebase: &CodebaseMetadata,
    options: combiner::CombinerOptions,
    preserve_array_shapes: bool,
) -> TUnion {
    if &base_type == other_type {
        return base_type;
    }

    add_unequal_union_type_inner(base_type, other_type, codebase, options, preserve_array_shapes)
}

fn add_unequal_union_type_inner(
    base_type: TUnion,
    other_type: &TUnion,
    codebase: &CodebaseMetadata,
    options: combiner::CombinerOptions,
    preserve_array_shapes: bool,
) -> TUnion {
    let original_flags = base_type.flags;
    let mut base_type = if base_type.is_vanilla_mixed()
        && other_type.is_vanilla_mixed()
        && !base_type.is_error()
        && !other_type.is_error()
    {
        base_type
    } else {
        combine_unequal_union_types_cow(Cow::Owned(base_type), other_type, codebase, options, preserve_array_shapes)
    };
    let constant_array_key = base_type.flags.contains(UnionFlags::CONSTANT_ARRAY_KEY);
    let never_kind = base_type.never_kind().unwrap_or_default();
    base_type.flags = original_flags;
    base_type.flags.set(UnionFlags::CONSTANT_ARRAY_KEY, constant_array_key);
    base_type.set_never_kind(never_kind);

    if !other_type.had_template() {
        base_type.set_had_template(false);
    }

    if !other_type.reference_free() {
        base_type.set_reference_free(false);
    }

    if other_type.possibly_undefined() {
        base_type.set_possibly_undefined(true, None);
    }
    if other_type.possibly_undefined_from_try() {
        base_type.set_possibly_undefined_from_try(true);
    }
    if other_type.ignore_falsable_issues() {
        base_type.set_ignore_falsable_issues(true);
    }
    if other_type.ignore_nullable_issues() {
        base_type.set_ignore_nullable_issues(true);
    }

    base_type
}

#[must_use]
pub fn intersect_union_types(type_1: &TUnion, type_2: &TUnion, codebase: &CodebaseMetadata) -> Option<TUnion> {
    if type_1 == type_2 {
        return Some(type_1.clone());
    }

    if let Some(kind) = type_1.never_kind() {
        return Some(type_1.clone().with_never_kind(kind.min(type_2.never_kind().unwrap_or(kind))));
    } else if type_2.is_never() {
        return Some(type_2.clone());
    }

    if type_1.is_error() {
        return Some(match type_2.types.as_ref() {
            [TAtomic::Mixed(mixed)] if mixed.is_vanilla() => type_1.clone(),
            _ => type_2.clone(),
        });
    } else if type_2.is_error() {
        return Some(type_1.clone());
    }

    for (mixed, other) in [(type_1, type_2), (type_2, type_1)] {
        if let [TAtomic::Mixed(mixed)] = mixed.types.as_ref()
            && let Some(excluded) = mixed.get_subtracted_type()
        {
            if let [TAtomic::Object(TObject::Named(exclusion))] = excluded.types.as_ref()
                && !exclusion.has_intersection_types()
                && union_comparator::is_contained_by(
                    codebase, other,
                    &TUnion::from_atomic(TAtomic::Object(TObject::Named(exclusion.clone().with_subtracted_type(None)))),
                    false, false, false, &mut ComparisonResult::default(),
                )
            {
                return Some(exclusion.subtracted_type.as_ref().map_or_else(get_never, |remaining| {
                    intersect_union_types(other, remaining, codebase).unwrap_or_else(get_never)
                }));
            }
            return Some(match other.types.as_ref() {
                [TAtomic::Mixed(other)] => TUnion::from_atomic(TAtomic::Mixed(match other.effective_subtracted_type() {
                    Some(previous) => TMixed::with_subtracted_type(combine_union_types(excluded, &previous, codebase, Default::default())),
                    None => mixed.clone(),
                }.with_is_explicit(mixed.is_explicit() || other.is_explicit()))),
                [TAtomic::Object(TObject::Named(object))] => {
                    let excluded = object.subtracted_type.as_ref().map_or_else(
                        || excluded.clone(),
                        |previous| {
                            combine_union_types(excluded, previous, codebase, Default::default())
                        },
                    );
                    let base = object.clone().with_subtracted_type(None);
                    let excluded = intersect_union_types(
                        &TUnion::from_atomic(TAtomic::Object(TObject::Named(base))),
                        &excluded,
                        codebase,
                    );
                    TUnion::from_atomic(TAtomic::Object(TObject::Named(
                        object.clone().with_subtracted_type(excluded),
                    )))
                }
                _ => atomic::mixed::subtraction::remove(other, excluded, codebase),
            });
        }
    }

    let mut intersection_performed = false;

    if type_1.is_mixed() {
        if type_2.is_mixed() {
            return Some(TUnion::from_atomic(TAtomic::Mixed(TMixed::new().with_is_explicit(
                type_1.types.iter().chain(type_2.types.iter()).any(|atomic| matches!(atomic, TAtomic::Mixed(mixed) if mixed.is_explicit())),
            ))));
        }

        return Some(type_2.clone());
    } else if type_2.is_mixed() {
        return Some(type_1.clone());
    }

    let mut intersected_atomic_types = vec![];
    for type_1_atomic in type_1.types.iter() {
        for type_2_atomic in type_2.types.iter() {
            if let Some(intersection_atomic) =
                intersect_atomic_types(type_1_atomic, type_2_atomic, codebase, &mut intersection_performed)
            {
                intersected_atomic_types.push(intersection_atomic);
            }
        }
    }

    drop_absorbed_intersections(&mut intersected_atomic_types, codebase);

    let mut combined_type: Option<TUnion> = None;
    if !intersected_atomic_types.is_empty() {
        let combined_vec = combiner::combine(intersected_atomic_types, codebase, combiner::CombinerOptions::default());
        if !combined_vec.is_empty() {
            combined_type = Some(TUnion::from_vec(combined_vec));
        }
    }

    // If atomic-level intersection didn't yield a result, check for subtyping at the union level.
    if !intersection_performed {
        if union_comparator::is_contained_by(
            codebase,
            type_1,
            type_2,
            false,
            false,
            false,
            &mut ComparisonResult::default(),
        ) {
            combined_type = Some(type_1.clone());
        } else if union_comparator::is_contained_by(
            codebase,
            type_2,
            type_1,
            false,
            false,
            false,
            &mut ComparisonResult::default(),
        ) {
            combined_type = Some(type_2.clone());
        }
    }

    if let Some(mut final_type) = combined_type {
        final_type.set_possibly_undefined(
            type_1.possibly_undefined() && type_2.possibly_undefined(),
            Some(type_1.possibly_undefined_from_try() && type_2.possibly_undefined_from_try()),
        );
        final_type.set_ignore_falsable_issues(type_1.ignore_falsable_issues() && type_2.ignore_falsable_issues());
        final_type.set_ignore_nullable_issues(type_1.ignore_nullable_issues() && type_2.ignore_nullable_issues());

        return Some(final_type);
    }

    None
}

/// Containment of every conjunct, including the primary object's generic/static identity.
pub(crate) fn is_atomic_intersection_contained_by(
    input: &TAtomic,
    container: &TAtomic,
    codebase: &CodebaseMetadata,
) -> bool {
    let input = TUnion::from_atomic(input.clone());
    let contained = |container| {
        let mut result = ComparisonResult::default();
        union_comparator::is_contained_by(
            codebase,
            &input,
            &TUnion::from_atomic(container),
            false,
            false,
            false,
            &mut result,
        ) && !result.is_only_accepted
    };
    if !contained(container.clone()) {
        return false;
    }
    // The general comparator can otherwise prove only the additional intersection parts.
    let mut root = container.clone();
    if let Some(parts) = root.get_intersection_types_mut() {
        parts.clear();
        return contained(root);
    }
    true
}

type ConstantArrayItems = KnownItems;

/// Definite ConstantArrayType views, not the asserted offsets of an ordinary generic array.
fn constant_array_parts(array: &TArray) -> Option<(ConstantArrayItems, Option<(TUnion, TUnion)>)> {
    match array {
        TArray::Keyed(array) if array.is_constant_shape() => Some((
            array.known_items.as_deref().cloned().unwrap_or_default(),
            array
                .parameters
                .as_ref()
                .filter(|(key, _)| !key.is_never())
                .map(|(key, value)| ((**key).clone(), (**value).clone())),
        )),
        TArray::List(array) if array.known_elements.is_some() => Some((
            array
                .known_elements
                .as_ref()?
                .iter()
                .map(|(key, item)| (ArrayKey::Integer(*key as i64), item.clone()))
                .collect(),
            (!array.element_type.is_never()).then(|| (get_non_negative_int(), (*array.element_type).clone())),
        )),
        _ => None,
    }
}

/// TypeCombinator::intersectDefiniteConstantArrays. Each side's extras apply only to absent keys.
fn intersect_constant_arrays(
    left: &TArray,
    right: &TArray,
    left_items: ConstantArrayItems,
    right_items: ConstantArrayItems,
    left_tail: Option<(TUnion, TUnion)>,
    right_tail: Option<(TUnion, TUnion)>,
    codebase: &CodebaseMetadata,
    intersection_performed: &mut bool,
) -> Option<TAtomic> {
    *intersection_performed = true;
    let tail = match (&left_tail, &right_tail) {
        (Some((left_key, left_value)), Some((right_key, right_value))) => {
            let key = intersect_union_types(left_key, right_key, codebase)?;
            let value = intersect_union_types(left_value, right_value, codebase)?;
            if key.is_never() || value.is_never() {
                return None;
            }
            Some((key, value))
        }
        _ => None,
    };
    let mut items = KnownItems::default();
    for key in left_items
        .keys()
        .chain(right_items.keys().filter(|key| !left_items.contains_key(*key)))
    {
        let (optional, value) = match (left_items.get(key), right_items.get(key)) {
            (Some((left_optional, left_value)), Some((right_optional, right_value))) => {
                // ConstantArrayType::isSuperTypeOf rejects disjoint shared values before dispatch,
                // even for an optional field. Keep that public intersector boundary.
                let value = intersect_union_types(left_value, right_value, codebase)?;
                if value.is_never() {
                    if *left_optional && *right_optional {
                        continue;
                    }
                    return None;
                }
                (*left_optional && *right_optional, value)
            }
            (left, right) => {
                let ((optional, value), other_tail) = match left {
                    Some(item) => (item, &right_tail),
                    None => (right?, &left_tail),
                };
                let other = other_tail.as_ref().filter(|(keys, _)| {
                    intersect_union_types(&TUnion::from_atomic(key.to_atomic()), keys, codebase)
                        .is_some_and(|key| !key.is_never())
                });
                let value = other.and_then(|(_, other)| intersect_union_types(value, other, codebase));
                let Some(value) = value.filter(|value| !value.is_never()) else {
                    if *optional {
                        continue;
                    }
                    return None;
                };
                (*optional, value)
            }
        };
        items.insert(*key, (optional, value));
    }
    let non_empty = left.is_non_empty() || right.is_non_empty() || items.values().any(|(optional, _)| !optional);
    if non_empty && items.is_empty() && tail.is_none() {
        return None;
    }
    let callable = match (left.callable(), right.callable()) {
        (Some(left), Some(right)) => Some(intersect_atomic_types(left, right, codebase, intersection_performed)?),
        (left, right) => left.or(right).cloned(),
    };
    let mut array = if matches!(left, TArray::List(_)) || matches!(right, TArray::List(_)) {
        let elements = items
            .into_iter()
            .map(|(key, item)| Some((usize::try_from(key.get_integer()?).ok()?, item)))
            .collect::<Option<BTreeMap<_, _>>>()?;
        let mut list = TList::from_known_elements(elements);
        if let Some((_, value)) = tail {
            list.element_type = Arc::new(value);
            list.known_count = None;
        }
        list.non_empty = non_empty;
        TArray::List(list)
    } else {
        let mut array = TKeyedArray::new().with_non_empty(non_empty);
        if !items.is_empty() {
            array.known_items = Some(Arc::new(items));
        }
        if let Some((mut key, value)) = tail {
            key.flags
                .set(UnionFlags::CONSTANT_ARRAY_KEY, array.known_items.is_some());
            array.parameters = Some((Arc::new(key), Arc::new(value)));
        }
        array.known_non_list = matches!(left, TArray::Keyed(array) if array.known_non_list)
            || matches!(right, TArray::Keyed(array) if array.known_non_list);
        TArray::Keyed(array)
    };
    if let Some(callable) = callable {
        array.add_intersection_type(callable);
    }
    Some(TAtomic::Array(array))
}

/// This is the core logic used by `intersect_union_types`.
fn intersect_atomic_types(
    type_1: &TAtomic,
    type_2: &TAtomic,
    codebase: &CodebaseMetadata,
    intersection_performed: &mut bool,
) -> Option<TAtomic> {
    if type_1 == type_2 {
        *intersection_performed = true;
        return Some(type_1.clone());
    }

    if let (TAtomic::Scalar(TScalar::Integer(t1_int)), TAtomic::Scalar(TScalar::Integer(t2_int))) = (type_1, type_2) {
        let (min1, max1) = t1_int.get_bounds();
        let (min2, max2) = t2_int.get_bounds();

        let new_min = match (min1, min2) {
            (Some(m1), Some(m2)) => Some(m1.max(m2)),
            (Some(m), None) | (None, Some(m)) => Some(m),
            (None, None) => None,
        };

        let new_max = match (max1, max2) {
            (Some(m1), Some(m2)) => Some(m1.min(m2)),
            (Some(m), None) | (None, Some(m)) => Some(m),
            (None, None) => None,
        };

        let intersected_int = if let (Some(min), Some(max)) = (new_min, new_max) {
            if min > max {
                return None;
            }

            if min == max { TInteger::Literal(min) } else { TInteger::Range(min, max) }
        } else if let Some(min) = new_min {
            TInteger::From(min)
        } else if let Some(max) = new_max {
            TInteger::To(max)
        } else {
            TInteger::Unspecified
        };

        *intersection_performed = true;
        return Some(TAtomic::Scalar(TScalar::Integer(intersected_int)));
    }

    let narrower_type = if is_atomic_intersection_contained_by(type_2, type_1, codebase) {
        Some(type_2)
    } else if is_atomic_intersection_contained_by(type_1, type_2, codebase) {
        Some(type_1)
    } else {
        None
    };

    if let Some(narrower) = narrower_type {
        *intersection_performed = true;
        return Some(narrower.clone());
    }

    // TypeCombinator::intersect(): an object inside a subtracted object's class keeps the
    // exclusion through unionWithSubtractedType(), so `File~RemoteDocument & Document` is
    // `Document~RemoteDocument`, not never.
    if let (TAtomic::Object(TObject::Named(n1)), TAtomic::Object(TObject::Named(n2))) = (type_1, type_2) {
        for (subtracted, other) in [(n1, n2), (n2, n1)] {
            let Some(excluded) = &subtracted.subtracted_type else {
                continue;
            };
            // An intersection operand flattens into conjuncts there; only a plain class narrows here.
            if other.has_intersection_types() {
                continue;
            }
            let base = TAtomic::Object(TObject::Named(subtracted.clone().with_subtracted_type(None)));
            let other_atomic = TAtomic::Object(TObject::Named(other.clone()));
            if !is_atomic_intersection_contained_by(&other_atomic, &base, codebase) {
                continue;
            }
            *intersection_performed = true;
            if let [TAtomic::Object(TObject::Named(exclusion))] = excluded.types.as_ref()
                && exclusion.subtracted_type.is_none()
                && !exclusion.has_intersection_types()
                && is_atomic_intersection_contained_by(
                    &other_atomic,
                    &TAtomic::Object(TObject::Named(exclusion.clone())),
                    codebase,
                )
            {
                return None;
            }
            let excluded = other.subtracted_type.as_ref().map_or_else(
                || (**excluded).clone(),
                |previous| combine_union_types(previous, excluded, codebase, combiner::CombinerOptions::default()),
            );
            let base = TUnion::from_atomic(TAtomic::Object(TObject::Named(other.clone().with_subtracted_type(None))));
            return Some(TAtomic::Object(TObject::Named(
                other.clone().with_subtracted_type(intersect_union_types(&base, &excluded, codebase)),
            )));
        }
    }

    if let (TAtomic::Scalar(TScalar::ClassLikeString(TClassLikeString::Any { kind: TClassLikeStringKind::Class })),
        TAtomic::Scalar(TScalar::String(string)))
        | (TAtomic::Scalar(TScalar::String(string)),
        TAtomic::Scalar(TScalar::ClassLikeString(TClassLikeString::Any { kind: TClassLikeStringKind::Class }))) = (type_1, type_2)
        && *string == TString::unspecified_literal(false)
    {
        *intersection_performed = true;
        return Some(TAtomic::Scalar(TScalar::ClassLikeString(TClassLikeString::LiteralAny)));
    }

    if let (TAtomic::Array(left_array), TAtomic::Array(right_array)) = (type_1, type_2) {
        if let (Some((left_items, left_tail)), Some((right_items, right_tail))) =
            (constant_array_parts(left_array), constant_array_parts(right_array))
        {
            return intersect_constant_arrays(
                left_array,
                right_array,
                left_items,
                right_items,
                left_tail,
                right_tail,
                codebase,
                intersection_performed,
            );
        }
        let array_has_known_shape = |array: &TArray| match array {
            TArray::List(list) => list.known_elements.is_some(),
            TArray::Keyed(keyed) => keyed.known_items.is_some(),
        };

        if array_has_known_shape(left_array) || array_has_known_shape(right_array) {
            return None;
        }

        let (left_key, left_value) = get_array_parameters(left_array, codebase);
        let (right_key, right_value) = get_array_parameters(right_array, codebase);

        let key = intersect_union_types(&left_key, &right_key, codebase).unwrap_or_else(get_never);
        let value = intersect_union_types(&left_value, &right_value, codebase).unwrap_or_else(get_never);
        let callable = match (left_array.callable(), right_array.callable()) {
            (Some(left), Some(right)) => Some(intersect_atomic_types(left, right, codebase, intersection_performed)?),
            (left, right) => left.or(right).cloned(),
        };

        let is_list = left_array.is_list() || right_array.is_list();
        let non_empty = left_array.is_non_empty() || right_array.is_non_empty();

        if non_empty && (key.is_never() || value.is_never()) {
            return None;
        }

        *intersection_performed = true;
        let mut array = if is_list {
            let mut list = TList::new(Arc::new(value));
            list.non_empty = non_empty;
            TArray::List(list)
        } else {
            TArray::Keyed(TKeyedArray::new_with_parameters(Arc::new(key), Arc::new(value)).with_non_empty(non_empty))
        };
        if let Some(callable) = callable {
            array.add_intersection_type(callable);
        }

        return Some(TAtomic::Array(array));
    }

    // Concrete arrays accept callable constraints, not the object conjunctions below.
    if type_1.is_array() || type_2.is_array() {
        return None;
    }

    if let (TAtomic::Scalar(TScalar::String(s)), TAtomic::Scalar(TScalar::Numeric))
    | (TAtomic::Scalar(TScalar::Numeric), TAtomic::Scalar(TScalar::String(s))) = (type_1, type_2)
    {
        *intersection_performed = true;
        return Some(TAtomic::Scalar(TScalar::String(s.as_numeric(true))));
    }

    if let (TAtomic::Scalar(TScalar::String(s1)), TAtomic::Scalar(TScalar::String(s2))) = (type_1, type_2) {
        let combined = TAtomic::Scalar(TScalar::String(s1.intersect(s2)?));
        *intersection_performed = true;
        return Some(combined);
    }

    if type_1.can_be_intersected() && type_2.can_be_intersected() {
        if let (TAtomic::Object(TObject::Named(n1)), TAtomic::Object(TObject::Named(n2))) = (type_1, type_2)
            && let (Some(c1), Some(c2)) =
                (codebase.get_class_like(n1.name.as_bytes()), codebase.get_class_like(n2.name.as_bytes()))
            && !c1.kind.is_interface()
            && !c1.kind.is_trait()
            && !c2.kind.is_interface()
            && !c2.kind.is_trait()
        {
            return None;
        }

        let mut result = type_1.clone();
        let mut pending = vec![type_2.clone()];
        if let TAtomic::Object(TObject::Named(object)) = &mut result
            && let Some(parts) = object.intersection_types.take()
        {
            pending.extend(*parts);
        }
        let root = result.clone();
        while let Some(mut part) = pending.pop() {
            // Flatten ordinary object conjunctions, not template bounds or generic arguments.
            if let TAtomic::Object(TObject::Named(object)) = &mut part
                && let Some(parts) = object.intersection_types.take()
            {
                pending.extend(*parts);
            }
            if part != root && !result.get_intersection_types().is_some_and(|parts| parts.contains(&part)) {
                result.add_intersection_type(part);
            }
        }

        *intersection_performed = true;
        return Some(result);
    }

    None
}

#[must_use]
pub fn get_iterable_parameters(atomic: &TAtomic, codebase: &CodebaseMetadata) -> Option<(TUnion, TUnion)> {
    let (mut key, mut value) = get_iterable_parameters_impl(atomic, codebase, &[])?;
    if let TAtomic::Object(object @ TObject::Named(_)) = atomic {
        let has_static = |union: &TUnion| {
            union.types.iter().any(
                |atomic| matches!(atomic, TAtomic::Object(TObject::Named(named)) if named.is_static || named.is_this),
            )
        };

        if has_static(&key) || has_static(&value) {
            let options = TypeExpansionOptions {
                static_class_type: StaticClassType::Object(object.clone()),
                ..Default::default()
            };
            expander::expand_union(codebase, &mut key, &options);
            expander::expand_union(codebase, &mut value, &options);
        }
    }

    Some((key, value))
}

std::thread_local! {
    static KEEP_ITERABLE_TEMPLATES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// [`get_iterable_parameters`] of an object whose type arguments are templates in scope (`$this`'s own), which stay
/// templates instead of resolving to their bounds.
pub fn get_iterable_parameters_keeping_templates(atomic: &TAtomic, codebase: &CodebaseMetadata) -> Option<(TUnion, TUnion)> {
    let previous = KEEP_ITERABLE_TEMPLATES.with(|keep| keep.replace(true));
    let parameters = get_iterable_parameters_impl(atomic, codebase, &[]);
    KEEP_ITERABLE_TEMPLATES.with(|keep| keep.set(previous));
    parameters
}

fn get_iterable_parameters_impl(
    atomic: &TAtomic,
    codebase: &CodebaseMetadata,
    visited_aggregates: &[Word],
) -> Option<(TUnion, TUnion)> {
    let mut parameters = get_primary_iterable_parameters(atomic, codebase, visited_aggregates);
    for intersection in atomic.get_intersection_types().unwrap_or_default() {
        let Some((key, value)) = get_iterable_parameters_impl(intersection, codebase, visited_aggregates) else {
            continue;
        };

        parameters = Some(match parameters {
            Some((primary_key, primary_value)) => (
                intersect_read_types(&primary_key, &key, codebase),
                intersect_read_types(&primary_value, &value, codebase),
            ),
            None => (key, value),
        });
    }

    parameters
}

fn get_primary_iterable_parameters(
    atomic: &TAtomic,
    codebase: &CodebaseMetadata,
    visited_aggregates: &[Word],
) -> Option<(TUnion, TUnion)> {
    if atomic.is_generator()
        && let Some(generator_parameters) = atomic.get_generator_parameters()
    {
        let mut key_type = generator_parameters.0;
        let mut value_type = generator_parameters.1;

        expander::expand_union(codebase, &mut key_type, &TypeExpansionOptions::default());
        expander::expand_union(codebase, &mut value_type, &TypeExpansionOptions::default());

        return Some((key_type, value_type));
    }

    'parameters: {
        match atomic {
            TAtomic::Iterable(iterable) => {
                let mut key_type = iterable.get_key_type().clone();
                let mut value_type = iterable.get_value_type().clone();

                expander::expand_union(codebase, &mut key_type, &TypeExpansionOptions::default());
                expander::expand_union(codebase, &mut value_type, &TypeExpansionOptions::default());

                Some((key_type, value_type))
            }
            TAtomic::Array(array_type) => {
                let (mut key_type, mut value_type) = get_array_parameters(array_type, codebase);

                expander::expand_union(codebase, &mut key_type, &TypeExpansionOptions::default());
                expander::expand_union(codebase, &mut value_type, &TypeExpansionOptions::default());

                Some((key_type, value_type))
            }
            TAtomic::Object(object) => {
                let name = object.get_name()?;
                let traversable = word("traversable");
                let iterator = word("iterator");
                let iterator_aggregate = word("iteratoraggregate");

                let class_metadata = codebase.get_class_like(name.as_bytes())?;
                let is_iterator_interface = class_metadata.name == iterator
                    || class_metadata.name == traversable
                    || class_metadata.name == iterator_aggregate;

                if !is_iterator_interface && !class_metadata.all_parent_interfaces.contains(&traversable) {
                    break 'parameters None;
                }

                if !is_iterator_interface
                    && let Some(parameters) =
                        get_aggregate_iterator_parameters(codebase, class_metadata, object, visited_aggregates)
                {
                    return Some(parameters);
                }

                let traversable_metadata = codebase.get_class_like(traversable.as_bytes())?;
                let key_template = traversable_metadata.template_types.get_index(0).map(|(name, _)| *name)?;
                let value_template = traversable_metadata.template_types.get_index(1).map(|(name, _)| *name)?;

                let mut key_type = get_specialized_template_type(
                    codebase,
                    key_template,
                    traversable,
                    class_metadata,
                    object.get_type_parameters(),
                )
                .unwrap_or_else(get_mixed);

                let mut value_type = get_specialized_template_type(
                    codebase,
                    value_template,
                    traversable,
                    class_metadata,
                    object.get_type_parameters(),
                )
                .unwrap_or_else(get_mixed);

                resolve_unbound_generic_parameters(
                    codebase,
                    class_metadata,
                    object.get_type_parameters(),
                    &mut key_type,
                );
                resolve_unbound_generic_parameters(
                    codebase,
                    class_metadata,
                    object.get_type_parameters(),
                    &mut value_type,
                );

                if is_iterator_interface || (!key_type.is_mixed() && !value_type.is_mixed()) {
                    return Some((key_type, value_type));
                }

                if class_metadata.all_parent_interfaces.contains(&iterator) {
                    if key_type.is_mixed()
                        && let Some(method_key) = get_iterator_method_return_type(
                            codebase,
                            class_metadata,
                            object.get_type_parameters(),
                            b"key",
                        )
                        && !method_key.is_mixed()
                    {
                        key_type = method_key;
                    }

                    if value_type.is_mixed()
                        && let Some(method_val) = get_iterator_method_return_type(
                            codebase,
                            class_metadata,
                            object.get_type_parameters(),
                            b"current",
                        )
                        && !method_val.is_mixed()
                    {
                        value_type = method_val;
                    }
                } else if class_metadata.all_parent_interfaces.contains(&iterator_aggregate)
                    && !visited_aggregates.contains(&class_metadata.name)
                    && let Some(inner_iter) = get_iterator_method_return_type(
                        codebase,
                        class_metadata,
                        object.get_type_parameters(),
                        b"getiterator",
                    )
                {
                    let mut next_visited = Vec::with_capacity(visited_aggregates.len() + 1);
                    next_visited.extend_from_slice(visited_aggregates);
                    next_visited.push(class_metadata.name);

                    if let Some((inner_k, inner_v)) =
                        inner_iter.types.iter().try_fold((get_never(), get_never()), |(key, value), atomic_inner| {
                            let (inner_key, inner_value) =
                                get_iterable_parameters_impl(atomic_inner, codebase, &next_visited)?;

                            Some((
                                add_union_type(key, &inner_key, codebase, combiner::CombinerOptions::default()),
                                add_union_type(value, &inner_value, codebase, combiner::CombinerOptions::default()),
                            ))
                        })
                    {
                        if key_type.is_mixed() && !inner_k.is_mixed() {
                            key_type = inner_k;
                        }
                        if value_type.is_mixed() && !inner_v.is_mixed() {
                            value_type = inner_v;
                        }
                    }
                }

                Some((key_type, value_type))
            }
            _ => None,
        }
    }
}

#[must_use]
pub fn get_array_parameters(array_type: &TArray, codebase: &CodebaseMetadata) -> (TUnion, TUnion) {
    if let Some(view) = array_type.callable_array_view(codebase) {
        return get_array_parameters(&TArray::Keyed(view), codebase);
    }
    match array_type {
        TArray::Keyed(keyed_data) => {
            let mut key_types = vec![];
            let mut value_param;

            if let Some((key_param, value_p)) = &keyed_data.parameters {
                key_types.extend(key_param.types.iter().cloned());
                value_param = (**value_p).clone();
            } else {
                key_types.push(TAtomic::Never);
                value_param = get_never();
            }

            if let Some(known_items) = &keyed_data.known_items {
                for (key, (_, item_type)) in known_items.iter() {
                    key_types.push(key.to_atomic());
                    value_param =
                        add_union_type(value_param, item_type, codebase, combiner::CombinerOptions::default());
                }
            }

            if key_types.is_empty() {
                key_types.push(TAtomic::Never);
            }

            let combined_key_types = combiner::combine(key_types, codebase, combiner::CombinerOptions::default());
            let key_param_union = TUnion::from_vec(combined_key_types);

            (key_param_union, value_param)
        }
        TArray::List(list_data) => {
            let mut key_types = vec![];
            let mut value_type = (*list_data.element_type).clone();

            if let Some(known_elements) = &list_data.known_elements {
                for (key_idx, (_, element_type)) in known_elements.iter() {
                    key_types.push(TAtomic::Scalar(TScalar::literal_int(*key_idx as i64)));

                    value_type =
                        combine_union_types(element_type, &value_type, codebase, combiner::CombinerOptions::default());
                }
            }

            // the known elements' keys, and every other index only when the list has more elements
            if key_types.is_empty() || !list_data.element_type.is_never() {
                if value_type.is_never() {
                    key_types.push(TAtomic::Never);
                } else {
                    key_types.push(TAtomic::Scalar(TScalar::Integer(TInteger::non_negative())));
                }
            }

            let key_type =
                TUnion::from_vec(combiner::combine(key_types, codebase, combiner::CombinerOptions::default()));

            (key_type, value_type)
        }
    }
}

#[must_use]
pub fn get_iterable_value_parameter(atomic: &TAtomic, codebase: &CodebaseMetadata) -> Option<TUnion> {
    if let TAtomic::Array(array) = atomic {
        return Some(get_array_value_parameter(array, codebase));
    }

    get_iterable_value_parameter_impl(atomic, codebase, &[])
}

fn get_iterable_value_parameter_impl(
    atomic: &TAtomic,
    codebase: &CodebaseMetadata,
    visited_aggregates: &[Word],
) -> Option<TUnion> {
    let mut value = get_primary_iterable_value_parameter(atomic, codebase, visited_aggregates);
    for intersection in atomic.get_intersection_types().unwrap_or_default() {
        let Some(intersection_value) = get_iterable_value_parameter_impl(intersection, codebase, visited_aggregates)
        else {
            continue;
        };

        value = Some(match value {
            Some(primary) => intersect_read_types(&primary, &intersection_value, codebase),
            None => intersection_value,
        });
    }

    value
}

fn get_primary_iterable_value_parameter(
    atomic: &TAtomic,
    codebase: &CodebaseMetadata,
    visited_aggregates: &[Word],
) -> Option<TUnion> {
    if atomic.is_generator()
        && let Some(generator_parameters) = atomic.get_generator_parameters()
    {
        return Some(generator_parameters.1);
    }

    match atomic {
        TAtomic::Iterable(iterable) => Some(iterable.get_value_type().clone()),
        TAtomic::Array(array_type) => Some(get_array_value_parameter(array_type, codebase)),
        TAtomic::Object(object) => {
            let name = object.get_name()?;
            let traversable = word("traversable");

            let class_metadata = codebase.get_class_like(name.as_bytes())?;
            if !codebase.is_instance_of(class_metadata.name.as_bytes(), traversable.as_bytes()) {
                return None;
            }

            if let Some((_, value)) =
                get_aggregate_iterator_parameters(codebase, class_metadata, object, visited_aggregates)
            {
                return Some(value);
            }

            let traversable_metadata = codebase.get_class_like(traversable.as_bytes())?;
            let value_template = traversable_metadata.template_types.get_index(1).map(|(name, _)| *name)?;

            let mut value = get_specialized_template_type(
                codebase,
                value_template,
                traversable,
                class_metadata,
                object.get_type_parameters(),
            )?;

            resolve_unbound_generic_parameters(codebase, class_metadata, object.get_type_parameters(), &mut value);
            if !value.is_mixed() {
                return Some(value);
            }

            if class_metadata.all_parent_interfaces.contains(&word("iterator")) {
                return get_iterator_method_return_type(
                    codebase,
                    class_metadata,
                    object.get_type_parameters(),
                    b"current",
                )
                .or(Some(value));
            }

            if class_metadata.all_parent_interfaces.contains(&word("iteratoraggregate"))
                && !visited_aggregates.contains(&class_metadata.name)
                && let Some(iterator) = get_iterator_method_return_type(
                    codebase,
                    class_metadata,
                    object.get_type_parameters(),
                    b"getiterator",
                )
            {
                let mut visited = Vec::with_capacity(visited_aggregates.len() + 1);
                visited.extend_from_slice(visited_aggregates);
                visited.push(class_metadata.name);

                return iterator
                    .types
                    .iter()
                    .try_fold(get_never(), |result, atomic| {
                        let inner = get_iterable_value_parameter_impl(atomic, codebase, &visited)?;

                        Some(add_union_type(result, &inner, codebase, combiner::CombinerOptions::default()))
                    })
                    .or(Some(value));
            }

            Some(value)
        }
        _ => None,
    }
}

#[must_use]
pub fn get_array_value_parameter(array_type: &TArray, codebase: &CodebaseMetadata) -> TUnion {
    if let Some(view) = array_type.callable_array_view(codebase) {
        return get_array_value_parameter(&TArray::Keyed(view), codebase);
    }
    match array_type {
        TArray::Keyed(keyed_data) => {
            let mut value_param;

            if let Some((_, value_p)) = &keyed_data.parameters {
                value_param = (**value_p).clone();
            } else {
                value_param = get_never();
            }

            if let Some(known_items) = &keyed_data.known_items {
                for (_, item_type) in known_items.values() {
                    value_param =
                        combine_union_types(item_type, &value_param, codebase, combiner::CombinerOptions::default());
                }
            }

            value_param
        }
        TArray::List(list_data) => {
            let mut value_param = (*list_data.element_type).clone();

            if let Some(known_elements) = &list_data.known_elements {
                for (_, element_type) in known_elements.values() {
                    value_param =
                        combine_union_types(element_type, &value_param, codebase, combiner::CombinerOptions::default());
                }
            }

            value_param
        }
    }
}

/// Resolves a generic template from an ancestor class in the context of a descendant class.
///
/// This function correctly traverses the pre-calculated inheritance map to determine the
/// concrete type of a template parameter.
#[must_use]
pub fn get_specialized_template_type(
    codebase: &CodebaseMetadata,
    template_name: Word,
    template_defining_class_id: Word,
    instantiated_class_metadata: &ClassLikeMetadata,
    instantiated_type_parameters: Option<&[TUnion]>,
) -> Option<TUnion> {
    let defining_class_metadata = codebase.get_class_like(template_defining_class_id.as_bytes())?;

    if defining_class_metadata.name == instantiated_class_metadata.name {
        let index = instantiated_class_metadata.get_template_index_for_name(template_name)?;

        let Some(instantiated_type_parameters) = instantiated_type_parameters else {
            let template = instantiated_class_metadata.get_template_type(template_name)?;
            let mut result = template.constraint.clone();

            expander::expand_union(codebase, &mut result, &TypeExpansionOptions::default());

            return Some(result);
        };

        let mut result = instantiated_type_parameters.get(index).cloned()?;

        expander::expand_union(codebase, &mut result, &TypeExpansionOptions::default());

        return Some(result);
    }

    let template = defining_class_metadata.get_template_type(template_name)?;
    let template_union = wrap_atomic(TAtomic::GenericParameter(TGenericParameter {
        parameter_name: template_name,
        defining_entity: template.defining_entity,
        constraint: Arc::new(template.constraint.clone()),
        intersection_types: None,
    }));

    let mut template_result = TemplateResult::default();
    for (defining_class, template_parameters) in &instantiated_class_metadata.template_extended_parameters {
        for (parameter_name, parameter_type) in template_parameters {
            template_result.add_lower_bound(
                *parameter_name,
                GenericParent::ClassLike(*defining_class),
                parameter_type.clone(),
            );
        }
    }

    let mut template_type = inferred_type_replacer::replace(&template_union, &template_result, codebase);
    if let Some(type_parameters) = instantiated_type_parameters {
        let mut template_result = TemplateResult::default();
        for (i, parameter_type) in type_parameters.iter().enumerate() {
            if let Some(parameter_name) = instantiated_class_metadata.get_template_name_for_index(i) {
                template_result.add_lower_bound(
                    parameter_name,
                    GenericParent::ClassLike(instantiated_class_metadata.name),
                    parameter_type.clone(),
                );
            }
        }

        if !template_result.lower_bounds.is_empty() {
            template_type = inferred_type_replacer::replace(&template_type, &template_result, codebase);
        }
    }

    expander::expand_union(
        codebase,
        &mut template_type,
        &TypeExpansionOptions {
            static_class_type: StaticClassType::Name(instantiated_class_metadata.original_name),
            ..Default::default()
        },
    );

    Some(template_type)
}

fn resolve_unbound_generic_parameters(
    codebase: &CodebaseMetadata,
    class_metadata: &ClassLikeMetadata,
    type_parameters: Option<&[TUnion]>,
    union: &mut TUnion,
) {
    if !union.has_template_types() || KEEP_ITERABLE_TEMPLATES.with(std::cell::Cell::get) {
        return;
    }

    let mut template_result = TemplateResult::default();
    for node in union.get_all_child_nodes() {
        if let TypeRef::Atomic(TAtomic::GenericParameter(parameter)) = node
            && is_unbound_class_template(class_metadata, type_parameters, parameter)
        {
            template_result.add_lower_bound(
                parameter.parameter_name,
                parameter.defining_entity,
                (*parameter.constraint).clone(),
            );
        }
    }

    if !template_result.lower_bounds.is_empty() {
        *union = inferred_type_replacer::replace(union, &template_result, codebase);
    }
}

fn is_unbound_class_template(
    class_metadata: &ClassLikeMetadata,
    type_parameters: Option<&[TUnion]>,
    parameter: &TGenericParameter,
) -> bool {
    let GenericParent::ClassLike(defining_class) = parameter.defining_entity else {
        return false;
    };

    if defining_class == class_metadata.name {
        return type_parameters.is_none_or(|type_parameters| {
            class_metadata
                .get_template_index_for_name(parameter.parameter_name)
                .is_none_or(|index| index >= type_parameters.len())
        });
    }

    (class_metadata.all_parent_classes.contains(&defining_class)
        || class_metadata.all_parent_interfaces.contains(&defining_class))
        && !class_metadata
            .template_extended_parameters
            .get(&defining_class)
            .is_some_and(|parameters| parameters.contains_key(&parameter.parameter_name))
}

/// Pun: PHPStan's `ObjectType::getIterableKeyType()` and `getIterableValueType()` ask an `IteratorAggregate`'s
/// `getIterator()` first and keep its iterable types unless they are an implicit `mixed`, before the class's
/// `Traversable` template. So a class whose `getIterator(): Generator` has no PHPDoc iterates `mixed`, whatever its
/// parent's template says (`Carbon\CarbonPeriod` and its `DatePeriod`). A built-in `getIterator()` is left to the
/// template: PHPStan reads its return through the inherited `@return Traversable<TKey, TValue>`.
fn get_aggregate_iterator_parameters(
    codebase: &CodebaseMetadata,
    class_metadata: &ClassLikeMetadata,
    object: &TObject,
    visited_aggregates: &[Word],
) -> Option<(TUnion, TUnion)> {
    if !class_metadata.all_parent_interfaces.contains(&word("iteratoraggregate"))
        || visited_aggregates.contains(&class_metadata.name)
        || codebase
            .get_declaring_method(class_metadata.name.as_bytes(), b"getiterator")
            .is_none_or(|method| method.flags.is_built_in())
    {
        return None;
    }

    let iterator =
        get_iterator_method_return_type(codebase, class_metadata, object.get_type_parameters(), b"getiterator")?;
    let mut visited = Vec::with_capacity(visited_aggregates.len() + 1);
    visited.extend_from_slice(visited_aggregates);
    visited.push(class_metadata.name);

    iterator.types.iter().try_fold((get_never(), get_never()), |(key, value), atomic| {
        let (inner_key, inner_value) = get_iterable_parameters_impl(atomic, codebase, &visited)?;

        Some((
            add_union_type(key, &inner_key, codebase, combiner::CombinerOptions::default()),
            add_union_type(value, &inner_value, codebase, combiner::CombinerOptions::default()),
        ))
    })
}

/// Gets the specialized return type of an iterator protocol method.
#[must_use]
pub fn get_iterator_method_return_type(
    codebase: &CodebaseMetadata,
    class_metadata: &ClassLikeMetadata,
    type_parameters: Option<&[TUnion]>,
    method_name: &[u8],
) -> Option<TUnion> {
    let method = codebase.get_declaring_method(class_metadata.name.as_bytes(), method_name)?;
    let return_type_meta = method.return_type_metadata.as_ref()?;
    let mut return_type = return_type_meta.type_union.clone();

    if return_type.has_template_types() {
        let mut template_result = TemplateResult::default();
        for node in return_type.get_all_child_nodes() {
            if let TypeRef::Atomic(TAtomic::GenericParameter(parameter)) = node
                && let GenericParent::ClassLike(class_name) = parameter.defining_entity
                && let Some(template_type) = get_specialized_template_type(
                    codebase,
                    parameter.parameter_name,
                    class_name,
                    class_metadata,
                    type_parameters,
                )
            {
                template_result.add_lower_bound(parameter.parameter_name, parameter.defining_entity, template_type);
            }
        }

        if !template_result.lower_bounds.is_empty() {
            return_type = inferred_type_replacer::replace(&return_type, &template_result, codebase);
        }

        resolve_unbound_generic_parameters(codebase, class_metadata, type_parameters, &mut return_type);
    }

    let expansion_options = TypeExpansionOptions {
        self_class: Some(class_metadata.name),
        static_class_type: StaticClassType::Name(class_metadata.name),
        ..Default::default()
    };
    expander::expand_union(codebase, &mut return_type, &expansion_options);
    Some(return_type)
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use mago_word::word;

    use crate::metadata::CodebaseMetadata;
    use crate::ttype::atomic::TAtomic;
    use crate::ttype::atomic::object::TObject;
    use crate::ttype::atomic::object::named::TNamedObject;
    use crate::ttype::combiner::CombinerOptions;
    use crate::ttype::flags::UnionFlags;
    use crate::ttype::union::TUnion;

    use super::add_optional_union_type;
    use super::add_optional_union_type_rc;
    use super::combine_owned_union_types_rc;
    use super::combine_union_types;
    use super::combine_union_types_rc;
    use super::get_empty_keyed_array;
    use super::get_int;
    use super::get_list;
    use super::get_mixed;
    use super::get_never;
    use super::get_string;
    use super::intersect_union_types;

    fn assert_exact(actual: &TUnion, expected: &TUnion) {
        assert_eq!(actual.types, expected.types);
        assert_eq!(actual.flags, expected.flags);
    }

    #[test]
    fn array_intersections_preserve_callable_constraints_and_reject_objects() {
        use super::TType;
        use super::atomic::TAtomic;
        use super::atomic::array::{TArray, keyed::TKeyedArray};
        use std::sync::Arc;

        let codebase = CodebaseMetadata::new();
        let signature = super::get_mixed_callable().get_single().clone();
        let mut callable =
            TArray::Keyed(TKeyedArray::new_with_parameters(Arc::new(get_mixed()), Arc::new(get_mixed())));
        callable.add_intersection_type(signature.clone());
        let callable = TUnion::from_atomic(TAtomic::Array(callable));
        let strings = get_list(get_string());
        for (left, right) in [(&callable, &strings), (&strings, &callable)] {
            let result = super::intersect_union_types(left, right, &codebase).unwrap();
            let TAtomic::Array(array) = result.get_single() else { panic!("concrete array") };
            assert_eq!(array.callable(), Some(&signature));
            assert!(array.is_list());
            assert_eq!(
                super::get_array_value_parameter(array, &codebase),
                TUnion::from_vec(vec![
                    super::get_class_string().get_single().clone(),
                    super::get_truthy_string().get_single().clone(),
                ])
            );
        }
        let object = super::get_named_object(mago_word::word("Example"), None);
        for (left, right) in [(&callable, &object), (&object, &callable)] {
            assert!(super::intersect_union_types(left, right, &codebase).is_none());
        }
    }

    #[test]
    fn intersecting_callable_arrays_checks_both_element_and_signature_constraints() {
        use std::sync::Arc;
        use super::TType;
        use super::atomic::TAtomic;
        use super::atomic::array::{TArray, keyed::TKeyedArray};
        use super::atomic::callable::{TCallable, TCallableSignature, parameter::TCallableParameter};
        use super::comparator::{ComparisonResult, atomic_comparator};

        let codebase = CodebaseMetadata::new();
        let signature = |argument| TAtomic::Callable(TCallable::Signature(
            TCallableSignature::new(false, false)
                .with_parameters(vec![TCallableParameter::new(Some(Arc::new(argument)), false, false, false)])
                .with_return_type(Some(Arc::new(get_string()))),
        ));
        let array = |values, callable| {
            let mut array = TArray::Keyed(TKeyedArray::new_with_parameters(Arc::new(get_mixed()), Arc::new(values)));
            array.add_intersection_type(callable);
            TAtomic::Array(array)
        };
        let argument = TUnion::from_vec(vec![get_int().get_single().clone(), get_string().get_single().clone()]);
        let integers = array(get_string(), signature(get_int()));
        let any = array(get_mixed(), signature(argument.clone()));
        for (left, right) in [(&integers, &any), (&any, &integers)] {
            assert!(!atomic_comparator::is_contained_by(&codebase, left, right, false, &mut ComparisonResult::new()));
            let result = super::intersect_union_types(
                &TUnion::from_atomic(left.clone()), &TUnion::from_atomic(right.clone()), &codebase,
            ).unwrap();
            let TAtomic::Array(result) = result.get_single() else { panic!("concrete array") };
            assert_eq!(result.callable(), Some(&signature(argument.clone())));
            assert!(result.callable_array_view(&codebase).unwrap().known_items.as_ref().unwrap()
                .values().all(|(_, value)| !value.has_object_type()));
        }
    }

    #[test]
    fn rc_merges_keep_the_first_equal_union_and_all_its_flags() {
        let codebase = CodebaseMetadata::new();
        let ignored_flags = [
            UnionFlags::empty(),
            UnionFlags::POPULATED,
            UnionFlags::NULLSAFE_NULL,
            UnionFlags::POPULATED.union(UnionFlags::NULLSAFE_NULL),
        ];
        for first_flags in ignored_flags {
            for second_flags in ignored_flags {
                let mut first = get_int();
                let shared_flags = UnionFlags::HAD_TEMPLATE
                    .union(UnionFlags::BY_REFERENCE)
                    .union(UnionFlags::REFERENCE_FREE)
                    .union(UnionFlags::POSSIBLY_UNDEFINED_FROM_TRY)
                    .union(UnionFlags::POSSIBLY_UNDEFINED)
                    .union(UnionFlags::IGNORE_NULLABLE_ISSUES)
                    .union(UnionFlags::IGNORE_FALSABLE_ISSUES)
                    .union(UnionFlags::FROM_TEMPLATE_DEFAULT)
                    .union(UnionFlags::FROM_UNSPECIFIED_TEMPLATE);
                first.flags = first_flags.union(shared_flags);
                let mut second = first.clone();
                second.flags = second_flags.union(shared_flags);
                let first = Rc::new(first);
                let second = Rc::new(second);
                assert!(!Rc::ptr_eq(&first, &second));
                assert_eq!(first, second);

                let expected = combine_union_types(&first, &second, &codebase, CombinerOptions::default());
                let actual = combine_union_types_rc(&first, &second, &codebase, CombinerOptions::default());
                assert_exact(&actual, &expected);
                assert!(Rc::ptr_eq(&actual, &first));

                let expected = add_optional_union_type((*first).clone(), Some(&second), &codebase);
                let actual = add_optional_union_type_rc(&first, Some(&second), &codebase);
                assert_exact(&actual, &expected);
                assert!(Rc::ptr_eq(&actual, &first));
            }
        }
    }

    #[test]
    fn repeated_intersection_with_the_same_object_does_not_grow() {
        let codebase = CodebaseMetadata::new();
        let array_access = TUnion::from_atomic(TAtomic::Object(TObject::Named(TNamedObject::new(word("ArrayAccess")))));
        let mut narrowed = Some(array_access.clone());
        for _ in 0..3 {
            narrowed = narrowed.and_then(|narrowed| intersect_union_types(&narrowed, &array_access, &codebase));
        }

        assert_eq!(narrowed.map(|narrowed| narrowed.types), Some(array_access.types));
    }

    #[test]
    fn rc_merges_keep_identical_and_missing_optional_inputs() {
        let codebase = CodebaseMetadata::new();
        let first = Rc::new(get_int());
        assert!(Rc::ptr_eq(&combine_union_types_rc(&first, &first, &codebase, CombinerOptions::default()), &first));
        assert!(Rc::ptr_eq(&add_optional_union_type_rc(&first, Some(&first), &codebase), &first));
        assert!(Rc::ptr_eq(&add_optional_union_type_rc(&first, None, &codebase), &first));
    }

    #[test]
    fn rc_merges_match_owned_results_for_unequal_unions() {
        let codebase = CodebaseMetadata::new();
        let first = Rc::new(get_int());
        for flag in [
            UnionFlags::HAD_TEMPLATE,
            UnionFlags::BY_REFERENCE,
            UnionFlags::REFERENCE_FREE,
            UnionFlags::POSSIBLY_UNDEFINED_FROM_TRY,
            UnionFlags::POSSIBLY_UNDEFINED,
            UnionFlags::IGNORE_NULLABLE_ISSUES,
            UnionFlags::IGNORE_FALSABLE_ISSUES,
            UnionFlags::FROM_TEMPLATE_DEFAULT,
            UnionFlags::FROM_UNSPECIFIED_TEMPLATE,
        ] {
            for mut second in [get_int(), get_string()] {
                second.flags = flag.union(UnionFlags::POPULATED);
                let second = Rc::new(second);
                assert_ne!(first, second);
                assert_exact(
                    &combine_union_types_rc(&first, &second, &codebase, CombinerOptions::default()),
                    &combine_union_types(&first, &second, &codebase, CombinerOptions::default()),
                );
                assert_exact(
                    &add_optional_union_type_rc(&first, Some(&second), &codebase),
                    &add_optional_union_type((*first).clone(), Some(&second), &codebase),
                );
            }
        }
    }

    #[test]
    fn consuming_rc_merges_match_borrowed_types_flags_and_shared_snapshots() {
        let codebase = CodebaseMetadata::new();
        let types = [get_int(), get_string(), get_never(), get_mixed(), get_empty_keyed_array(), get_list(get_int())];
        let flags = [
            UnionFlags::empty(),
            UnionFlags::HAD_TEMPLATE,
            UnionFlags::BY_REFERENCE,
            UnionFlags::REFERENCE_FREE,
            UnionFlags::POSSIBLY_UNDEFINED_FROM_TRY,
            UnionFlags::POSSIBLY_UNDEFINED,
            UnionFlags::IGNORE_NULLABLE_ISSUES,
            UnionFlags::IGNORE_FALSABLE_ISSUES,
            UnionFlags::FROM_TEMPLATE_DEFAULT,
            UnionFlags::FROM_UNSPECIFIED_TEMPLATE,
            UnionFlags::POPULATED,
            UnionFlags::NULLSAFE_NULL,
        ];

        for first_type in &types {
            for second_type in &types {
                for first_flags in flags {
                    for second_flags in flags {
                        let mut first = first_type.clone();
                        first.flags = first_flags;
                        let mut second = second_type.clone();
                        second.flags = second_flags;
                        let second = Rc::new(second);
                        let expected = combine_union_types(&first, &second, &codebase, CombinerOptions::default());

                        let shared = Rc::new(first.clone());
                        let actual = combine_owned_union_types_rc(
                            Rc::clone(&shared),
                            &second,
                            &codebase,
                            CombinerOptions::default(),
                        );
                        assert_exact(&actual, &expected);
                        assert_exact(&shared, &first);

                        let unique = Rc::new(first);
                        let original_pointer = Rc::as_ptr(&unique);
                        let equal = unique == second;
                        let actual =
                            combine_owned_union_types_rc(unique, &second, &codebase, CombinerOptions::default());
                        assert_exact(&actual, &expected);
                        if equal {
                            assert!(std::ptr::eq(Rc::as_ptr(&actual), original_pointer));
                        }
                    }
                }
            }
        }
    }
}

/// Drops each object intersection that another member of the union already contains, as PHPStan's
/// `TypeCombinator::union` removes a member when another one is a supertype of it. Without this, an
/// intersection of two unions of interfaces multiplies out, and the next narrowing multiplies it again.
/// Only plain names take part: `X1&X2…` is inside `Y1&Y2…` when every `Yj` is a parent of some `Xi`.
fn drop_absorbed_intersections(atomics: &mut Vec<TAtomic>, codebase: &CodebaseMetadata) {
    fn names(atomic: &TAtomic) -> Option<Vec<Word>> {
        fn plain(named: &TNamedObject) -> bool {
            named.type_parameters.is_none()
                && named.subtracted_type.is_none()
                && !named.is_static
                && !named.is_this
                && !named.is_exact
        }
        let TAtomic::Object(TObject::Named(root)) = atomic else {
            return None;
        };
        if !plain(root) {
            return None;
        }
        let mut names = vec![root.name.clone()];
        for part in root.intersection_types.iter().flat_map(|parts| parts.iter()) {
            match part {
                TAtomic::Object(TObject::Named(part)) if plain(part) && part.intersection_types.is_none() => {
                    names.push(part.name.clone());
                }
                _ => return None,
            }
        }
        Some(names)
    }

    if atomics.len() < 2
        || !atomics.iter().any(|atomic| matches!(atomic, TAtomic::Object(TObject::Named(named)) if named.has_intersection_types()))
    {
        return;
    }

    let mut parts: Vec<_> = atomics.iter().map(names).collect();
    let inside = |input: &[Word], container: &[Word]| {
        container.iter().all(|parent| input.iter().any(|child| codebase.is_instance_of(child.as_bytes(), parent.as_bytes())))
    };
    let mut index = 0;
    while index < parts.len() {
        let absorbed = parts[index].as_deref().filter(|names| names.len() > 1).is_some_and(|input| {
            parts.iter().enumerate().any(|(other, container)| {
                other != index
                    && container.as_deref().is_some_and(|container| {
                        inside(input, container) && (other < index || !inside(container, input))
                    })
            })
        });
        if absorbed {
            parts.remove(index);
            atomics.remove(index);
        } else {
            index += 1;
        }
    }
}
