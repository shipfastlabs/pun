use std::sync::Arc;
use std::sync::LazyLock;

use foldhash::HashSet;

use mago_word::Word;
use mago_word::ascii_lowercase_word;
use mago_word::word;

static ATOM_FALSE: LazyLock<Word> = LazyLock::new(|| word("false"));
static ATOM_TRUE: LazyLock<Word> = LazyLock::new(|| word("true"));
static ATOM_BOOL: LazyLock<Word> = LazyLock::new(|| word("bool"));
static ATOM_NULL: LazyLock<Word> = LazyLock::new(|| word("null"));
static ATOM_STRING: LazyLock<Word> = LazyLock::new(|| word("string"));
static ATOM_FLOAT: LazyLock<Word> = LazyLock::new(|| word("float"));
static ATOM_SPECIAL_FLOATS: LazyLock<[Word; 3]> =
    LazyLock::new(|| [word("positive-infinite-float"), word("negative-infinite-float"), word("nan-float")]);
static ATOM_INT: LazyLock<Word> = LazyLock::new(|| word("int"));
static ATOM_MIXED: LazyLock<Word> = LazyLock::new(|| word("mixed"));
static ATOM_SCALAR: LazyLock<Word> = LazyLock::new(|| word("scalar"));
static ATOM_ARRAY_KEY: LazyLock<Word> = LazyLock::new(|| word("array-key"));
static ATOM_NUMERIC: LazyLock<Word> = LazyLock::new(|| word("numeric"));
static ATOM_NEVER: LazyLock<Word> = LazyLock::new(|| word("never"));

use crate::metadata::CodebaseMetadata;
use crate::symbol::SymbolKind;
use crate::ttype::TType;
use crate::ttype::atomic::TAtomic;
use crate::ttype::atomic::array::TArray;
use crate::ttype::atomic::array::key::ArrayKey;
use crate::ttype::atomic::array::keyed::KnownItems;
use crate::ttype::atomic::array::keyed::TKeyedArray;
use crate::ttype::atomic::array::list::TList;
use crate::ttype::atomic::callable::TCallable;
use crate::ttype::atomic::callable::TCallableSignature;
use crate::ttype::atomic::mixed::TMixed;
use crate::ttype::atomic::mixed::truthiness::TMixedTruthiness;
use crate::ttype::atomic::object::TObject;
#[cfg(test)]
use crate::ttype::atomic::object::named::TNamedObject;
use crate::ttype::atomic::reference::TReference;
use crate::ttype::atomic::resource::TResource;
use crate::ttype::atomic::scalar::TScalar;
use crate::ttype::atomic::scalar::class_like_string::TClassLikeString;
use crate::ttype::atomic::scalar::float::TFloat;
use crate::ttype::atomic::scalar::int::TInteger;
use crate::ttype::atomic::scalar::string::TString;
use crate::ttype::combination::CombinationFlags;
use crate::ttype::combination::TypeCombination;
use crate::ttype::combine_union_types;
use crate::ttype::comparator::ComparisonResult;
use crate::ttype::comparator::array_comparator::is_array_contained_by_array;
use crate::ttype::comparator::atomic_comparator;
use crate::ttype::comparator::union_comparator;
use crate::ttype::flags::UnionFlags;
use crate::ttype::get_arraykey;
use crate::ttype::is_atomic_intersection_contained_by;
use crate::ttype::template::variance::Variance;
use crate::ttype::union::TUnion;

/// Default maximum number of sealed arrays to track before generalizing.
///
/// When combining array types, sealed arrays (arrays with known literal elements)
/// are accumulated for later comparison. If the number of sealed arrays exceeds
/// this threshold, they are immediately generalized to prevent O(n²) complexity
/// in `finalize_sealed_arrays` and excessive memory usage.
pub const DEFAULT_ARRAY_COMBINATION_THRESHOLD: u16 = 32;

/// Default maximum number of literal strings to track before generalizing to string.
///
/// When combining types with many different literal string values, tracking each
/// literal individually causes O(n) memory and O(n²) comparison time.
/// Once the threshold is exceeded, we generalize to the base string type.
pub const DEFAULT_STRING_COMBINATION_THRESHOLD: u16 = 128;

/// Default maximum number of literal integers to track before generalizing to int.
///
/// When combining types with many different literal integer values, tracking each
/// literal individually causes O(n) memory and O(n²) comparison time.
/// Once the threshold is exceeded, we generalize to the base int type.
pub const DEFAULT_INTEGER_COMBINATION_THRESHOLD: u16 = 128;

/// Options for controlling type combination behavior.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CombinerOptions {
    /// When true, empty arrays are overwritten by non-empty arrays during combination.
    pub overwrite_empty_array: bool,
    /// When true, an empty array makes the keys of array shapes optional instead of staying apart.
    pub fold_empty_array: bool,
    /// When true, array shapes join into one shape whose keys are optional where a member lacks them, as PHPStan's
    /// MutatingScope::generalizeWith() joins the passes of a loop.
    pub merge_array_shapes: bool,
    /// Maximum number of sealed arrays to track before generalizing.
    pub array_combination_threshold: u16,
    /// Maximum number of literal strings to track before generalizing to string.
    pub string_combination_threshold: u16,
    /// Maximum number of literal integers to track before generalizing to int.
    pub integer_combination_threshold: u16,
}

impl Default for CombinerOptions {
    fn default() -> Self {
        Self {
            overwrite_empty_array: false,
            fold_empty_array: false,
            merge_array_shapes: false,
            array_combination_threshold: DEFAULT_ARRAY_COMBINATION_THRESHOLD,
            string_combination_threshold: DEFAULT_STRING_COMBINATION_THRESHOLD,
            integer_combination_threshold: DEFAULT_INTEGER_COMBINATION_THRESHOLD,
        }
    }
}

impl CombinerOptions {
    /// The options for combining the types nested inside an array or generic: an empty array there is a value of its
    /// own, never overwritten.
    #[must_use]
    pub fn nested(self) -> Self {
        Self { overwrite_empty_array: false, fold_empty_array: false, ..self }
    }

    /// Create options with overwrite_empty_array set to true.
    #[inline]
    #[must_use]
    pub fn with_overwrite_empty_array(mut self) -> Self {
        self.overwrite_empty_array = true;
        self
    }

    /// Create options with a custom array combination threshold.
    #[inline]
    #[must_use]
    pub fn with_array_combination_threshold(mut self, threshold: u16) -> Self {
        self.array_combination_threshold = threshold;
        self
    }

    /// Create options with a custom string combination threshold.
    #[inline]
    #[must_use]
    pub fn with_string_combination_threshold(mut self, threshold: u16) -> Self {
        self.string_combination_threshold = threshold;
        self
    }

    /// Create options with a custom integer combination threshold.
    #[inline]
    #[must_use]
    pub fn with_integer_combination_threshold(mut self, threshold: u16) -> Self {
        self.integer_combination_threshold = threshold;
        self
    }
}

pub fn combine_preserving_array_shapes(
    types: Vec<TAtomic>,
    codebase: &CodebaseMetadata,
    options: CombinerOptions,
) -> Vec<TAtomic> {
    if types.iter().filter(|atomic| atomic.is_array()).count() < 2
        && !types.iter().any(|atomic| matches!(atomic, TAtomic::Array(array) if array.callable().is_some()))
    {
        return combine(types, codebase, options);
    }

    let (mut array_types, other_types): (Vec<_>, Vec<_>) = types.into_iter().partition(TAtomic::is_array);
    let mut combined_types = if other_types.is_empty() { Vec::new() } else { combine(other_types, codebase, options) };

    if combined_types
        .iter()
        .any(|atomic| matches!(atomic, TAtomic::Mixed(mixed) if mixed.is_vanilla() && !mixed.is_isset_from_loop()))
    {
        return combined_types;
    }

    combined_types
        .retain(|atomic| !atomic.is_never() && !matches!(atomic, TAtomic::Mixed(mixed) if mixed.is_isset_from_loop()));

    combined_types.append(&mut array_types);
    combined_types.sort_unstable();
    combined_types.dedup();

    combined_types
}

pub fn combine(types: Vec<TAtomic>, codebase: &CodebaseMetadata, options: CombinerOptions) -> Vec<TAtomic> {
    if types.is_empty() {
        debug_assert!(false, "combine() received an empty Vec; this is a caller bug");

        return vec![TAtomic::Never];
    }

    if types.len() == 1 {
        return types;
    }

    let types = combine_key_templates(types, codebase);
    // An incoming callable absorbs its narrowed array/object alternatives at real-edge joins.
    // Keep distinct callable origins; only remove non-callable atomics proven to be subtypes.
    let mut types = types;
    // An unnamed literal class string is narrower than class-string and literal-string,
    // but does not absorb either. Compare structurally, never through a fabricated name.
    let literal_class_string = TAtomic::Scalar(TScalar::ClassLikeString(TClassLikeString::LiteralAny));
    if types.contains(&literal_class_string) {
        let absorbed = types.iter().any(|other| {
            other != &literal_class_string
                && atomic_comparator::is_contained_by(
                    codebase, &literal_class_string, other, false, &mut ComparisonResult::new(),
                )
        });
        if absorbed {
            types.retain(|atomic| atomic != &literal_class_string);
        } else {
            types.retain(|atomic| {
                atomic == &literal_class_string
                    || !atomic_comparator::is_contained_by(
                        codebase, atomic, &literal_class_string, false, &mut ComparisonResult::new(),
                    )
            });
        }
    }
    let callables: Vec<_> = types.iter().filter(|atomic| matches!(atomic, TAtomic::Callable(_))).cloned().collect();
    types.retain(|atomic| {
        matches!(atomic, TAtomic::Callable(_))
            || !callables.iter().any(|callable| {
                let mut result = ComparisonResult::new();
                atomic_comparator::is_contained_by(codebase, atomic, callable, false, &mut result)
                    && !result.is_only_accepted
            })
    });
    if types.len() == 1 {
        return types;
    }

    let is_explicit_mixed = types.iter().filter_map(|atomic| {
        if let TAtomic::Mixed(mixed) = atomic { Some(mixed.is_explicit()) } else { None }
    }).all(|explicit| explicit);

    // A union of truthy operands cannot introduce a falsy value. Keep the legacy
    // truthy/non-null identity rather than reinterpreting its excluded set through
    // can-be-callable (which is deliberately permissive for unknown strings).
    if types.iter().any(|atomic| matches!(atomic, TAtomic::Mixed(mixed) if mixed.is_truthy()))
        && types.iter().all(TAtomic::is_truthy)
    {
        return vec![TAtomic::Mixed(TMixed::truthy().with_is_explicit(is_explicit_mixed))];
    }

    // PHPStan keeps the first unconstrained mixed operand, including ErrorType.
    // Do not make an error marker infectious when ordinary mixed comes first.
    if types.iter().any(|atomic| matches!(atomic, TAtomic::Mixed(mixed) if mixed.is_error() || mixed.get_subtracted_type().is_some()))
        && let Some(mixed) = types.iter().filter(|atomic| {
            matches!(atomic, TAtomic::Mixed(mixed) if mixed.is_vanilla() && (!mixed.is_isset_from_loop() || mixed.is_error()))
        }).min_by_key(|atomic| matches!(atomic, TAtomic::Mixed(mixed) if mixed.is_explicit()))
    {
        return vec![mixed.clone()];
    }

    if let Some(excluded) = types.iter().find_map(|atomic| {
        if let TAtomic::Mixed(mixed) = atomic { mixed.effective_subtracted_type() } else { None }
    }) {
        return vec![TAtomic::Mixed(crate::ttype::atomic::mixed::subtraction::union(
            &excluded, &TUnion::from_vec(types.clone()), codebase,
        ).with_is_explicit(is_explicit_mixed))];
    }

    // A callable intersection is a constraint on one array alternative, not an element type.
    // Folding it into ordinary array parameters would either erase it or infect an unrelated tuple.
    if types.iter().any(|atomic| matches!(atomic, TAtomic::Array(array) if array.callable().is_some())) {
        return combine_preserving_array_shapes(types, codebase, options);
    }

    // Equal positive object identities combine their negative constraints, not their
    // class names alone. Generic arguments and static/$this remain part of that identity.
    let mut types = types;
    if types.iter().any(|atomic| matches!(atomic, TAtomic::Object(TObject::Named(object)) if object.subtracted_type.is_some())) {
        let mut i = 0;
        while i < types.len() {
            let mut j = i + 1;
            while j < types.len() {
                if let (TAtomic::Object(TObject::Named(left)), TAtomic::Object(TObject::Named(right))) = (&types[i], &types[j])
                    && (left.subtracted_type.is_some() || right.subtracted_type.is_some())
                    && left.clone().with_subtracted_type(None) == right.clone().with_subtracted_type(None)
                {
                    let (object, excluded, other) = match &left.subtracted_type {
                        Some(excluded) => (left, excluded, &types[j]),
                        None => (right, right.subtracted_type.as_ref().unwrap(), &types[i]),
                    };
                    let remaining = crate::ttype::atomic::mixed::subtraction::union(
                        excluded, &TUnion::from_atomic(other.clone()), codebase,
                    );
                    types[i] = TAtomic::Object(TObject::Named(object.clone().with_subtracted_type(remaining.get_subtracted_type().cloned())));
                    types.remove(j);
                } else {
                    j += 1;
                }
            }
            i += 1;
        }
    }

    // TypeCombinator combines distinct arrays through getIterableKeyType(), which converts
    // an unconstrained mixed key to array-key. Equal arrays retain their declared parameters.
    let normalize_array_keys = types.iter().find(|atomic| atomic.is_array()).is_some_and(|first| {
        types.iter().any(|atomic| atomic.is_array() && atomic != first)
    });
    let mut combination = TypeCombination::new();
    let reduced_shapes = reduce_array_shapes(&mut types, codebase, options);
    let are_shapes_reduced = reduced_shapes.is_some();
    combination.sealed_arrays = reduced_shapes.unwrap_or_default();

    for mut atomic in types {
        if normalize_array_keys
            && let TAtomic::Array(TArray::Keyed(array)) = &mut atomic
            && let Some((key, _)) = &mut array.parameters
            && key.is_vanilla_mixed()
        {
            *key = Arc::new(get_arraykey());
        }
        if let TAtomic::Derived(derived) = atomic {
            combination.derived_types.insert(derived);
            continue;
        }

        scrape_type_properties(atomic, &mut combination, codebase, options);
    }

    combination.integers.sort_unstable();
    combination.integers.dedup();
    combination.literal_floats.sort_unstable();
    combination.literal_floats.dedup();
    match combination.value_types.get(&*ATOM_FLOAT) {
        Some(TAtomic::Scalar(TScalar::Float(TFloat::Float))) => {
            for id in ATOM_SPECIAL_FLOATS.iter() {
                combination.value_types.remove(id);
            }
        }
        Some(TAtomic::Scalar(TScalar::Float(TFloat::Finite)))
            if ATOM_SPECIAL_FLOATS.iter().all(|id| combination.value_types.contains_key(id)) =>
        {
            for id in ATOM_SPECIAL_FLOATS.iter() {
                combination.value_types.remove(id);
            }

            combination.value_types.insert(*ATOM_FLOAT, TAtomic::Scalar(TScalar::float()));
        }
        _ => {}
    }

    if !are_shapes_reduced {
        finalize_sealed_arrays(&mut combination.sealed_arrays, codebase);
    }

    let is_falsy_mixed = combination.flags.falsy_mixed().unwrap_or(false);
    let is_truthy_mixed = combination.flags.truthy_mixed().unwrap_or(false);
    let is_nonnull_mixed = combination.flags.nonnull_mixed().unwrap_or(false);

    if is_falsy_mixed
        || is_nonnull_mixed
        || combination.flags.contains(CombinationFlags::GENERIC_MIXED)
        || is_truthy_mixed
    {
        return vec![TAtomic::Mixed(TMixed::new().with_is_non_null(is_nonnull_mixed).with_truthiness(
            if is_truthy_mixed && !is_falsy_mixed {
                TMixedTruthiness::Truthy
            } else if is_falsy_mixed && !is_truthy_mixed {
                TMixedTruthiness::Falsy
            } else {
                TMixedTruthiness::Undetermined
            },
        ).with_is_explicit(is_explicit_mixed))];
    } else if combination.flags.contains(CombinationFlags::HAS_MIXED) {
        return vec![TAtomic::Mixed(TMixed::new())];
    }

    // `never` is the bottom type, absorbed by any other member of the union.
    let callable_collision_count: usize = combination.callable_collisions.values().map(Vec::len).sum();
    if combination.value_types.len() + combination.named_objects.len() + callable_collision_count > 1 {
        combination.value_types.remove(&*ATOM_NEVER);
    }

    if combination.is_simple() {
        if combination.value_types.contains_key(&*ATOM_FALSE) {
            return vec![TAtomic::Scalar(TScalar::r#false())];
        }

        if combination.value_types.contains_key(&*ATOM_TRUE) {
            return vec![TAtomic::Scalar(TScalar::r#true())];
        }

        return combination.value_types.into_values().collect();
    }

    if combination.value_types.contains_key(&*ATOM_FALSE) && combination.value_types.contains_key(&*ATOM_TRUE) {
        combination.value_types.remove(&*ATOM_FALSE);
        combination.value_types.remove(&*ATOM_TRUE);
        combination.value_types.insert(*ATOM_BOOL, TAtomic::Scalar(TScalar::bool()));
    }

    let generic_scalar = combination.value_types.get(&*ATOM_STRING).is_some_and(
        |string| matches!(string, TAtomic::Scalar(TScalar::String(string)) if *string == TString::general()),
    ) && combination.value_types.contains_key(&*ATOM_FLOAT)
        && combination.value_types.contains_key(&*ATOM_BOOL)
        && combination.integers.iter().any(super::atomic::scalar::int::TInteger::is_unspecified);
    let integer_types = if generic_scalar { Vec::new() } else { TInteger::combine(combination.integers) };
    let resource_count =
        usize::from(combination.flags.intersects(
            CombinationFlags::RESOURCE | CombinationFlags::OPEN_RESOURCE | CombinationFlags::CLOSED_RESOURCE,
        ));
    let array_count = usize::from(combination.flags.contains(CombinationFlags::HAS_KEYED_ARRAY))
        + usize::from(combination.list_array_parameter.is_some())
        + combination.sealed_arrays.len();
    let array_count = array_count.max(usize::from(combination.flags.contains(CombinationFlags::HAS_EMPTY_ARRAY)));
    let value_type_count = combination.value_types.len() - usize::from(generic_scalar) * 3;
    let estimated_capacity = combination.derived_types.len()
        + integer_types.len()
        + combination.literal_floats.len()
        + combination.enum_names.len()
        + value_type_count
        + callable_collision_count
        + resource_count
        + array_count
        + combination.named_objects.len()
        + combination.literal_strings.len()
        + usize::from(generic_scalar);

    let mut new_types = Vec::with_capacity(estimated_capacity);
    for derived_type in combination.derived_types {
        new_types.push(TAtomic::Derived(derived_type));
    }

    if combination.flags.contains(CombinationFlags::RESOURCE) {
        new_types.push(TAtomic::Resource(TResource { closed: None }));
    } else {
        let open = combination.flags.contains(CombinationFlags::OPEN_RESOURCE);
        let closed = combination.flags.contains(CombinationFlags::CLOSED_RESOURCE);
        match (open, closed) {
            (true, true) => {
                new_types.push(TAtomic::Resource(TResource { closed: None }));
            }
            (true, false) => {
                new_types.push(TAtomic::Resource(TResource { closed: Some(false) }));
            }
            (false, true) => {
                new_types.push(TAtomic::Resource(TResource { closed: Some(true) }));
            }
            _ => {
                // No resource type, do nothing
            }
        }
    }

    let arrays_start = new_types.len();

    if combination.flags.contains(CombinationFlags::HAS_KEYED_ARRAY) {
        new_types.push(TAtomic::Array(TArray::Keyed(TKeyedArray {
            known_items: if combination.keyed_array_entries.is_empty() {
                None
            } else {
                Some(combination.keyed_array_entries.into())
            },
            parameters: if let Some((k, v)) = combination.keyed_array_parameters {
                Some((Arc::new(k), Arc::new(v)))
            } else {
                None
            },
            non_empty: combination.flags.contains(CombinationFlags::KEYED_ARRAY_ALWAYS_FILLED),
            known_non_list: combination.flags.contains(CombinationFlags::KEYED_ARRAY_KNOWN_NON_LIST),
            callable: None,
        })));
    }

    if let Some(list_parameter) = combination.list_array_parameter {
        new_types.push(TAtomic::Array(TArray::List(TList {
            known_elements: if combination.list_array_entries.is_empty() {
                None
            } else {
                Some(combination.list_array_entries.into())
            },
            element_type: Arc::new(list_parameter),
            non_empty: combination.flags.contains(CombinationFlags::LIST_ARRAY_ALWAYS_FILLED),
            known_count: None,
            callable: None,
        })));
    }

    new_types.extend(combination.sealed_arrays.into_iter().map(TAtomic::Array));

    if combination.flags.contains(CombinationFlags::HAS_EMPTY_ARRAY)
        && !absorb_empty_array(&mut new_types[arrays_start..], options.overwrite_empty_array)
    {
        let kept_apart = new_types.len() > arrays_start;
        new_types.push(TAtomic::Array(TArray::Keyed(TKeyedArray {
            known_items: kept_apart.then(Default::default),
            parameters: None,
            non_empty: false,
            known_non_list: false,
            callable: None,
        })));
    }

    new_types.extend(combination.literal_strings.into_iter().map(|s| TAtomic::Scalar(TScalar::literal_string(s))));

    if generic_scalar {
        combination.value_types.remove(&*ATOM_STRING);
        combination.value_types.remove(&*ATOM_FLOAT);
        combination.value_types.remove(&*ATOM_BOOL);

        new_types.push(TAtomic::Scalar(TScalar::Generic));
    }

    new_types.extend(integer_types);
    new_types.extend(combination.literal_floats.into_iter().map(|f| TAtomic::Scalar(TScalar::literal_float(f.into()))));

    for (enum_name, enum_case) in combination.enum_names {
        if combination.value_types.contains_key(&enum_name)
            || combination.named_objects.iter().any(|object| object.get_id() == enum_name) {
            continue;
        }

        let enum_object = match enum_case {
            Some(case) => TAtomic::Object(TObject::new_enum_case(enum_name, case)),
            None => TAtomic::Object(TObject::new_enum(enum_name)),
        };

        combination.value_types.insert(enum_object.get_id(), enum_object);
    }

    let mut has_never = combination.value_types.contains_key(&*ATOM_NEVER);

    // Pun: `object` holds a class that can't be found, which is a reference, as it holds any other class.
    if combination.flags.contains(CombinationFlags::HAS_OBJECT_TOP_TYPE) {
        combination.value_types.retain(|_, atomic| !matches!(atomic, TAtomic::Reference(TReference::Symbol { .. })));
    }

    let combination_value_type_count = combination.value_types.len() + combination.named_objects.len() + callable_collision_count;
    let mixed_from_loop_isset = combination.flags.mixed_from_loop_isset().unwrap_or(false);

    for atomic in combination.value_types.into_values()
        .chain(combination.named_objects)
        .chain(combination.callable_collisions.into_values().flatten()) {
        let tc = usize::from(has_never);
        if atomic.is_mixed()
            && mixed_from_loop_isset
            && (combination_value_type_count > (tc + 1) || new_types.len() > tc)
        {
            continue;
        }

        if (atomic.is_never() || atomic.is_templated_as_never())
            && (combination_value_type_count > 1 || !new_types.is_empty())
        {
            has_never = true;
            continue;
        }

        new_types.push(atomic);
    }

    if new_types.is_empty() {
        debug_assert!(has_never, "combine(): empty result without a `never` atomic in the combination");

        return vec![TAtomic::Never];
    }

    crate::ttype::drop_absorbed_missing_classes(&mut new_types, codebase);

    new_types
}

/// Whether the other arrays take in `[]`. One without known keys only loses its non-empty flag:
/// `array{}|non-empty-list<int>` is `list<int>`. One with known keys keeps `[]` apart, so `array{}|array{a: int}`
/// stays a union and a read of `a` still warns. A sealed array that can be empty already holds it. Keyed arrays go
/// first, since writes keep a list a list and would hide keys later written to `[]`.
fn absorb_empty_array(arrays: &mut [TAtomic], overwrite_empty_array: bool) -> bool {
    if overwrite_empty_array {
        return !arrays.is_empty();
    }

    let has_keyed = arrays.iter().any(|atomic| matches!(atomic, TAtomic::Array(TArray::Keyed(_))));
    if arrays.iter().any(|atomic| {
        matches!(atomic, TAtomic::Array(array)
            if array.is_sealed() && !array.is_non_empty() && array.get_minimum_size() == 0
                && (!has_keyed || matches!(array, TArray::Keyed(_))))
    }) {
        return true;
    }

    let mut absorbed = false;
    for atomic in arrays {
        match atomic {
            TAtomic::Array(TArray::Keyed(keyed)) if keyed.known_items.as_deref().is_none_or(|items| items.is_empty()) => {
                keyed.non_empty = false;
                absorbed = true;
            }
            TAtomic::Array(TArray::List(list))
                if !has_keyed && list.known_elements.as_deref().is_none_or(|elements| elements.is_empty()) =>
            {
                list.non_empty = false;
                list.known_count = None;
                absorbed = true;
            }
            _ => {}
        }
    }

    absorbed
}

/// ConstantArrayTypeBuilder::ARRAY_COUNT_LIMIT, the number of values TypeCombinator::optimizeConstantArrays() keeps.
const ARRAY_COUNT_LIMIT: usize = 256;

/// A sealed array with known items, a list's under integer keys.
struct ArrayShape {
    items: Arc<KnownItems>,
    /// ConstantArrayType::isList() is yes: the keys are `0`, `1`, ... in that order, with none of them missing.
    is_list: bool,
    non_empty: bool,
    known_non_list: bool,
}

impl ArrayShape {
    fn new(array: &TArray) -> Option<Self> {
        if !array.is_sealed() || !array.has_known_items() {
            return None;
        }

        Some(match array {
            TArray::List(list) => Self {
                items: Arc::new(
                    list.known_elements
                        .iter()
                        .flat_map(|elements| elements.iter())
                        .map(|(index, entry)| (ArrayKey::Integer(*index as i64), entry.clone()))
                        .collect(),
                ),
                is_list: true,
                non_empty: list.non_empty,
                known_non_list: false,
            },
            TArray::Keyed(keyed) => {
                let items = keyed.known_items.clone()?;
                let has_list_keys =
                    items.keys().enumerate().all(|(index, key)| key.get_integer() == i64::try_from(index).ok());
                // inferIsListFromShape(): `array{0?: int, 1?: int}` may hold the key 1 alone
                let is_last_optional = items.values().rev().skip(1).all(|(optional, _)| !optional);

                Self {
                    items,
                    is_list: has_list_keys && is_last_optional,
                    non_empty: keyed.non_empty,
                    known_non_list: keyed.known_non_list,
                }
            }
        })
    }

    fn into_array(self) -> TArray {
        if !self.is_list {
            return TArray::Keyed(TKeyedArray {
                known_items: Some(self.items),
                parameters: None,
                non_empty: self.non_empty,
                known_non_list: self.known_non_list,
                callable: None,
            });
        }

        let elements = Arc::unwrap_or_clone(self.items)
            .into_iter()
            .filter_map(|(key, entry)| Some((usize::try_from(key.get_integer()?).ok()?, entry)))
            .collect();

        let mut list = TList::from_known_elements(elements);
        list.non_empty |= self.non_empty;

        TArray::List(list)
    }

    fn is_non_empty_list(&self) -> bool {
        self.is_list && (self.non_empty || self.items.values().any(|(optional, _)| !optional))
    }

    /// TypeCombinator::getConstantScalarValuesByKey(), of the literal integers and strings.
    fn get_literals(&self) -> Vec<(ArrayKey, Option<ArrayKey>)> {
        self.items
            .iter()
            .map(|(key, (_, value))| {
                let literal = match value.types.as_ref() {
                    [TAtomic::Scalar(TScalar::Integer(integer))] => integer.get_literal_value().map(ArrayKey::Integer),
                    [TAtomic::Scalar(TScalar::String(string))] => {
                        string.get_known_literal_atom().map(ArrayKey::String)
                    }
                    _ => None,
                };
                (*key, literal)
            })
            .collect()
    }

    /// The keys, optional or not, and whether they are a list's.
    fn signature(&self) -> (bool, Vec<(ArrayKey, bool)>) {
        (self.is_list, self.items.iter().map(|(key, (optional, _))| (*key, *optional)).collect())
    }

    /// ConstantArrayType::legacyIsKeysSupersetOf(): this shape has every key of `other` and at most one more required
    /// key, and the values at the shared keys can be equal; with the same keys, two or more, one value may differ.
    /// TypeCombinator::reduceArrays() also merges two shapes of one same key whose values make a single type.
    fn is_keys_superset_of(&self, other: &Self, codebase: &CodebaseMetadata, options: CombinerOptions) -> bool {
        if self.items.len() < other.items.len()
            || !other.items.keys().all(|key| self.items.contains_key(key))
            || self.items.iter().filter(|(key, (optional, _))| !optional && !other.items.contains_key(*key)).count() > 1
        {
            return false;
        }

        let mut unrelated_value_allowed = self.items.len() == other.items.len() && self.items.len() >= 2;
        for (key, (_, other_value)) in other.items.iter() {
            let value = &self.items[key].1;
            if can_values_be_equal(value, other_value, codebase) {
                continue;
            }
            if self.items.len() == 1 {
                return combine_union_types(value, other_value, codebase, options.nested()).types.len() == 1;
            }
            if !unrelated_value_allowed {
                return false;
            }
            unrelated_value_allowed = false;
        }

        true
    }

    /// ConstantArrayType::mergeWith(): the keys and their order are this shape's; one `other` may lack is optional.
    fn merge_with(&self, other: &Self, codebase: &CodebaseMetadata, options: CombinerOptions) -> Self {
        let items = self.items.iter().map(|(key, (optional, value))| {
            let entry = match other.items.get(key) {
                Some((other_optional, other_value)) => (
                    *optional || *other_optional,
                    combine_union_types(value, other_value, codebase, options.nested()),
                ),
                None => (true, value.clone()),
            };
            (*key, entry)
        });

        Self {
            items: Arc::new(items.collect()),
            is_list: self.is_list && other.is_list,
            non_empty: self.non_empty && other.non_empty,
            known_non_list: self.known_non_list && other.known_non_list,
        }
    }
}

/// TypeCombinator::haveDisjointConstantScalarValues(): two shapes that is_keys_superset_of() rejects either way, found
/// without comparing types, since a literal table has thousands of such pairs. Every row of it holds the same keys in
/// the same order; any other pair is left to the comparison.
fn have_disjoint_literals(left: &[(ArrayKey, Option<ArrayKey>)], right: &[(ArrayKey, Option<ArrayKey>)]) -> bool {
    left.len() == right.len()
        && left.len() >= 2
        && left
            .iter()
            .zip(right)
            .filter(|((left_key, left), (right_key, right))| {
                left_key == right_key && left.is_some() && right.is_some() && left != right
            })
            .nth(1)
            .is_some()
}

fn can_values_be_equal(left: &TUnion, right: &TUnion, codebase: &CodebaseMetadata) -> bool {
    left == right
        || left.types.iter().any(|left| {
            right.types.iter().any(|right| match (get_shape_entries(left), get_shape_entries(right)) {
                (Some(left), Some(right)) => can_shapes_be_equal(&left, &right, codebase),
                _ => atomic_comparator::can_be_identical(codebase, left, right, false, false),
            })
        })
}

type ShapeEntry<'shape> = (ArrayKey, &'shape (bool, TUnion));

/// The items of a sealed array with known items.
fn get_shape_entries(atomic: &TAtomic) -> Option<Vec<ShapeEntry<'_>>> {
    match atomic {
        TAtomic::Array(array) if !array.is_sealed() => None,
        TAtomic::Array(TArray::List(list)) => Some(
            list.known_elements
                .as_ref()?
                .iter()
                .map(|(index, entry)| (ArrayKey::Integer(*index as i64), entry))
                .collect(),
        ),
        TAtomic::Array(TArray::Keyed(keyed)) => {
            Some(keyed.known_items.as_ref()?.iter().map(|(key, entry)| (*key, entry)).collect())
        }
        _ => None,
    }
}

/// ConstantArrayType::isSuperTypeOf() is not `no`: neither shape requires a key the other lacks, and the values at the
/// shared keys can be equal.
fn can_shapes_be_equal(left: &[ShapeEntry<'_>], right: &[ShapeEntry<'_>], codebase: &CodebaseMetadata) -> bool {
    let fits = |entries: &[ShapeEntry<'_>], others: &[ShapeEntry<'_>], compare: bool| {
        entries.iter().enumerate().all(|(index, (key, (optional, value)))| {
            let other = others
                .get(index)
                .filter(|(other_key, _)| other_key == key)
                .or_else(|| others.iter().find(|(other_key, _)| other_key == key));

            match other {
                Some((_, (_, other_value))) => !compare || can_values_be_equal(value, other_value, codebase),
                None => *optional,
            }
        })
    };

    fits(right, left, false) && fits(left, right, true)
}

/// Pun: PHPStan's TypeCombinator::reduceArrays() for a union whose arrays are all array shapes. It takes the shapes out
/// of `types` and merges only a pair of which one covers the other's keys and values, so
/// `array{id: string, a: int}|array{id: string, b: int}` stays a union instead of making `a` and `b` optional.
/// `None` leaves the arrays in `types` to the general combination: a union with an array of unknown keys, one whose
/// empty array has to be folded into the shapes, and one that joins the passes of a loop.
fn reduce_array_shapes(
    types: &mut Vec<TAtomic>,
    codebase: &CodebaseMetadata,
    options: CombinerOptions,
) -> Option<Vec<TArray>> {
    if options.merge_array_shapes {
        return None;
    }

    let mut shapes = Vec::new();
    for atomic in types.iter() {
        let TAtomic::Array(array) = atomic else { continue };
        if !array.is_empty() {
            shapes.push(Some(ArrayShape::new(array)?));
        } else if options.fold_empty_array && !options.overwrite_empty_array {
            return None;
        }
    }
    if shapes.len() < 2 {
        return None;
    }

    let mut literals: Vec<_> = shapes.iter().flatten().map(|shape| Some(shape.get_literals())).collect();
    for i in 0..shapes.len() {
        for j in (i + 1)..shapes.len() {
            let Some(left) = &shapes[i] else { break };
            let Some(right) = &shapes[j] else { continue };
            if let (Some(left), Some(right)) = (&literals[i], &literals[j])
                && have_disjoint_literals(left, right)
            {
                continue;
            }
            // reduceArrays() tries the later shape first; the analyzer joins branches in the opposite order
            if left.is_keys_superset_of(right, codebase, options) {
                shapes[i] = Some(left.merge_with(right, codebase, options));
                literals[i] = None;
                shapes[j] = None;
            } else if right.items.len() > left.items.len() && right.is_keys_superset_of(left, codebase, options) {
                shapes[j] = Some(right.merge_with(left, codebase, options));
                literals[j] = None;
                shapes[i] = None;
            }
        }
    }

    types.retain(|atomic| !matches!(atomic, TAtomic::Array(array) if !array.is_empty()));

    let mut shapes: Vec<ArrayShape> = shapes.into_iter().flatten().collect();
    // keyed shapes go by size, as in finalize_sealed_arrays(): narrowing a nested offset relies on it
    if !shapes.iter().any(|shape| shape.is_list) {
        shapes.sort_by_key(|shape| shape.items.len());
    }
    let mut arrays = Vec::new();
    // the end of reduceArrays(): lists of several lengths, as a loop that appends makes them, keep their values only
    let mut lists = shapes.iter().filter(|shape| shape.is_non_empty_list());
    if lists.clone().map(count_shape_values).sum::<usize>() > ARRAY_COUNT_LIMIT
        && let Some(first) = lists.next()
        && lists.any(|list| list.signature() != first.signature())
    {
        let lists = shapes.iter().filter(|shape| shape.is_non_empty_list());
        let values = lists.flat_map(|list| list.items.values()).flat_map(|(_, value)| value.types.iter().cloned());
        let value = TUnion::from_vec(combine(values.collect(), codebase, options.nested()));
        arrays.push(TArray::List(TList::new_non_empty(Arc::new(value))));
        shapes.retain(|shape| !shape.is_non_empty_list());
    }

    let is_oversized = |shapes: &[ArrayShape]| shapes.iter().map(count_shape_values).sum::<usize>() > ARRAY_COUNT_LIMIT;
    if is_oversized(&shapes) {
        shapes = merge_shapes_with_same_keys(shapes, codebase, options);
    }
    if is_oversized(&shapes) {
        arrays.push(generalize_array_shapes(&shapes, codebase, options));
    } else {
        arrays.extend(shapes.into_iter().map(ArrayShape::into_array));
    }

    Some(arrays)
}

/// TypeCombinator::countConstantArrayValueTypes(): the values of the shape and of the shapes nested in it.
fn count_shape_values(shape: &ArrayShape) -> usize {
    fn nested((_, value): &(bool, TUnion)) -> usize {
        let arrays = value.types.iter().filter_map(|atomic| match atomic {
            TAtomic::Array(TArray::List(list)) => {
                list.known_elements.as_ref().map(|elements| elements.values().map(nested).sum::<usize>())
            }
            TAtomic::Array(TArray::Keyed(keyed)) => {
                keyed.known_items.as_ref().map(|items| items.values().map(nested).sum::<usize>())
            }
            _ => None,
        });

        1 + arrays.sum::<usize>()
    }

    shape.items.values().map(nested).sum()
}

/// TypeCombinator::optimizeConstantArrays(), the first stage: the shapes with one signature merge into one.
fn merge_shapes_with_same_keys(
    shapes: Vec<ArrayShape>,
    codebase: &CodebaseMetadata,
    options: CombinerOptions,
) -> Vec<ArrayShape> {
    let mut groups: indexmap::IndexMap<_, ArrayShape> = indexmap::IndexMap::new();
    for shape in shapes {
        let signature = shape.signature();
        let merged = match groups.get(&signature) {
            Some(group) => group.merge_with(&shape, codebase, options),
            None => shape,
        };
        groups.insert(signature, merged);
    }

    groups.into_values().collect()
}

/// TypeCombinator::optimizeConstantArrays(), the second stage: a non-empty array or list of the shapes' keys and values
/// without their literals. It is an `oversized-array`, whose offsets read as benevolent unions.
fn generalize_array_shapes(shapes: &[ArrayShape], codebase: &CodebaseMetadata, options: CombinerOptions) -> TArray {
    // ConstantStringType::generalize() keeps `literal-string`, which widen_literals() drops
    let generalize = |atomic: TAtomic| match atomic {
        TAtomic::Array(_) => atomic,
        TAtomic::Scalar(TScalar::String(string)) if string.literal.is_some() => {
            TAtomic::Scalar(TScalar::String(string.with_unspecified_literal()))
        }
        _ => {
            let mut union = TUnion::from_atomic(atomic);
            union.widen_literals();
            union.get_single_owned()
        }
    };
    let union = |types: Vec<TAtomic>| {
        TUnion::from_vec(combine(types.into_iter().map(generalize).collect(), codebase, options.nested()))
    };
    let entries = || shapes.iter().flat_map(|shape| shape.items.iter());
    let mut value = union(entries().flat_map(|(_, (_, value))| value.types.iter().cloned()).collect());
    value.flags.insert(UnionFlags::OVERSIZED_ARRAY_VALUE);
    let value = Arc::new(value);

    if shapes.iter().all(|shape| shape.is_list) {
        return TArray::List(TList::new_non_empty(value));
    }

    let key = Arc::new(union(entries().map(|(key, _)| key.to_atomic()).collect()));

    TArray::Keyed(TKeyedArray {
        known_items: None,
        parameters: Some((key, value)),
        non_empty: true,
        known_non_list: false,
        callable: None,
    })
}

fn finalize_sealed_arrays(arrays: &mut Vec<TArray>, codebase: &CodebaseMetadata) {
    if arrays.len() <= 1 {
        return;
    }

    arrays.sort_unstable_by_key(|a| match a {
        TArray::List(list) => list.known_elements.as_deref().map_or(0, std::collections::BTreeMap::len),
        TArray::Keyed(keyed) => keyed.known_items.as_deref().map_or(0, KnownItems::len),
    });

    let mut keep = vec![true; arrays.len()];

    for i in 0..arrays.len() {
        if !keep[i] {
            continue;
        }

        for j in (i + 1)..arrays.len() {
            if !keep[j] {
                continue;
            }

            if is_array_contained_by_array(codebase, &arrays[i], &arrays[j], false, &mut ComparisonResult::new()) {
                keep[i] = false;
                break;
            }

            if is_array_contained_by_array(codebase, &arrays[j], &arrays[i], false, &mut ComparisonResult::new()) {
                keep[j] = false;
            }
        }
    }

    let mut write = 0;
    for (read, item) in keep.iter().enumerate().take(arrays.len()) {
        if *item {
            if write != read {
                arrays.swap(write, read);
            }

            write += 1;
        }
    }

    arrays.truncate(write);
}

fn scrape_type_properties(
    atomic: TAtomic,
    combination: &mut TypeCombination,
    codebase: &CodebaseMetadata,
    options: CombinerOptions,
) {
    // A member that may be null leaves no `mixed` of the union non-null, whichever comes first.
    if matches!(&atomic, TAtomic::Null | TAtomic::Void)
        || matches!(&atomic, TAtomic::Mixed(mixed) if !mixed.is_non_null() && !mixed.is_truthy())
    {
        combination.flags.set_nonnull_mixed(Some(false));
    }

    if combination.flags.contains(CombinationFlags::GENERIC_MIXED) {
        return;
    }

    if let TAtomic::GenericParameter(parameter) = &atomic
        && let Some(existing) = combination.value_types.values_mut().find_map(|existing| match existing {
            TAtomic::GenericParameter(existing)
                if existing.parameter_name == parameter.parameter_name
                    && existing.defining_entity == parameter.defining_entity
                    && existing.intersection_types == parameter.intersection_types =>
            {
                Some(existing)
            }
            _ => None,
        })
    {
        if existing.constraint != parameter.constraint {
            existing.constraint =
                Arc::new(combine_union_types(&existing.constraint, &parameter.constraint, codebase, options.nested()));
        }

        return;
    }

    if let TAtomic::Mixed(ref mixed) = atomic {
        if mixed.is_isset_from_loop() {
            if combination.flags.contains(CombinationFlags::GENERIC_MIXED) {
                return; // Exit early, existing state is sufficient or broader
            }

            if combination.flags.mixed_from_loop_isset().is_none() {
                combination.flags.set_mixed_from_loop_isset(Some(true));
            }

            combination.value_types.insert(*ATOM_MIXED, atomic);

            return;
        }

        combination.flags.insert(CombinationFlags::HAS_MIXED);

        if mixed.is_vanilla() {
            combination.flags.set_falsy_mixed(Some(false));
            combination.flags.set_truthy_mixed(Some(false));
            combination.flags.set_mixed_from_loop_isset(Some(false));
            combination.flags.insert(CombinationFlags::GENERIC_MIXED);

            return;
        }

        if mixed.is_truthy() {
            if combination.flags.contains(CombinationFlags::GENERIC_MIXED) {
                return;
            }

            combination.flags.set_mixed_from_loop_isset(Some(false));

            if combination.flags.falsy_mixed().unwrap_or(false) {
                combination.flags.insert(CombinationFlags::GENERIC_MIXED);
                combination.flags.set_falsy_mixed(Some(false));
                return;
            }

            if combination.flags.truthy_mixed().is_some() {
                return;
            }

            let has_non_truthy = combination.value_types.values().any(|v| !v.excludes_falsy() && !v.is_never())
                || combination.literal_strings.iter().any(|s| s.is_empty() || s.as_bytes() == b"0")
                || combination.integers.iter().any(|integer| !TAtomic::Scalar(TScalar::Integer(*integer)).is_truthy())
                || combination.literal_floats.iter().any(|float| float.0 == 0.0)
                || has_array_or_derived_types(combination);

            combination.flags.set_truthy_mixed(Some(!has_non_truthy));
        } else {
            combination.flags.set_truthy_mixed(Some(false));
        }

        if mixed.is_falsy() {
            if combination.flags.contains(CombinationFlags::GENERIC_MIXED) {
                return;
            }

            combination.flags.set_mixed_from_loop_isset(Some(false));

            if combination.flags.truthy_mixed().unwrap_or(false) {
                combination.flags.insert(CombinationFlags::GENERIC_MIXED);
                combination.flags.set_truthy_mixed(Some(false));
                return;
            }

            if combination.flags.falsy_mixed().is_some() {
                return;
            }

            let has_non_falsy = combination.value_types.values().any(|v| !v.is_falsy())
                || combination.literal_strings.iter().any(|s| !s.is_empty() && s.as_bytes() != b"0")
                || combination.integers.iter().any(|integer| !TAtomic::Scalar(TScalar::Integer(*integer)).is_falsy())
                || combination.literal_floats.iter().any(|float| float.0 != 0.0)
                || !combination.enum_names.is_empty()
                || !combination.named_objects.is_empty()
                || has_array_or_derived_types(combination);

            if has_non_falsy {
                combination.flags.insert(CombinationFlags::GENERIC_MIXED);
                return;
            }

            combination.flags.set_falsy_mixed(Some(true));
        } else {
            combination.flags.set_falsy_mixed(Some(false));
        }

        if mixed.is_non_null() || mixed.is_truthy() {
            if combination.flags.contains(CombinationFlags::GENERIC_MIXED) {
                return;
            }

            combination.flags.set_mixed_from_loop_isset(Some(false));

            if combination.value_types.contains_key(&*ATOM_NULL) {
                combination.flags.insert(CombinationFlags::GENERIC_MIXED);
                return;
            }

            if combination.flags.falsy_mixed().unwrap_or(false) {
                combination.flags.set_falsy_mixed(Some(false));
                combination.flags.insert(CombinationFlags::GENERIC_MIXED);
                return;
            }

            if combination.flags.nonnull_mixed().is_some() {
                return;
            }

            combination.flags.set_mixed_from_loop_isset(Some(false));
            combination.flags.set_nonnull_mixed(Some(true));
        } else {
            combination.flags.set_nonnull_mixed(Some(false));
        }

        return;
    }

    if combination.flags.falsy_mixed().unwrap_or(false) {
        if !atomic.is_falsy() {
            combination.flags.set_falsy_mixed(Some(false));
            combination.flags.insert(CombinationFlags::GENERIC_MIXED);
        }

        return;
    }

    if combination.flags.truthy_mixed().unwrap_or(false) {
        if !atomic.excludes_falsy() {
            combination.flags.set_truthy_mixed(Some(false));
            combination.flags.insert(CombinationFlags::GENERIC_MIXED);
            if matches!(atomic, TAtomic::Null) {
                combination.flags.set_nonnull_mixed(Some(false));
            } else if combination.flags.nonnull_mixed().is_none() {
                combination.flags.set_nonnull_mixed(Some(true));
            }
        }

        return;
    }

    if combination.flags.nonnull_mixed().unwrap_or(false) {
        if matches!(atomic, TAtomic::Null) {
            combination.flags.set_nonnull_mixed(Some(false));
            combination.flags.insert(CombinationFlags::GENERIC_MIXED);
        }

        return;
    }

    if combination.flags.contains(CombinationFlags::HAS_MIXED) {
        return;
    }

    if matches!(&atomic, TAtomic::Scalar(TScalar::Bool(bool)) if !bool.is_general())
        && combination.value_types.contains_key(&*ATOM_BOOL)
    {
        return;
    }

    if let TAtomic::Resource(TResource { closed }) = atomic {
        match closed {
            Some(closed) => {
                if closed {
                    combination.flags.insert(CombinationFlags::CLOSED_RESOURCE);
                } else {
                    combination.flags.insert(CombinationFlags::OPEN_RESOURCE);
                }
            }
            None => {
                combination.flags.insert(CombinationFlags::RESOURCE);
            }
        }

        return;
    }

    if matches!(&atomic, TAtomic::Scalar(TScalar::Bool(bool)) if bool.is_general()) {
        combination.value_types.remove(&*ATOM_FALSE);
        combination.value_types.remove(&*ATOM_TRUE);
    }

    if let TAtomic::Array(array) = atomic {
        if array.is_empty() && (options.overwrite_empty_array || !options.fold_empty_array) {
            combination.flags.insert(CombinationFlags::HAS_EMPTY_ARRAY);

            return;
        }

        // Accumulate sealed arrays for later comparison, but only up to a threshold.
        // Once we exceed the threshold, we let the arrays fall through to be processed
        // immediately, which generalizes them and prevents O(n²) complexity.
        if !array.is_empty()
            && array.is_sealed()
            && combination.list_array_parameter.is_some()
            && !combination.flags.contains(CombinationFlags::HAS_KEYED_ARRAY)
            && combination.sealed_arrays.len() < options.array_combination_threshold as usize
        {
            combination.sealed_arrays.push(array);
            return;
        }

        let mut sealed_arrays = vec![];
        std::mem::swap(&mut sealed_arrays, &mut combination.sealed_arrays);
        for array in std::iter::once(array).chain(sealed_arrays) {
            match array {
                TArray::List(TList { element_type, known_elements, non_empty, known_count: _, .. }) => {
                    let mut absorbed_empty_array = false;
                    if combination.flags.contains(CombinationFlags::HAS_KEYED_ARRAY)
                        && !combination.flags.contains(CombinationFlags::KEYED_ARRAY_SOMETIMES_FILLED)
                        && combination.keyed_array_parameters.is_none()
                        && combination.keyed_array_entries.is_empty()
                    {
                        absorbed_empty_array = true;
                        combination.flags.remove(CombinationFlags::HAS_KEYED_ARRAY);
                        combination.flags.remove(CombinationFlags::KEYED_ARRAY_ALWAYS_FILLED);
                        combination.flags.remove(CombinationFlags::LIST_ARRAY_ALWAYS_FILLED);
                    }

                    if !non_empty {
                        combination.flags.remove(CombinationFlags::LIST_ARRAY_ALWAYS_FILLED);
                    }

                    if let Some(known_elements) = known_elements {
                        let mut has_defined_keys = false;

                        for (candidate_element_index, (candidate_optional, candidate_element_type)) in
                            Arc::unwrap_or_clone(known_elements)
                        {
                            let candidate_optional = candidate_optional || absorbed_empty_array;
                            let existing_entry = combination.list_array_entries.get(&candidate_element_index);

                            let new_entry = if let Some((existing_optional, existing_type)) = existing_entry {
                                (
                                    *existing_optional || candidate_optional,
                                    combine_union_types(
                                        existing_type,
                                        &candidate_element_type,
                                        codebase,
                                        options.nested(),
                                    ),
                                )
                            } else {
                                (
                                    candidate_optional,
                                    if let Some(ref mut existing_value_parameter) = combination.list_array_parameter {
                                        if !existing_value_parameter.is_never() {
                                            *existing_value_parameter = combine_union_types(
                                                existing_value_parameter,
                                                &candidate_element_type,
                                                codebase,
                                                options.nested(),
                                            );

                                            if !candidate_optional {
                                                has_defined_keys = true;
                                            }

                                            continue;
                                        }

                                        candidate_element_type
                                    } else {
                                        candidate_element_type
                                    },
                                )
                            };

                            combination.list_array_entries.insert(candidate_element_index, new_entry);

                            if !candidate_optional {
                                has_defined_keys = true;
                            }
                        }

                        if !has_defined_keys {
                            combination.flags.remove(CombinationFlags::LIST_ARRAY_ALWAYS_FILLED);
                        }
                    } else if !options.overwrite_empty_array {
                        if element_type.is_never() {
                            for (pu, _) in combination.list_array_entries.values_mut() {
                                *pu = true;
                            }
                        } else {
                            for (_, entry_type) in combination.list_array_entries.values() {
                                if let Some(ref mut existing_value_param) = combination.list_array_parameter {
                                    *existing_value_param = combine_union_types(
                                        existing_value_param,
                                        entry_type,
                                        codebase,
                                        options.nested(),
                                    );
                                }
                            }

                            combination.list_array_entries.clear();
                        }
                    }

                    combination.list_array_parameter =
                        if let Some(existing_type) = combination.list_array_parameter.as_ref() {
                            Some(combine_union_types(existing_type, &element_type, codebase, options.nested()))
                        } else {
                            Some((*element_type).clone())
                        };
                }
                TArray::Keyed(TKeyedArray { parameters, known_items, non_empty, known_non_list, .. }) => {
                    let mut had_previous_keyed_array = combination.flags.contains(CombinationFlags::HAS_KEYED_ARRAY);
                    let sealed_budget_available = !combination.sealed_keyed_budget_exhausted
                        && combination.sealed_arrays.len() < options.array_combination_threshold as usize;

                    if !sealed_budget_available
                        && !combination.sealed_keyed_budget_exhausted
                        && !combination.sealed_arrays.is_empty()
                    {
                        flush_sealed_keyed_arrays_into_combination(combination, codebase, options);
                        combination.sealed_keyed_budget_exhausted = true;
                        had_previous_keyed_array = combination.flags.contains(CombinationFlags::HAS_KEYED_ARRAY);
                    }

                    if had_previous_keyed_array && sealed_budget_available {
                        let incoming_is_sealed = parameters.is_none();
                        let existing_is_sealed = combination.keyed_array_parameters.is_none();

                        if incoming_is_sealed && !existing_is_sealed && known_items.is_some() {
                            let known_items = widen_known_items_with_params(
                                known_items,
                                combination.keyed_array_parameters.as_ref(),
                                &combination.keyed_array_entries,
                                codebase,
                                options,
                            );

                            combination.sealed_arrays.push(TArray::Keyed(TKeyedArray {
                                known_items,
                                parameters,
                                non_empty,
                                known_non_list,
                                callable: None,
                            }));

                            continue;
                        }

                        if !incoming_is_sealed && existing_is_sealed && !combination.keyed_array_entries.is_empty() {
                            let mut frozen_entries = std::mem::take(&mut combination.keyed_array_entries);
                            if let Some((key_param, value_param)) = parameters.as_ref() {
                                for (key, (_, entry_type)) in frozen_entries.iter_mut() {
                                    // If the incoming unsealed array also declares this key as a
                                    // known item, the caller is saying this key is exactly the
                                    // declared type - the generic value_param catch-all covers
                                    // *other* keys only. Widening here would turn e.g.
                                    // `array{count: int, id: int}` + `array{count: int, ...<string, mixed>}`
                                    // into `array{count: mixed, id: mixed}`, which is a false loss.
                                    if known_items.as_ref().is_some_and(|ki| ki.contains_key(key)) {
                                        continue;
                                    }

                                    let key_type = TUnion::from_atomic(key.to_atomic());

                                    if union_comparator::can_be_identical(codebase, &key_type, key_param) {
                                        *entry_type =
                                            combine_union_types(entry_type, value_param, codebase, options.nested());
                                    }
                                }
                            }

                            let frozen = TArray::Keyed(TKeyedArray {
                                known_items: Some(frozen_entries.into()),
                                parameters: None,
                                non_empty: combination.flags.contains(CombinationFlags::KEYED_ARRAY_SOMETIMES_FILLED)
                                    && combination.flags.contains(CombinationFlags::KEYED_ARRAY_ALWAYS_FILLED),
                                known_non_list: combination
                                    .flags
                                    .contains(CombinationFlags::KEYED_ARRAY_KNOWN_NON_LIST),
                                callable: None,
                            });
                            combination.sealed_arrays.push(frozen);
                            combination.flags.remove(CombinationFlags::HAS_KEYED_ARRAY);
                            combination.flags.remove(CombinationFlags::KEYED_ARRAY_KNOWN_NON_LIST);
                            combination.flags.remove(CombinationFlags::KEYED_ARRAY_SOMETIMES_FILLED);
                            combination.flags.insert(CombinationFlags::KEYED_ARRAY_ALWAYS_FILLED);
                            had_previous_keyed_array = false;
                        }

                        if incoming_is_sealed
                            && existing_is_sealed
                            && !combination.keyed_array_entries.is_empty()
                            && let Some(known_items_inner) = known_items.as_ref()
                            && combination.sealed_arrays.len() + 1 < options.array_combination_threshold as usize
                            && (!known_items_inner.keys().any(|k| combination.keyed_array_entries.contains_key(k))
                                || shapes_are_discriminated(
                                    known_items_inner,
                                    &combination.keyed_array_entries,
                                    codebase,
                                ))
                        {
                            let frozen = TArray::Keyed(TKeyedArray {
                                known_items: Some(std::mem::take(&mut combination.keyed_array_entries).into()),
                                parameters: None,
                                non_empty: combination.flags.contains(CombinationFlags::KEYED_ARRAY_SOMETIMES_FILLED)
                                    && combination.flags.contains(CombinationFlags::KEYED_ARRAY_ALWAYS_FILLED),
                                known_non_list: combination
                                    .flags
                                    .contains(CombinationFlags::KEYED_ARRAY_KNOWN_NON_LIST),
                                callable: None,
                            });
                            combination.sealed_arrays.push(frozen);
                            combination.sealed_arrays.push(TArray::Keyed(TKeyedArray {
                                known_items,
                                parameters,
                                non_empty,
                                known_non_list,
                                callable: None,
                            }));
                            combination.flags.remove(CombinationFlags::HAS_KEYED_ARRAY);
                            combination.flags.remove(CombinationFlags::KEYED_ARRAY_KNOWN_NON_LIST);
                            combination.flags.remove(CombinationFlags::KEYED_ARRAY_SOMETIMES_FILLED);
                            combination.flags.insert(CombinationFlags::KEYED_ARRAY_ALWAYS_FILLED);

                            continue;
                        }
                    }

                    combination.flags.insert(CombinationFlags::HAS_KEYED_ARRAY);
                    if known_non_list {
                        combination.flags.insert(CombinationFlags::KEYED_ARRAY_KNOWN_NON_LIST);
                    }

                    if non_empty {
                        combination.flags.insert(CombinationFlags::KEYED_ARRAY_SOMETIMES_FILLED);
                    } else {
                        combination.flags.remove(CombinationFlags::KEYED_ARRAY_ALWAYS_FILLED);

                        if parameters.is_none()
                            && known_items.as_ref().is_none_or(|items| items.is_empty())
                            && combination.list_array_parameter.is_some()
                        {
                            combination.flags.remove(CombinationFlags::LIST_ARRAY_ALWAYS_FILLED);
                            for (is_optional, _) in combination.list_array_entries.values_mut() {
                                *is_optional = true;
                            }

                            if !had_previous_keyed_array {
                                combination.flags.remove(CombinationFlags::HAS_KEYED_ARRAY);
                                combination.flags.remove(CombinationFlags::KEYED_ARRAY_KNOWN_NON_LIST);
                            }

                            continue;
                        }
                    }

                    if let Some(known_items) = known_items {
                        let known_items = Arc::unwrap_or_clone(known_items);
                        let has_existing_entries =
                            !combination.keyed_array_entries.is_empty() || had_previous_keyed_array;
                        let mut possibly_undefined_entries =
                            combination.keyed_array_entries.keys().copied().collect::<HashSet<_>>();

                        let mut has_defined_keys = false;
                        let known_items = if !has_existing_entries && combination.keyed_array_parameters.is_none() {
                            has_defined_keys = known_items.values().any(|(optional, _)| !optional);
                            std::mem::replace(&mut combination.keyed_array_entries, known_items)
                        } else {
                            known_items
                        };
                        // TypeCombinator::reduceArrays() merges into the keys-superset (`mergeWith()` keeps its
                        // key order); with the same keys, into the later array
                        let incoming_order: Option<foldhash::HashMap<ArrayKey, usize>> = has_existing_entries
                            .then(|| known_items.keys().enumerate().map(|(i, key)| (*key, i)).collect());

                        for (candidate_item_name, (cu, candidate_item_type)) in known_items {
                            if !cu {
                                has_defined_keys = true;
                            }

                            if let Some((eu, existing_type)) =
                                combination.keyed_array_entries.get_mut(&candidate_item_name)
                            {
                                if cu {
                                    *eu = true;
                                }
                                if &candidate_item_type != existing_type {
                                    *existing_type = combine_union_types(
                                        existing_type,
                                        &candidate_item_type,
                                        codebase,
                                        options.nested(),
                                    );
                                }
                            } else {
                                let new_item_value_type =
                                    if let Some((existing_key_param, existing_value_param)) =
                                        combination.keyed_array_parameters.as_mut().filter(|(keys, _)| {
                                            !keys.flags.contains(crate::ttype::flags::UnionFlags::CONSTANT_ARRAY_KEY)
                                                || parameters.as_ref().is_none_or(|(keys, _)| {
                                                    !keys.flags.contains(crate::ttype::flags::UnionFlags::CONSTANT_ARRAY_KEY)
                                                })
                                        })
                                    {
                                        let earlier_may_hold_key = union_comparator::can_be_identical(
                                            codebase,
                                            &TUnion::from_atomic(candidate_item_name.to_atomic()),
                                            existing_key_param,
                                        );

                                        let item_type = if earlier_may_hold_key {
                                            let mut item_type = combine_union_types(
                                                existing_value_param,
                                                &candidate_item_type,
                                                codebase,
                                                options.nested(),
                                            );
                                            let offset = crate::ttype::flags::UnionFlags::TEMPLATE_KEY_OFFSET;
                                            item_type.flags.set(offset, candidate_item_type.flags.contains(offset));
                                            item_type
                                        } else {
                                            candidate_item_type
                                        };

                                        if &item_type == existing_value_param {
                                            adjust_keyed_array_parameters(
                                                existing_value_param,
                                                &item_type,
                                                codebase,
                                                options,
                                                &candidate_item_name,
                                                existing_key_param,
                                            );

                                            continue;
                                        }

                                        (true, item_type)
                                    } else {
                                        (has_existing_entries || cu, candidate_item_type)
                                    };

                                combination.keyed_array_entries.insert(candidate_item_name, new_item_value_type);
                            }

                            possibly_undefined_entries.remove(&candidate_item_name);
                        }

                        if !has_defined_keys && !non_empty {
                            combination.flags.remove(CombinationFlags::KEYED_ARRAY_ALWAYS_FILLED);
                        }

                        if let Some(order) = incoming_order
                            && possibly_undefined_entries.is_empty()
                            && combination.keyed_array_entries.keys().all(|key| order.contains_key(key))
                        {
                            combination.keyed_array_entries.sort_by_cached_key(|key, _| order[key]);
                        }

                        for possibly_undefined_type_key in possibly_undefined_entries {
                            let possibly_undefined_type =
                                combination.keyed_array_entries.get_mut(&possibly_undefined_type_key);
                            if let Some((pu, entry_type)) = possibly_undefined_type {
                                *pu = true;

                                if let Some((key_param, value_param)) = parameters.as_ref()
                                    && union_comparator::can_be_identical(
                                        codebase,
                                        &TUnion::from_atomic(possibly_undefined_type_key.to_atomic()),
                                        key_param,
                                    )
                                {
                                    *entry_type =
                                        combine_union_types(entry_type, value_param, codebase, options.nested());
                                }
                            }
                        }
                    } else if !options.overwrite_empty_array {
                        if match &parameters {
                            Some((_, value_param)) => value_param.is_never(),
                            None => true,
                        } {
                            for (tu, _) in combination.keyed_array_entries.values_mut() {
                                *tu = true;
                            }
                        } else {
                            for (key, (_, entry_type)) in &combination.keyed_array_entries {
                                if let Some((ref mut existing_key_param, ref mut existing_value_param)) =
                                    combination.keyed_array_parameters
                                {
                                    adjust_keyed_array_parameters(
                                        existing_value_param,
                                        entry_type,
                                        codebase,
                                        options,
                                        key,
                                        existing_key_param,
                                    );
                                }
                            }

                            combination.keyed_array_entries.clear();
                        }
                    }

                    combination.keyed_array_parameters = match (&combination.keyed_array_parameters, parameters) {
                        (None, None) => None,
                        (Some(existing_types), None) => Some(existing_types.clone()),
                        (None, Some(params)) => Some(((*params.0).clone(), (*params.1).clone())),
                        (Some(existing_types), Some(params)) => Some((
                            combine_union_types(&existing_types.0, &params.0, codebase, options.nested()),
                            combine_union_types(&existing_types.1, &params.1, codebase, options.nested()),
                        )),
                    };
                }
            }
        }

        return;
    }

    // this probably won't ever happen, but the object top type
    // can eliminate variants
    if matches!(atomic, TAtomic::Object(TObject::Any)) {
        combination.flags.insert(CombinationFlags::HAS_OBJECT_TOP_TYPE);
        combination.named_objects.clear();
        combination.value_types.insert(atomic.get_id(), atomic);

        return;
    }

    if let TAtomic::Object(TObject::Enum(enum_object)) = atomic {
        combination.enum_names.insert((enum_object.get_name(), enum_object.get_case()));

        return;
    }

    if let TAtomic::Object(TObject::Named(named_object)) = &atomic {
        // Pun: a generic class written without its arguments, as the expander fills them
        // (`FROM_UNSPECIFIED_TEMPLATE`) or leaves them out
        let is_raw = |object: &crate::ttype::atomic::object::named::TNamedObject| {
            object.get_type_parameters().is_none_or(|parameters| parameters.iter().all(TUnion::from_unspecified_template))
        };
        let fq_class_name = named_object.get_name();
        let intersection_types = named_object.get_intersection_types();

        if combination.flags.contains(CombinationFlags::HAS_OBJECT_TOP_TYPE)
            || combination.named_objects.contains(&atomic)
        {
            return;
        }

        // Keep the existing broad generic buckets, but compare invariant arguments structurally.
        // Exact instances never become a broad reconstructed object or a printed-ID map entry.
        if !named_object.is_exact && !named_object.has_intersection_types() && named_object.subtracted_type.is_none()
            && let Some(parameters) = named_object.get_type_parameters()
        {
            let variances = codebase.get_class_like(fq_class_name.as_bytes()).map(|metadata| &metadata.template_variance);
            for existing in &mut combination.named_objects {
                let TAtomic::Object(TObject::Named(object)) = existing else { continue };
                if object.name != fq_class_name || is_raw(object) != is_raw(named_object) || object.is_exact
                    || object.is_static != named_object.is_static
                    || object.is_this != named_object.is_this || object.has_intersection_types()
                    || object.subtracted_type.is_some() || object.variances != named_object.variances {
                    continue;
                }
                if let Some(existing_parameters) = object.get_type_parameters()
                    && existing_parameters.len() == parameters.len()
                    && parameters.iter().zip(existing_parameters).enumerate().all(|(i, (left, right))| {
                        variances.is_none_or(|variances| variances.get(i) == Some(&Variance::Covariant) || left == right)
                    })
                {
                    object.type_parameters = Some(parameters.iter().zip(existing_parameters)
                        .map(|(left, right)| combine_union_types(left, right, codebase, options))
                        .collect::<Box<[_]>>());
                    return;
                }
            }
        }

        let Some(symbol_type) = codebase.symbols.get_kind(ascii_lowercase_word(fq_class_name.as_bytes())) else {
            combination.named_objects.push(atomic);
            return;
        };

        if !matches!(symbol_type, SymbolKind::Class | SymbolKind::Enum | SymbolKind::Interface) {
            combination.named_objects.push(atomic);
            return;
        }

        let is_class = matches!(symbol_type, SymbolKind::Class);
        let is_interface = matches!(symbol_type, SymbolKind::Interface);

        let mut types_to_remove = Vec::new();

        for (index, existing_type) in combination.named_objects.iter().enumerate() {
            if let TAtomic::Object(TObject::Named(existing_object)) = &existing_type {
                let existing_name = existing_object.get_name();

                // Pun: a generic class written without its arguments is PHPStan's plain ObjectType, a supertype of
                // every GenericObjectType of that class, so TypeCombinator::union() keeps the raw one whichever comes
                // first (`$raw ?? collect()` is `Collection`, not `Collection<(int|string), mixed>`)
                if existing_name.as_bytes().eq_ignore_ascii_case(fq_class_name.as_bytes())
                    && is_raw(named_object) != is_raw(existing_object)
                    && intersection_types.is_none()
                    && !existing_object.has_intersection_types()
                    && named_object.subtracted_type.is_none()
                    && existing_object.subtracted_type.is_none()
                    && named_object.is_static == existing_object.is_static
                    && named_object.is_this == existing_object.is_this
                    && !named_object.is_exact
                    && !existing_object.is_exact
                {
                    if is_raw(named_object) {
                        types_to_remove.push(index);
                        continue;
                    }
                    return;
                }

                if intersection_types.is_some() || existing_object.has_intersection_types()
                    || named_object.subtracted_type.is_some()
                    || existing_object.subtracted_type.is_some()
                    || named_object.is_static != existing_object.is_static
                    || named_object.is_this != existing_object.is_this
                    || named_object.is_exact || existing_object.is_exact
                    || named_object.has_type_parameters() || existing_object.has_type_parameters() {
                    if is_atomic_intersection_contained_by(existing_type, &atomic, codebase) {
                        // Pun: an interface that requires a class (`@phpstan-require-extends Tag`) is expanded to
                        // `TagContract&Tag`, which equals `Tag`; PHPStan's union keeps the interface, so the
                        // intersection stays when the plain object is also contained by it
                        if existing_object.has_intersection_types()
                            && !named_object.has_intersection_types()
                            && is_atomic_intersection_contained_by(&atomic, existing_type, codebase)
                        {
                            return;
                        }

                        types_to_remove.push(index);
                        continue;
                    }

                    if is_atomic_intersection_contained_by(&atomic, existing_type, codebase) {
                        return;
                    }

                    continue;
                }

                let Some(existing_symbol_kind) =
                    codebase.symbols.get_kind(ascii_lowercase_word(existing_name.as_bytes()))
                else {
                    continue;
                };

                if matches!(existing_symbol_kind, SymbolKind::Class) {
                    // remove subclasses
                    if !named_object.is_static
                        && codebase.is_instance_of(existing_name.as_bytes(), fq_class_name.as_bytes())
                    {
                        types_to_remove.push(index);
                        continue;
                    }

                    if existing_object.is_static {
                        continue;
                    }

                    if is_class {
                        // if covered by a parent class
                        if codebase.is_instance_of(fq_class_name.as_bytes(), existing_name.as_bytes()) {
                            return;
                        }
                    } else if is_interface {
                        // if covered by a parent class
                        if codebase.class_implements(fq_class_name.as_bytes(), existing_name.as_bytes()) {
                            return;
                        }
                    }
                } else if matches!(existing_symbol_kind, SymbolKind::Interface) {
                    if !named_object.is_static
                        && codebase.class_implements(existing_name.as_bytes(), fq_class_name.as_bytes())
                    {
                        types_to_remove.push(index);
                        continue;
                    }

                    if !existing_object.is_static
                        && (is_class || is_interface)
                        && codebase.class_implements(fq_class_name.as_bytes(), existing_name.as_bytes())
                    {
                        return;
                    }
                }
            }
        }

        for index in types_to_remove.into_iter().rev() {
            combination.named_objects.remove(index);
        }
        combination.named_objects.push(atomic);

        return;
    }

    if matches!(atomic, TAtomic::Scalar(TScalar::Generic)) {
        combination.literal_strings.clear();
        combination.integers.clear();
        combination.literal_floats.clear();
        combination.value_types.retain(|k, value| {
            !matches!(value, TAtomic::Scalar(TScalar::String(_)))
                && k.as_bytes() != b"bool"
                && k.as_bytes() != b"false"
                && k.as_bytes() != b"true"
                && k.as_bytes() != b"float"
                && k.as_bytes() != b"numeric"
                && k.as_bytes() != b"array-key"
        });

        combination.value_types.insert(atomic.get_id(), atomic);
        return;
    }

    if matches!(atomic, TAtomic::Scalar(TScalar::ArrayKey)) {
        if combination.value_types.contains_key(&*ATOM_SCALAR) {
            return;
        }

        combination.literal_strings.clear();
        combination.integers.clear();
        combination.value_types.retain(|k, value| {
            !matches!(value, TAtomic::Scalar(TScalar::String(_))) && k != &*ATOM_INT
        });
        combination.value_types.insert(atomic.get_id(), atomic);

        return;
    }

    if let TAtomic::Scalar(TScalar::ClassLikeString(class_string)) = &atomic
        && !class_string.is_literal()
    {
        if combination.value_types.values().any(|existing| {
            matches!(existing, TAtomic::Scalar(TScalar::ClassLikeString(existing)) if existing.covers(class_string))
        }) {
            return;
        }

        combination.value_types.retain(|_, existing| {
            !matches!(existing, TAtomic::Scalar(TScalar::ClassLikeString(existing)) if class_string.covers(existing))
        });
    }

    if let TAtomic::Scalar(TScalar::String(_) | TScalar::Integer(_)) = atomic
        && (combination.value_types.contains_key(&*ATOM_SCALAR)
            || combination.value_types.contains_key(&*ATOM_ARRAY_KEY))
    {
        return;
    }

    if let TAtomic::Scalar(TScalar::Float(_) | TScalar::Integer(_)) = atomic
        && (combination.value_types.contains_key(&*ATOM_NUMERIC) || combination.value_types.contains_key(&*ATOM_SCALAR))
    {
        return;
    }

    if let TAtomic::Scalar(TScalar::String(mut string_scalar)) = atomic {
        // TypeCombinator::compareTypesInUnion retains incomparable accessories. Only a
        // proven supertype (or the empty/zero-string simplifications) consumes a member.
        loop {
            let mut merged = false;
            combination.value_types.retain(|_, value| {
                if let TAtomic::Scalar(TScalar::String(existing)) = value
                    && let Some(combined) = combine_string_scalars(*existing, string_scalar, codebase)
                {
                    string_scalar = combined;
                    merged = true;
                    return false;
                }
                true
            });
            if let Some(atom) = string_scalar.get_known_literal_atom() {
                // A literal contains, and is contained by, only a literal with the same value, and the empty and
                // zero-string simplifications need a nonliteral side: only the same literal can merge.
                if combination.literal_strings.contains(&atom)
                    && let Some(combined) = combine_string_scalars(TString::known_literal(atom), string_scalar, codebase)
                {
                    combination.literal_strings.remove(&atom);
                    string_scalar = combined;
                    merged = true;
                }
            } else {
                combination.literal_strings.retain(|literal| {
                    if let Some(combined) =
                        combine_string_scalars(TString::known_literal(*literal), string_scalar, codebase)
                    {
                        string_scalar = combined;
                        merged = true;
                        false
                    } else {
                        true
                    }
                });
            }
            if !merged {
                break;
            }
        }

        if let Some(atom) = string_scalar.get_known_literal_atom() {
            // Check threshold before adding literal string
            if combination.literal_strings.len() >= options.string_combination_threshold as usize {
                // Exceeded threshold - generalize to base string type
                combination.literal_strings.clear();
                combination.value_types.retain(|_, value| !matches!(value, TAtomic::Scalar(TScalar::String(_))));
                combination.value_types.insert(*ATOM_STRING, TAtomic::Scalar(TScalar::string()));
            } else {
                combination.literal_strings.insert(atom);
            }
        } else {
            let atomic = TAtomic::Scalar(TScalar::String(string_scalar));
            combination.value_types.insert(atomic.get_id(), atomic);
        }

        return;
    }

    if let TAtomic::Scalar(TScalar::Integer(integer)) = &atomic {
        // If we already have the base int type, no need to track literals
        if combination.value_types.contains_key(&*ATOM_INT) {
            return;
        }

        // Check if adding this integer would exceed the threshold
        if integer.is_literal() && combination.integers.len() >= options.integer_combination_threshold as usize {
            // Exceeded threshold - generalize to base int type
            combination.integers.clear();
            combination.value_types.insert(*ATOM_INT, TAtomic::Scalar(TScalar::int()));
            return;
        }

        combination.integers.push(*integer);

        return;
    }

    if let TAtomic::Scalar(TScalar::Float(float_scalar)) = &atomic {
        if matches!(float_scalar, TFloat::PositiveInfinite | TFloat::NegativeInfinite | TFloat::Nan) {
            combination.value_types.insert(atomic.get_id(), atomic);

            return;
        }

        match combination.value_types.get(&*ATOM_FLOAT) {
            Some(TAtomic::Scalar(TScalar::Float(TFloat::Float))) => {}
            Some(TAtomic::Scalar(TScalar::Float(stored))) if stored.contains(*float_scalar) => {}
            Some(_) => {
                combination.literal_floats.clear();
                combination.value_types.insert(*ATOM_FLOAT, TAtomic::Scalar(TScalar::float()));
            }
            None => match float_scalar {
                TFloat::Literal(literal_value) => {
                    if combination.literal_floats.len() >= options.string_combination_threshold as usize {
                        combination.literal_floats.clear();
                        combination.value_types.insert(*ATOM_FLOAT, TAtomic::Scalar(TScalar::float()));
                    } else {
                        combination.literal_floats.push(*literal_value);
                    }
                }
                TFloat::Float | TFloat::Finite | TFloat::UnspecifiedLiteral => {
                    combination.literal_floats.clear();
                    combination.value_types.insert(*ATOM_FLOAT, atomic);
                }
                TFloat::PositiveInfinite | TFloat::NegativeInfinite | TFloat::Nan => {}
            },
        }

        return;
    }

    let key = atomic.get_id();
    let mut atomic = atomic;
    if let TAtomic::Callable(TCallable::Signature(signature)) = &mut atomic
        && let Some(TAtomic::Callable(TCallable::Signature(previous))) = combination.value_types.get(&key)
    {
        if !same_callable_target_and_effects(previous, signature) {
            let collisions = combination.callable_collisions.entry(key).or_default();
            for previous in collisions.iter_mut() {
                if let TAtomic::Callable(TCallable::Signature(previous_signature)) = previous
                    && same_callable_target_and_effects(previous_signature, signature)
                {
                    signature.has_pure_body &= previous_signature.has_pure_body;
                    merge_callable_parameter_names(signature, previous_signature);
                    *previous = atomic;
                    return;
                }
            }

            collisions.push(atomic);
            return;
        }

        signature.has_pure_body &= previous.has_pure_body;
        merge_callable_parameter_names(signature, previous);
    }

    combination.value_types.insert(key, atomic);
}

fn same_callable_target_and_effects(left: &TCallableSignature, right: &TCallableSignature) -> bool {
    left.invocation_target() == right.invocation_target()
        && left.parameters == right.parameters
        && left.return_type == right.return_type
        && left.constraints == right.constraints
}

fn merge_callable_parameter_names(signature: &mut TCallableSignature, previous: &TCallableSignature) {
    if signature.is_partial || previous.is_partial {
        signature.is_partial = true;
        for (parameter, previous) in signature.parameters.iter_mut().zip(previous.parameters.iter()) {
            if parameter.get_name() != previous.get_name() {
                *parameter = parameter.clone().with_name(None);
            }
        }
    }
}

fn shapes_are_discriminated(
    incoming: &KnownItems,
    existing: &KnownItems,
    codebase: &CodebaseMetadata,
) -> bool {
    // ConstantArrayType::legacyIsKeysSupersetOf permits one unrelated value only
    // for equal-sized multi-key shapes. A second unrelated field keeps the alternatives.
    let mut unrelated_key_allowed = incoming.len() >= 2 && incoming.len() == existing.len()
        && incoming.keys().all(|key| existing.contains_key(key));

    for (key, (incoming_optional, incoming_type)) in incoming {
        if *incoming_optional {
            continue;
        }

        let Some((existing_optional, existing_type)) = existing.get(key) else {
            continue;
        };

        if *existing_optional {
            continue;
        }

        if !union_comparator::can_expression_types_be_identical(codebase, incoming_type, existing_type, false, false) {
            if unrelated_key_allowed {
                unrelated_key_allowed = false;
            } else {
                return true;
            }
        }
    }

    false
}

/// Widens known items in a sealed array with the generic value type from parameters.
/// This is needed when combining a sealed array with a parametric one, the parametric
/// array's generic string keys could overwrite any of the sealed array's known keys.
fn widen_known_items_with_params(
    known_items: Option<Arc<KnownItems>>,
    params: Option<&(TUnion, TUnion)>,
    other_known_items: &KnownItems,
    codebase: &CodebaseMetadata,
    options: CombinerOptions,
) -> Option<Arc<KnownItems>> {
    let mut items = known_items?;

    if let Some((key_param, value_param)) = params {
        let (key_param_accepts_int, key_param_accepts_string) =
            if key_param.has_mixed() || key_param.has_mixed_template() {
                (true, true)
            } else {
                let mut accepts_int = false;
                let mut accepts_string = false;
                for part in key_param.types.as_ref() {
                    if accepts_int && accepts_string {
                        break;
                    }

                    match part {
                        TAtomic::Scalar(TScalar::ArrayKey) => {
                            accepts_int = true;
                            accepts_string = true;
                        }
                        TAtomic::Scalar(TScalar::Integer(_)) => accepts_int = true,
                        TAtomic::Scalar(TScalar::String(_)) => accepts_string = true,
                        _ => {
                            accepts_int = true;
                            accepts_string = true;
                        }
                    }
                }

                (accepts_int, accepts_string)
            };

        if !key_param_accepts_int && !key_param_accepts_string {
            return Some(items);
        }

        for (key, (_, entry_type)) in Arc::make_mut(&mut items).iter_mut() {
            if entry_type == value_param {
                continue;
            }

            if other_known_items.contains_key(key) {
                continue;
            }

            let key_compatible = match key {
                ArrayKey::Integer(_) => key_param_accepts_int,
                ArrayKey::String(_) => key_param_accepts_string,
                ArrayKey::ClassLikeConstant { .. } => key_param_accepts_int || key_param_accepts_string,
            };

            if !key_compatible {
                continue;
            }

            *entry_type = combine_union_types(entry_type, value_param, codebase, options.nested());
        }
    }

    Some(items)
}

/// Pun: ArrayKeyTemplateHelper::unionEntryTypes(). Arrays whose keys declare the same template for the same value type
/// keep it, any others stand for their bound forms. An entry that `isset()` found is one of the array's anyway.
fn combine_key_templates(mut types: Vec<TAtomic>, codebase: &CodebaseMetadata) -> Vec<TAtomic> {
    let mut arrays = types.iter().filter_map(|atomic| match atomic {
        TAtomic::Array(array) => Some(array),
        _ => None,
    });
    let declared = |array: &TArray| match array {
        TArray::Keyed(array) if array.get_key_template().is_some() => array.parameters.clone(),
        _ => None,
    };
    let Some(first) = arrays.next() else {
        return types;
    };
    let first = declared(first);
    let (mut others, mut declares, mut same) = (false, first.is_some(), true);
    for array in arrays {
        let parameters = declared(array);
        others = true;
        declares |= parameters.is_some();
        same &= parameters == first;
    }
    if !others || !declares {
        return types;
    }

    for atomic in &mut types {
        let TAtomic::Array(TArray::Keyed(array)) = atomic else {
            continue;
        };
        if array.get_key_template().is_none() {
            continue;
        }

        if let Some(items) = array.known_items.as_mut() {
            let offset = crate::ttype::flags::UnionFlags::TEMPLATE_KEY_OFFSET;
            Arc::make_mut(items).retain(|_, (_, value)| !value.flags.contains(offset));
            if items.is_empty() {
                array.known_items = None;
            }
        }
        if !same {
            *array = array.specialize(None, codebase).into_owned();
        }
    }

    types
}

fn adjust_keyed_array_parameters(
    existing_value_param: &mut TUnion,
    entry_type: &TUnion,
    codebase: &CodebaseMetadata,
    options: CombinerOptions,
    key: &ArrayKey,
    existing_key_param: &mut TUnion,
) {
    *existing_value_param = combine_union_types(existing_value_param, entry_type, codebase, options.nested());
    if entry_type.flags.contains(crate::ttype::flags::UnionFlags::TEMPLATE_KEY_OFFSET)
        && template_key_may_hold(existing_key_param, key, codebase)
    {
        return;
    }

    let new_key_type = key.to_union();
    *existing_key_param = combine_union_types(existing_key_param, &new_key_type, codebase, options.nested());
}

/// Pun: the `'kind'` entry that `isset($data['kind'])` or `$data['kind'] ?? null` adds to `array<TKey, V>` is one of
/// the `TKey` keys. PHPStan types it as `array<TKey, V>&hasOffsetValue('kind', V)`, and the union with the array before
/// the check is `array<TKey, V>` again, so the reconciler marks such an entry `TEMPLATE_KEY_OFFSET` and its literal key
/// is not added to a template key whose bound can hold it (shipfastlabs/pun#255). Any other entry, from a write, a
/// shape or `+`, adds its key: PHPStan gives `array<'kind'|TKey, V>`.
fn template_key_may_hold(key_param: &TUnion, key: &ArrayKey, codebase: &CodebaseMetadata) -> bool {
    let key_type = key.to_union();
    key_param.types.iter().any(|atomic| {
        matches!(atomic, TAtomic::GenericParameter(parameter)
            if union_comparator::can_expression_types_be_identical(codebase, &key_type, &parameter.constraint, false, false))
    })
}

fn flush_sealed_keyed_arrays_into_combination(
    combination: &mut TypeCombination,
    codebase: &CodebaseMetadata,
    options: CombinerOptions,
) {
    let sealed = std::mem::take(&mut combination.sealed_arrays);
    let mut any_keyed = false;
    let mut put_back = Vec::new();

    for array in sealed {
        let TArray::Keyed(keyed) = array else {
            put_back.push(array);
            continue;
        };

        let has_existing_entries = any_keyed
            || !combination.keyed_array_entries.is_empty()
            || combination.flags.contains(CombinationFlags::HAS_KEYED_ARRAY);
        any_keyed = true;
        let TKeyedArray { known_items, parameters, non_empty, known_non_list, .. } = keyed;

        if known_non_list {
            combination.flags.insert(CombinationFlags::KEYED_ARRAY_KNOWN_NON_LIST);
        }

        if non_empty {
            combination.flags.insert(CombinationFlags::KEYED_ARRAY_SOMETIMES_FILLED);
        } else {
            combination.flags.remove(CombinationFlags::KEYED_ARRAY_ALWAYS_FILLED);
        }

        if let Some(known_items) = known_items {
            let known_items = Arc::unwrap_or_clone(known_items);
            for (entry_name, (entry_optional, _)) in &mut combination.keyed_array_entries {
                if !known_items.contains_key(entry_name) {
                    *entry_optional = true;
                }
            }

            for (candidate_item_name, (candidate_optional, candidate_item_type)) in known_items {
                if let Some((existing_optional, existing_type)) =
                    combination.keyed_array_entries.get_mut(&candidate_item_name)
                {
                    if candidate_optional {
                        *existing_optional = true;
                    }
                    if &candidate_item_type != existing_type {
                        *existing_type =
                            combine_union_types(existing_type, &candidate_item_type, codebase, options.nested());
                    }
                } else {
                    let inserted = if let Some((ref mut existing_key_param, ref mut existing_value_param)) =
                        combination.keyed_array_parameters
                    {
                        adjust_keyed_array_parameters(
                            existing_value_param,
                            &candidate_item_type,
                            codebase,
                            options,
                            &candidate_item_name,
                            existing_key_param,
                        );
                        None
                    } else {
                        Some((has_existing_entries || candidate_optional, candidate_item_type.clone()))
                    };

                    if let Some(entry) = inserted {
                        combination.keyed_array_entries.insert(candidate_item_name, entry);
                    }
                }
            }
        }

        combination.keyed_array_parameters = match (combination.keyed_array_parameters.take(), parameters) {
            (None, None) => None,
            (Some(existing_types), None) => Some(existing_types),
            (None, Some(params)) => Some(((*params.0).clone(), (*params.1).clone())),
            (Some(existing_types), Some(params)) => Some((
                combine_union_types(&existing_types.0, &params.0, codebase, options.nested()),
                combine_union_types(&existing_types.1, &params.1, codebase, options.nested()),
            )),
        };
    }

    if any_keyed {
        combination.flags.insert(CombinationFlags::HAS_KEYED_ARRAY);
    }

    combination.sealed_arrays = put_back;
}

fn has_array_or_derived_types(combination: &TypeCombination) -> bool {
    combination.flags.contains(CombinationFlags::HAS_EMPTY_ARRAY)
        || combination.flags.contains(CombinationFlags::HAS_KEYED_ARRAY)
        || !combination.keyed_array_entries.is_empty()
        || !combination.list_array_entries.is_empty()
        || combination.keyed_array_parameters.is_some()
        || combination.list_array_parameter.is_some()
        || !combination.sealed_arrays.is_empty()
        || !combination.derived_types.is_empty()
}

/// Pun: PHPStan's callable accessory does not imply non-empty-string or non-falsy-string (`CallableType` answers
/// maybe), so a callable input joins a container's explicit accessory only when it carries that accessory itself.
/// The comparator keeps the implied guarantees, because PHPStan accepts a `callable-string` argument there.
fn callable_accessories_contain(container: &TString, input: &TString) -> bool {
    !input.is_callable
        || ((!container.has_non_falsy_accessory() || input.has_non_falsy_accessory())
            && (!container.has_non_empty_accessory()
                || input.has_non_empty_accessory()
                || input.has_non_falsy_accessory()))
}

fn combine_string_scalars(left: TString, right: TString, codebase: &CodebaseMetadata) -> Option<TString> {
    let left_atomic = TAtomic::Scalar(TScalar::String(left));
    let right_atomic = TAtomic::Scalar(TScalar::String(right));
    if callable_accessories_contain(&right, &left)
        && atomic_comparator::is_contained_by(codebase, &left_atomic, &right_atomic, false, &mut ComparisonResult::new())
    {
        return Some(right);
    }
    if callable_accessories_contain(&left, &right)
        && atomic_comparator::is_contained_by(codebase, &right_atomic, &left_atomic, false, &mut ComparisonResult::new())
    {
        return Some(left);
    }

    for (literal, mut other) in [(left, right), (right, left)] {
        if let Some(value) = literal.get_known_literal_value() {
            if value.is_empty()
                && other.literal.is_none()
                && other.is_non_empty()
                && !other.is_numeric
                && !other.is_callable
            {
                return Some(TString::general_with_props(false, false, false, false, other.casing));
            }
            // Pun: PHPStan absorbs `'0'` only by dropping an explicit non-falsy-string accessory
            // (`TypeCombinator::downgradeNonFalsyStringToNonEmpty()`); a callable string is truthy without one.
            // `callable-string&non-falsy-string|'0'` is `callable-string`: the callable string keeps its implied
            // guarantees, and PHPStan describes it without the non-empty-string the downgrade adds.
            if value == b"0" && other.get_known_literal_value().is_none() && other.has_non_falsy_accessory() {
                if other.is_callable {
                    other.is_truthy_implied = true;
                    other.is_non_empty_implied = true;
                } else {
                    other.is_truthy = false;
                }
                other.is_non_empty = true;
                return Some(other);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    use crate::ttype::atomic::TAtomic;
    use crate::ttype::atomic::array::list::TList;
    use crate::ttype::atomic::callable::TCallableSignature;
    use crate::ttype::atomic::scalar::TScalar;

    #[test]
    fn intersections_in_another_order_combine() {
        let codebase = CodebaseMetadata::default();
        let intersection = |names: &[&str]| {
            let mut head = TNamedObject::new(word(names[0]));
            head.intersection_types = Some(Box::new(
                names[1..].iter().map(|name| TAtomic::Object(TObject::Named(TNamedObject::new(word(name))))).collect(),
            ));

            TAtomic::Object(TObject::Named(head))
        };

        let combined = combine(
            vec![intersection(&["A", "Data"]), intersection(&["Data", "A"])],
            &codebase,
            CombinerOptions::default(),
        );
        assert_eq!(combined, vec![intersection(&["A", "Data"])]);

        let combined = combine(
            vec![intersection(&["Data", "A", "B"]), intersection(&["Data", "B", "A"]), intersection(&["A", "B"])],
            &codebase,
            CombinerOptions::default(),
        );
        assert_eq!(combined, vec![intersection(&["A", "B"])]);
    }

    #[test]
    fn partial_callable_names_survive_union_equality_shortcuts() {
        use std::rc::Rc;

        use crate::identifier::function_like::FunctionLikeIdentifier;
        use crate::misc::VariableIdentifier;
        use crate::ttype::atomic::callable::parameter::TCallableParameter;
        use crate::ttype::{
            add_optional_union_type_rc, combine_owned_union_types_rc, combine_union_types, combine_union_types_rc,
        };

        let key = FunctionLikeIdentifier::Function(word("read"));
        let signature = |name: Option<&str>, partial: bool| {
            let mut signature = TCallableSignature::new(false, true).with_source(Some(key)).with_parameters(vec![
                TCallableParameter::default().with_name(name.map(|name| VariableIdentifier(word(name)))),
            ]);
            signature.is_partial = partial;
            TUnion::from_atomic(TAtomic::Callable(TCallable::Signature(signature)))
        };
        let codebase = CodebaseMetadata::default();
        let options = CombinerOptions::default();
        let expected = signature(None, true);
        for (left, right) in [("$value", "$other"), ("$other", "$value")] {
            for (left_partial, right_partial) in [(true, true), (false, true), (true, false)] {
                let left = Rc::new(signature(Some(left), left_partial));
                let right = Rc::new(signature(Some(right), right_partial));
                let results = [
                    combine_union_types(&left, &right, &codebase, options),
                    (*combine_union_types_rc(&left, &right, &codebase, options)).clone(),
                    (*combine_owned_union_types_rc(Rc::clone(&left), &right, &codebase, options)).clone(),
                    (*add_optional_union_type_rc(&left, Some(&right), &codebase)).clone(),
                ];
                for result in results {
                    assert_eq!(result, expected);
                    assert_eq!(combine_union_types(&result, &left, &codebase, options), expected);
                }
            }
        }
    }

    #[test]
    fn callable_unions_keep_distinct_invocation_origins() {
        use crate::identifier::function_like::FunctionLikeIdentifier;

        let read = FunctionLikeIdentifier::Function(word("read"));
        let other = FunctionLikeIdentifier::Function(word("other"));
        let partial = TCallableSignature::new(false, true).with_partial_source(Some(read));
        assert_eq!(partial.get_source(), None);
        assert_eq!(partial.invocation_target(), Some(read));
        let same = combine(
            vec![TAtomic::Callable(TCallable::Signature(partial.clone())); 2],
            &CodebaseMetadata::default(),
            CombinerOptions::default(),
        );
        assert_eq!(same, [TAtomic::Callable(TCallable::Signature(partial.clone()))]);
        for conflict in [partial.clone().with_partial_source(Some(other)), partial.clone().with_source(None)] {
            for reverse in [false, true] {
                let mut signatures = [partial.clone(), conflict.clone()];
                if reverse {
                    signatures.reverse();
                }
                let combined = combine(
                    signatures
                        .into_iter()
                        .chain([partial.clone()])
                        .map(|sig| TAtomic::Callable(TCallable::Signature(sig)))
                        .collect(),
                    &CodebaseMetadata::default(),
                    CombinerOptions::default(),
                );
                assert_eq!(
                    TUnion::from_vec(combined),
                    TUnion::from_vec(vec![
                        TAtomic::Callable(TCallable::Signature(partial.clone())),
                        TAtomic::Callable(TCallable::Signature(conflict.clone())),
                    ])
                );
            }
        }
    }

    #[test]
    fn callable_unions_merge_names_only_within_each_origin() {
        use crate::identifier::function_like::FunctionLikeIdentifier;
        use crate::misc::VariableIdentifier;
        use crate::ttype::atomic::callable::parameter::TCallableParameter;

        let signature = |source: Option<&str>, name: Option<&str>| {
            TAtomic::Callable(TCallable::Signature(
                TCallableSignature::new(false, true)
                    .with_partial_source(source.map(|source| FunctionLikeIdentifier::Function(word(source))))
                    .with_parameters(vec![
                        TCallableParameter::default().with_name(name.map(|name| VariableIdentifier(word(name)))),
                    ]),
            ))
        };

        for reverse in [false, true] {
            let mut inputs = vec![
                signature(Some("read"), Some("$value")),
                signature(Some("other"), Some("$value")),
                signature(Some("other"), Some("$bound")),
                signature(Some("other"), Some("$value")),
                signature(None, Some("$first")),
                signature(None, Some("$second")),
            ];

            if reverse {
                inputs.reverse();
            }

            let combined = TUnion::from_vec(combine(inputs, &CodebaseMetadata::default(), CombinerOptions::default()));
            assert_eq!(
                combined,
                TUnion::from_vec(vec![
                    signature(Some("read"), Some("$value")),
                    signature(Some("other"), None),
                    signature(None, None),
                ])
            );
        }
    }

    #[test]
    fn callable_unions_keep_origins_through_finalization() {
        use crate::identifier::function_like::FunctionLikeIdentifier;

        let callables: Vec<_> = ["read", "other"]
            .into_iter()
            .map(|name| {
                TAtomic::Callable(TCallable::Signature(
                    TCallableSignature::new(false, true)
                        .with_partial_source(Some(FunctionLikeIdentifier::Function(word(name)))),
                ))
            })
            .collect();
        for (extra, expected) in [
            (TAtomic::Never, callables.clone()),
            (TAtomic::Mixed(TMixed::isset_from_loop()), callables.clone()),
            (TAtomic::Void, [callables.clone(), vec![TAtomic::Void]].concat()),
            (TAtomic::Mixed(TMixed::new()), vec![TAtomic::Mixed(TMixed::new())]),
            (TAtomic::Mixed(TMixed::truthy()), vec![TAtomic::Mixed(TMixed::truthy())]),
        ] {
            for reverse in [false, true] {
                let mut inputs = callables.clone();
                inputs.push(extra.clone());
                if reverse {
                    inputs.reverse();
                }

                assert_eq!(
                    TUnion::from_vec(combine(inputs, &CodebaseMetadata::default(), CombinerOptions::default())),
                    TUnion::from_vec(expected.clone()),
                    "{extra:?}, reverse={reverse}"
                );
            }
        }
    }

    #[test]
    fn ordinary_empty_and_budgeted_arrays_do_not_gain_callable_constraints() {
        let codebase = CodebaseMetadata::default();
        let empty = combine(vec![TAtomic::Array(TArray::Keyed(TKeyedArray::new())),
            TAtomic::Array(TArray::List(TList::from_known_elements(BTreeMap::new())))], &codebase,
            CombinerOptions::default().with_overwrite_empty_array());
        assert_eq!(empty.len(), 1);
        let TAtomic::Array(array) = &empty[0] else { panic!("expected empty array"); };
        assert!(array.is_empty());
        assert!(array.callable().is_none());

        let shapes = ["a", "b", "c"].into_iter().map(|key| TAtomic::Array(TArray::Keyed(
            TKeyedArray::new().with_known_items(KnownItems::from_iter([
                (ArrayKey::String(word(key)), (false, crate::ttype::get_int()))]))))).collect();
        let combined = combine(shapes, &codebase, CombinerOptions::default().with_array_combination_threshold(2));
        assert_eq!(combined.len(), 1);
        let TAtomic::Array(TArray::Keyed(array)) = &combined[0] else { panic!("expected keyed array"); };
        assert!(array.callable.is_none());
        let items = array.known_items.as_ref().unwrap();
        assert_eq!(items.len(), 3);
        for key in ["a", "b", "c"] {
            let (optional, ty) = &items[&ArrayKey::String(word(key))];
            assert!(*optional);
            assert!(ty.is_int());
        }
    }

    #[test]
    fn callable_array_alternatives_do_not_merge_constraints_or_lose_mixed_flags() {
        let codebase = CodebaseMetadata::default();
        let mut array = TArray::Keyed(TKeyedArray::new_with_parameters(
            Arc::new(crate::ttype::get_mixed()),
            Arc::new(crate::ttype::get_mixed()),
        ));
        array.add_intersection_type(crate::ttype::get_mixed_callable().get_single().clone());
        let constrained = TAtomic::Array(array);
        let ordinary = TAtomic::Array(TArray::List(TList::from_known_elements(BTreeMap::from([(
            0,
            (false, crate::ttype::get_literal_int(7)),
        )]))));
        for reverse in [false, true] {
            for (extra, expected) in [
                (ordinary.clone(), vec![ordinary.clone(), constrained.clone()]),
                (TAtomic::Mixed(TMixed::isset_from_loop()), vec![constrained.clone()]),
                (TAtomic::Mixed(TMixed::new()), vec![TAtomic::Mixed(TMixed::new())]),
                (TAtomic::Mixed(TMixed::truthy()), vec![TAtomic::Mixed(TMixed::truthy())]),
                (
                    TAtomic::Mixed(TMixed::new().with_is_non_null(true)),
                    vec![TAtomic::Mixed(TMixed::with_subtracted_type(crate::ttype::get_null()))],
                ),
            ] {
                let mut input = vec![constrained.clone(), extra];
                if reverse {
                    input.reverse();
                }
                assert_eq!(TUnion::from_vec(combine(input, &codebase, Default::default())), TUnion::from_vec(expected));
            }
        }
    }

    #[test]
    fn callable_unions_keep_distinct_effects_from_the_same_closure() {
        use crate::identifier::function_like::FunctionLikeIdentifier;
        use crate::ttype::atomic::callable::parameter::TCallableParameter;

        let signature = |name: &str, closure_this: bool| {
            let ty =
                Some(Arc::new(TUnion::from_atomic(TAtomic::Object(TObject::Named(TNamedObject::new(word(name)))))));
            let parameter = TCallableParameter::new(None, true, false, false);
            let parameter =
                if closure_this { parameter.with_closure_this_type(ty) } else { parameter.with_out_type(ty) };
            TAtomic::Callable(TCallable::Signature(
                TCallableSignature::new(false, true)
                    .with_source(Some(FunctionLikeIdentifier::Closure(word("trait-closure"))))
                    .with_parameters(vec![parameter]),
            ))
        };
        for closure_this in [false, true] {
            let left = signature("FirstBase", closure_this);
            let right = signature("SecondBase", closure_this);
            assert_eq!(left.get_id(), right.get_id());
            for reverse in [false, true] {
                let mut inputs = vec![left.clone(), right.clone(), left.clone(), right.clone(), TAtomic::Never];
                if reverse {
                    inputs.reverse();
                }
                let combined =
                    TUnion::from_vec(combine(inputs, &CodebaseMetadata::default(), CombinerOptions::default()));
                assert_eq!(combined, TUnion::from_vec(vec![left.clone(), right.clone()]));
                assert_eq!(combined.get_id(), left.get_id());
            }
        }
    }

    #[test]
    fn callable_unions_render_each_shape_once() {
        use crate::identifier::function_like::FunctionLikeIdentifier;
        use crate::ttype::atomic::callable::parameter::TCallableParameter;

        let signature = TCallableSignature::new(false, true).with_parameters(vec![TCallableParameter::default(); 3]);
        let callables: Vec<_> = ["first", "second", "third", "fourth"]
            .into_iter()
            .map(|name| {
                TAtomic::Callable(TCallable::Signature(
                    signature.clone().with_partial_source(Some(FunctionLikeIdentifier::Function(word(name)))),
                ))
            })
            .collect();

        let mut extra = Vec::new();
        for next in
            [None, Some(TAtomic::Null), Some(TAtomic::Scalar(TScalar::bool())), Some(TAtomic::Scalar(TScalar::float()))]
        {
            extra.extend(next);
            let all = TUnion::from_vec([callables.clone(), extra.clone()].concat());
            let expected = TUnion::from_vec([vec![callables[0].clone()], extra.clone()].concat());
            assert_eq!(all.get_id(), expected.get_id());
            assert_eq!(all.is_complex(), expected.is_complex());
            for indent in [0, 4] {
                assert_eq!(all.get_pretty_id_with_indent(indent), expected.get_pretty_id_with_indent(indent));
            }
        }

        let simple: Vec<_> = ["first", "second", "third", "fourth"]
            .into_iter()
            .map(|name| {
                TAtomic::Callable(TCallable::Signature(
                    TCallableSignature::new(false, true)
                        .with_source(Some(FunctionLikeIdentifier::Function(word(name)))),
                ))
            })
            .collect();

        let expected = TList::new(Arc::new(TUnion::from_atomic(simple[0].clone())));
        let all = TList::new(Arc::new(TUnion::from_vec(simple)));
        assert_eq!(all.is_complex(), expected.is_complex());
        assert_eq!(all.get_pretty_id_with_indent(4), expected.get_pretty_id_with_indent(4));
    }

    #[test]
    fn first_keyed_shape_keeps_entries_and_empty_predecessor_makes_them_optional() {
        for optional in [false, true] {
            for non_empty in [false, true] {
                let items = KnownItems::from_iter([
                    (ArrayKey::Integer(7), (optional, crate::ttype::get_int())),
                    (ArrayKey::String(word("name")), (true, crate::ttype::get_string())),
                ]);
                let shape = TAtomic::Array(TArray::Keyed(TKeyedArray {
                    known_items: Some(items.clone().into()),
                    parameters: None,
                    non_empty,
                    known_non_list: true,
                    callable: None,
                }));
                let codebase = CodebaseMetadata::new();
                let options = CombinerOptions::default();
                let mut combination = TypeCombination::new();
                scrape_type_properties(shape.clone(), &mut combination, &codebase, options);
                assert_eq!(combination.keyed_array_entries, items);
                assert_eq!(combination.flags.contains(CombinationFlags::KEYED_ARRAY_ALWAYS_FILLED), non_empty);
                assert_eq!(combination.flags.contains(CombinationFlags::KEYED_ARRAY_SOMETIMES_FILLED), non_empty);
                assert!(combination.flags.contains(CombinationFlags::KEYED_ARRAY_KNOWN_NON_LIST));

                let mut combination = TypeCombination::new();
                scrape_type_properties(
                    TAtomic::Array(TArray::Keyed(TKeyedArray::new())),
                    &mut combination,
                    &codebase,
                    options,
                );
                scrape_type_properties(shape, &mut combination, &codebase, options);
                assert_eq!(
                    combination.keyed_array_entries,
                    items.into_iter().map(|(key, (_, value))| (key, (true, value))).collect::<KnownItems>()
                );
            }
        }
    }

    #[test]
    fn test_combine_scalars() {
        let types = vec![
            TAtomic::Scalar(TScalar::string()),
            TAtomic::Scalar(TScalar::int()),
            TAtomic::Scalar(TScalar::float()),
            TAtomic::Scalar(TScalar::bool()),
        ];

        let combined =
            combine(types, &CodebaseMetadata::default(), CombinerOptions::default().with_overwrite_empty_array());

        assert_eq!(combined.len(), 1);
        assert!(matches!(combined[0], TAtomic::Scalar(TScalar::Generic)));
    }

    #[test]
    fn test_combine_boolean_lists() {
        let types = vec![
            TAtomic::Array(TArray::List(TList::from_known_elements(BTreeMap::from_iter([
                (0, (false, TUnion::from_atomic(TAtomic::Scalar(TScalar::r#false())))),
                (1, (false, TUnion::from_atomic(TAtomic::Scalar(TScalar::r#true())))),
            ])))),
            TAtomic::Array(TArray::List(TList::from_known_elements(BTreeMap::from_iter([
                (0, (false, TUnion::from_atomic(TAtomic::Scalar(TScalar::r#true())))),
                (1, (false, TUnion::from_atomic(TAtomic::Scalar(TScalar::r#false())))),
            ])))),
        ];

        let combined =
            combine(types, &CodebaseMetadata::default(), CombinerOptions::default().with_overwrite_empty_array());

        assert_eq!(combined.len(), 2);
        assert!(matches!(combined[0], TAtomic::Array(TArray::List(_))));
        assert!(matches!(combined[1], TAtomic::Array(TArray::List(_))));
    }

    #[test]
    fn test_combine_integer_lists() {
        let types = vec![
            TAtomic::Array(TArray::List(TList::from_known_elements(BTreeMap::from_iter([
                (0, (false, TUnion::from_atomic(TAtomic::Scalar(TScalar::Integer(TInteger::literal(1)))))),
                (1, (false, TUnion::from_atomic(TAtomic::Scalar(TScalar::Integer(TInteger::literal(2)))))),
            ])))),
            TAtomic::Array(TArray::List(TList::from_known_elements(BTreeMap::from_iter([
                (0, (false, TUnion::from_atomic(TAtomic::Scalar(TScalar::Integer(TInteger::literal(2)))))),
                (1, (false, TUnion::from_atomic(TAtomic::Scalar(TScalar::Integer(TInteger::literal(1)))))),
            ])))),
        ];

        let combined =
            combine(types, &CodebaseMetadata::default(), CombinerOptions::default().with_overwrite_empty_array());

        assert_eq!(combined.len(), 2);
        assert!(matches!(combined[0], TAtomic::Array(TArray::List(_))));
        assert!(matches!(combined[1], TAtomic::Array(TArray::List(_))));
    }

    #[test]
    fn test_combine_string_lists() {
        let types = vec![
            TAtomic::Array(TArray::List(TList::from_known_elements(BTreeMap::from_iter([
                (0, (false, TUnion::from_atomic(TAtomic::Scalar(TScalar::String(TString::known_literal("a".into())))))),
                (1, (false, TUnion::from_atomic(TAtomic::Scalar(TScalar::String(TString::known_literal("b".into())))))),
            ])))),
            TAtomic::Array(TArray::List(TList::from_known_elements(BTreeMap::from_iter([
                (0, (false, TUnion::from_atomic(TAtomic::Scalar(TScalar::String(TString::known_literal("b".into())))))),
                (1, (false, TUnion::from_atomic(TAtomic::Scalar(TScalar::String(TString::known_literal("a".into())))))),
            ])))),
        ];

        let combined =
            combine(types, &CodebaseMetadata::default(), CombinerOptions::default().with_overwrite_empty_array());

        assert_eq!(combined.len(), 2);
        assert!(matches!(combined[0], TAtomic::Array(TArray::List(_))));
        assert!(matches!(combined[1], TAtomic::Array(TArray::List(_))));
    }

    #[test]
    fn test_combine_mixed_literal_lists() {
        let types = vec![
            TAtomic::Array(TArray::List(TList::from_known_elements(BTreeMap::from_iter([
                (0, (false, TUnion::from_atomic(TAtomic::Scalar(TScalar::Integer(TInteger::literal(1)))))),
                (1, (false, TUnion::from_atomic(TAtomic::Scalar(TScalar::String(TString::known_literal("a".into())))))),
            ])))),
            TAtomic::Array(TArray::List(TList::from_known_elements(BTreeMap::from_iter([
                (0, (false, TUnion::from_atomic(TAtomic::Scalar(TScalar::String(TString::known_literal("b".into())))))),
                (1, (false, TUnion::from_atomic(TAtomic::Scalar(TScalar::Integer(TInteger::literal(2)))))),
            ])))),
        ];

        let combined =
            combine(types, &CodebaseMetadata::default(), CombinerOptions::default().with_overwrite_empty_array());

        assert_eq!(combined.len(), 2);
        assert!(matches!(combined[0], TAtomic::Array(TArray::List(_))));
        assert!(matches!(combined[1], TAtomic::Array(TArray::List(_))));
    }

    #[test]
    fn test_combine_list_with_generic_list() {
        let types = vec![
            TAtomic::Array(TArray::List(TList::from_known_elements(BTreeMap::from_iter([
                (0, (false, TUnion::from_atomic(TAtomic::Scalar(TScalar::Integer(TInteger::literal(1)))))),
                (1, (false, TUnion::from_atomic(TAtomic::Scalar(TScalar::Integer(TInteger::literal(2)))))),
            ])))),
            TAtomic::Array(TArray::List(TList::new(Arc::new(TUnion::from_atomic(TAtomic::Scalar(TScalar::int())))))), // list<int>
        ];

        let combined =
            combine(types, &CodebaseMetadata::default(), CombinerOptions::default().with_overwrite_empty_array());

        // Expecting list{1,2} and list<int> = list<int>
        assert_eq!(combined.len(), 1);

        let TAtomic::Array(TArray::List(list_type)) = &combined[0] else {
            panic!("Expected a list type");
        };

        let Some(known_elements) = &list_type.known_elements else {
            panic!("Expected known elements");
        };

        assert!(!list_type.is_non_empty());
        assert!(list_type.known_count.is_none());
        assert!(list_type.element_type.is_int());

        assert_eq!(known_elements.len(), 2);
        assert!(known_elements.contains_key(&0));
        assert!(known_elements.contains_key(&1));

        let Some(first_element) = known_elements.get(&0) else {
            panic!("Expected first element");
        };

        let Some(second_element) = known_elements.get(&1) else {
            panic!("Expected second element");
        };

        assert!(first_element.1.is_int());
        assert!(second_element.1.is_int());
    }
}
