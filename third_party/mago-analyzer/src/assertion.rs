use mago_allocator::Arena;
use std::cmp::Ordering;
use std::collections::BTreeSet;

use mago_algebra::assertion_set::AssertionSet;
use mago_algebra::assertion_set::negate_assertion_set;
use mago_codex::assertion::Assertion;
use mago_codex::metadata::CodebaseMetadata;
use mago_codex::metadata::function_like::FunctionLikeMetadata;
use mago_codex::ttype::add_optional_union_type;
use mago_codex::ttype::atomic::TAtomic;
use mago_codex::ttype::atomic::array::TArray;
use mago_codex::ttype::atomic::array::key::ArrayKey;
use mago_codex::ttype::atomic::array::keyed::TKeyedArray;
use mago_codex::ttype::atomic::mixed::TMixed;
use mago_codex::ttype::atomic::object::TObject;
use mago_codex::ttype::atomic::object::named::TNamedObject;
use mago_codex::ttype::atomic::scalar::TScalar;
use mago_codex::ttype::atomic::scalar::class_like_string::TClassLikeString;
use mago_codex::ttype::atomic::scalar::float::TFloat;
use mago_codex::ttype::atomic::scalar::int::TInteger;
use mago_codex::ttype::atomic::scalar::string::TString;
use mago_codex::ttype::atomic::scalar::string::TStringCasing;
use mago_codex::ttype::cast::cast_atomic_to_callable;
use mago_codex::ttype::comparator::ComparisonResult;
use mago_codex::ttype::comparator::atomic_comparator;
use mago_codex::ttype::comparator::union_comparator;
use mago_codex::ttype::get_array_value_parameter;
use mago_codex::ttype::get_arraykey;
use mago_codex::ttype::get_closed_resource;
use mago_codex::ttype::get_mixed_keyed_array;
use mago_codex::ttype::get_numeric_string;
use mago_codex::ttype::get_open_resource;
use mago_codex::ttype::shared::EMPTY_KEYED_ARRAY_ATOMIC;
use mago_codex::ttype::shared::EMPTY_STRING_ATOMIC;
use mago_codex::ttype::union::TUnion;
use mago_span::HasSpan;
use mago_span::Span;
use mago_syntax::cst::Access;
use mago_syntax::cst::Argument;
use mago_syntax::cst::ArrayElement;
use mago_syntax::cst::Assignment;
use mago_syntax::cst::AssignmentOperator;
use mago_syntax::cst::Binary;
use mago_syntax::cst::BinaryOperator;
use mago_syntax::cst::Call;
use mago_syntax::cst::ClassConstantAccess;
use mago_syntax::cst::ClassLikeConstantSelector;
use mago_syntax::cst::ClassLikeMemberSelector;
use mago_syntax::cst::Construct;
use mago_syntax::cst::Expression;
use mago_syntax::cst::FunctionCall;
use mago_syntax::cst::Literal;
use mago_syntax::cst::LocalIdentifier;
use mago_syntax::cst::UnaryPrefix;
use mago_syntax::cst::UnaryPrefixOperator;
use mago_syntax::cst::Variable;
use mago_word::Word;
use mago_word::WordMap;
use mago_word::ascii_lowercase_word;
use mago_word::concat_word;
use mago_word::i64_word;
use mago_word::word;

use crate::artifacts::AnalysisArtifacts;
use crate::context::assertion::AssertionContext;
use crate::resolver::class_name::get_class_name_from_atomic;
use crate::resolver::function::BuiltinNarrowingFunction;
use crate::resolver::function::get_builtin_get_class_or_gettype_call;
use crate::utils::expression::expression_has_observable_side_effect;
use crate::utils::expression::get_array_key_id;
use crate::utils::expression::get_expression_id;
use crate::utils::expression::get_index_id;
use crate::utils::expression::get_literal_array_key;
use crate::utils::expression::get_non_nullsafe_expression_id;
use crate::utils::expression::remembered_call_reads_variables;
use crate::utils::misc::unwrap_expression;

#[derive(Debug, Clone, Copy)]
pub enum OtherValuePosition {
    Left,
    Right,
}

pub fn scrape_assertions<A>(
    mut expression: &Expression,
    artifacts: &AnalysisArtifacts,
    assertion_context: AssertionContext<'_, '_, A>,
) -> Vec<WordMap<AssertionSet>>
where
    A: Arena,
{
    expression = unwrap_expression(expression);

    let mut if_types = WordMap::default();

    let own_id = assertion_context.get_expression_id(expression);
    if let Some(var_name) = own_id {
        if_types.insert(var_name, vec![vec![Assertion::Truthy]]);
    }

    match expression {
        Expression::Assignment(Assignment { lhs, operator: AssignmentOperator::Assign(_), rhs }) => {
            if_types.extend(get_destructuring_assertions(lhs, rhs, artifacts, assertion_context));
        }
        Expression::UnaryPrefix(UnaryPrefix { operator: UnaryPrefixOperator::Not(_), operand }) => {
            let assertions = scrape_assertions(operand, artifacts, assertion_context);
            // Negating facts about multiple variables requires an OR across variable IDs.
            if assertions.len() != 1 || assertions[0].len() != 1 {
                return vec![];
            }

            let mut negated_assertions = WordMap::default();
            for assertion in assertions {
                for (var_name, assertion_set) in assertion {
                    negated_assertions
                        .entry(var_name)
                        .or_insert_with(Vec::new)
                        .extend(negate_assertion_set(assertion_set));
                }
            }

            return if negated_assertions.is_empty() { vec![] } else { vec![negated_assertions] };
        }
        Expression::Call(call) => {
            // A remembered call that reads variables narrows itself only when it asserts nothing else, as before such
            // calls were remembered: `!is_callable($v)` must keep negating the one assertion on `$v`.
            let reads_variables = own_id.filter(|id| remembered_call_reads_variables(id.as_bytes()));
            if let Some(id) = reads_variables {
                if_types.remove(&id);
            }

            // Collect `@assert` assertions.
            let custom_assertions = process_custom_assertions(call.span(), artifacts);
            if !custom_assertions.is_empty() {
                if_types.clear();
                if_types.extend(custom_assertions);
            }

            match call {
                // If the function does not have any, try collecting
                // assertions for special functions. is_array needs PHPStan's explicit parameters,
                // not the prelude's otherwise equivalent array<array-key, mixed> annotation. A strict in_array
                // narrows its needle even when a provider narrows its haystack.
                Call::Function(function_call) if if_types.is_empty()
                    || ((is_function_call_to(expression, assertion_context, b"is_array")
                        || is_function_call_with_arguments_to_one_of(expression, assertion_context, &[b"in_array"], 3))
                        && matches!(function_call.function, Expression::Identifier(id)
                            if assertion_context.codebase.get_function(assertion_context.resolved_names.get(id))
                                .is_none_or(|function| function.flags.is_built_in()))) => {
                    if_types.extend(scrape_special_function_call_assertions(
                        assertion_context,
                        artifacts,
                        function_call,
                    ));
                }
                _ => {}
            }

            // Pun: InArrayFunctionTypeSpecifyingExtension specifies `$needle === $item` for each item of a literal
            // haystack, so a string function needle whose items are all non-empty literals narrows its argument
            if is_function_call_with_arguments_to_one_of(expression, assertion_context, &[b"in_array"], 3)
                && let Call::Function(function_call) = call
                && let (Some(needle), Some(haystack), Some(strict)) = (
                    function_call.argument_list.arguments.first().map(mago_syntax::cst::Argument::value),
                    function_call.argument_list.arguments.get(1).map(mago_syntax::cst::Argument::value),
                    function_call.argument_list.arguments.get(2).map(mago_syntax::cst::Argument::value),
                )
                && artifacts.get_expression_type(strict).is_some_and(TUnion::is_true)
                && let Expression::Array(array) = unwrap_expression(haystack)
            {
                let values: Option<Vec<Vec<u8>>> = array
                    .elements
                    .iter()
                    .map(|element| match element {
                        ArrayElement::Value(value) => artifacts
                            .get_expression_type(value.value)?
                            .get_single_literal_string_value()
                            .map(<[u8]>::to_vec),
                        _ => None,
                    })
                    .collect();
                if let Some(values) = values
                    && !values.is_empty()
                    && let Some(narrowed) =
                        string_function_argument_assertions(needle, &values, artifacts, assertion_context)
                {
                    for (id, set) in narrowed {
                        if_types.entry(id).or_insert(set);
                    }
                }
            }

            // TypeSpecifier::create(): an assignment argument specifies its variable and its assigned expression,
            // along a chain of assignments
            if let Call::Function(function_call) = call {
                for argument in &function_call.argument_list.arguments {
                    let mut current = unwrap_expression(argument.value());
                    let Some(set) = assertion_context.get_expression_id(current).and_then(|id| if_types.get(&id).cloned())
                    else {
                        continue;
                    };
                    while let Expression::Assignment(assignment) = current
                        && assignment.operator.is_assign()
                    {
                        if let Some(rhs_id) = assigned_expression_id(assignment, assertion_context) {
                            if_types.entry(rhs_id).or_insert_with(|| set.clone());
                        }
                        current = unwrap_expression(assignment.rhs);
                    }
                }
            }

            if let Call::Function(FunctionCall { function: _, argument_list }) = call
                && 1 == argument_list.arguments.len()
                && let Some(first_argument) = argument_list.arguments.first()
                && !first_argument.is_unpacked()
                && let Some(first_argument_expression_id) = assertion_context.get_expression_id(first_argument.value())
            {
                if is_count_or_size_of_call(expression, artifacts, assertion_context) {
                    if_types.insert(first_argument_expression_id, vec![vec![Assertion::NonEmptyCountable(true)]]);
                } else if is_function_call_to(expression, assertion_context, b"function_exists") {
                    if_types.insert(
                        first_argument_expression_id,
                        vec![vec![Assertion::IsType(TAtomic::Scalar(TScalar::String(TString::callable())))]],
                    );
                } else if is_function_call_to(expression, assertion_context, b"is_callable")
                    && let Some(first_argument_type) = artifacts.get_expression_type(first_argument.value())
                {
                    let mut callables = vec![];

                    let mut add_callable_assertion = |atomic: &TAtomic| {
                        if let Some(callable) = cast_atomic_to_callable(atomic, assertion_context.codebase, None) {
                            callables.push(Assertion::IsType(TAtomic::Callable(callable.into_owned())));
                        } else if let TAtomic::Scalar(TScalar::String(string)) = atomic {
                            callables.push(Assertion::IsType(TAtomic::Scalar(TScalar::String(string.as_callable()))));
                        }
                    };

                    for argument_type_atomic in first_argument_type.types.as_ref() {
                        if let TAtomic::GenericParameter(generic_parameter) = argument_type_atomic {
                            for constrained_atomic in generic_parameter.constraint.types.as_ref() {
                                add_callable_assertion(constrained_atomic);
                            }

                            continue;
                        }

                        add_callable_assertion(argument_type_atomic);
                    }

                    if !callables.is_empty() {
                        if_types.insert(first_argument_expression_id, vec![callables]);
                    }
                }
            }

            if let Some(id) = reads_variables
                && if_types.is_empty()
            {
                if_types.insert(id, vec![vec![Assertion::Truthy]]);
            }
        }
        Expression::Construct(construct) => match construct {
            Construct::Empty(empty_construct) => {
                let Some(value_id) = get_isset_expression_id(empty_construct.value, artifacts, assertion_context)
                else {
                    return vec![];
                };

                if let Expression::Variable(variable) = empty_construct.value
                    && let Some(expression_type) = artifacts.get_expression_type(variable)
                    && !expression_type.is_mixed()
                    && !expression_type.possibly_undefined()
                {
                    if_types.insert(value_id, vec![vec![Assertion::Falsy]]);
                } else {
                    if_types.insert(value_id, vec![vec![Assertion::IsNotIsset, Assertion::Falsy]]);
                }
            }
            Construct::Isset(isset_construct) => {
                for value in &isset_construct.values {
                    if let Some(value_id) = get_isset_expression_id(value, artifacts, assertion_context) {
                        // Keep isset's definition-certainty contract even for a known variable.
                        // Its false edge is not interchangeable with an ordinary null comparison.
                        if_types.entry(value_id).or_insert_with(|| vec![vec![Assertion::IsIsset]]);
                    }

                    // Pun: DefaultNarrowingHelper::createIssetTruthyChainTypes() narrows the key of every offset in
                    // the chain, so `isset($a[$k][$j])` narrows `$k` as well as `$j`
                    let mut chain: &Expression<'_> = value;
                    while let Expression::ArrayAccess(array_access) = unwrap_expression(chain) {
                        let access = chain;
                        chain = array_access.array;
                        if matches!(unwrap_expression(array_access.index), Expression::Variable(_))
                            && let Some(key_id) = assertion_context.get_expression_id(array_access.index)
                            && let Some(array_type) = artifacts.get_expression_type(array_access.array)
                            && array_type.types.as_ref().iter().all(|atomic| matches!(atomic, TAtomic::Array(_)))
                            && let Some(input_key_type) = artifacts.get_expression_type(array_access.index)
                            && input_key_type
                                .types
                                .as_ref()
                                .iter()
                                .all(|atomic| matches!(atomic, TAtomic::Scalar(TScalar::String(_) | TScalar::Integer(_))))
                            // Pun: a literal key is already as narrow as the keys can make it. Its `InArray` clause only
                            // turns the negation into a disjunction, so `!isset($a[$key])` would no longer narrow `$a`.
                            && input_key_type.get_single_array_key().is_none()
                            && let Some(key_type) =
                                get_possible_array_key_argument_type(array_type, input_key_type, assertion_context.codebase)
                        {
                            if_types.entry(key_id).or_default().push(vec![Assertion::InArray(key_type)]);
                        }

                        // Pun: AllowedArrayKeysTypes::narrowOffsetKeyType() also specifies a key that is an offset or a
                        // property of something else, `isset($a[$b['id']])` as much as `isset($a[$id])`: what it is of
                        // `mixed` is not an error to read afterwards
                        if matches!(unwrap_expression(array_access.index), Expression::ArrayAccess(_) | Expression::Access(_))
                            && let Some(key_id) = assertion_context.get_expression_id(array_access.index)
                            && let Some(array_type) = artifacts.get_expression_type(array_access.array)
                            && !array_type.types.is_empty()
                            && array_type.types.as_ref().iter().all(|atomic| matches!(atomic, TAtomic::Array(array) if !array.is_empty()))
                            && artifacts.get_expression_type(array_access.index).is_some_and(TUnion::is_mixed)
                        {
                            // not `IsIsset`: null is a key as well, and what holds the key is not narrowed
                            if_types
                                .entry(key_id)
                                .or_default()
                                .push(vec![Assertion::IsNotType(TAtomic::Object(TObject::Any))]);
                        }

                        // Pun: PHPStan proves the array non-empty only when nothing but an array can be offset
                        // (`array|null` stays possibly empty).
                        if assertion_context.get_expression_id(access).is_none()
                            && artifacts
                                .get_expression_type(array_access.array)
                                .is_some_and(|array_type| array_type.types.iter().all(TAtomic::is_array))
                            && let Some(array_id) = assertion_context.get_expression_id(array_access.array)
                        {
                            if_types.entry(array_id).or_default().push(vec![Assertion::NonEmptyCountable(false)]);
                        }
                    }
                }
            }
            _ => {}
        },
        Expression::Binary(binary) => match binary.operator {
            BinaryOperator::Equal(_) | BinaryOperator::Identical(_) => {
                let mut assertions = scrape_equality_assertions(
                    binary.lhs,
                    binary.operator.is_identity(),
                    binary.rhs,
                    artifacts,
                    assertion_context,
                );
                // Pun: IdenticalNarrowingHelper, a string function's literal result narrows its argument
                if binary.operator.is_identity() {
                    let narrowed = [(binary.lhs, binary.rhs), (binary.rhs, binary.lhs)].into_iter().find_map(
                        |(call, literal)| {
                            let value = artifacts.get_expression_type(literal)?.get_single_literal_string_value()?.to_vec();
                            string_function_argument_assertions(call, &[value], artifacts, assertion_context)
                        },
                    );
                    if let Some(narrowed) = narrowed {
                        match assertions.first_mut() {
                            Some(first) => {
                                for (id, set) in narrowed {
                                    first.entry(id).or_insert(set);
                                }
                            }
                            None => assertions.push(narrowed),
                        }
                    }
                }
                add_count_bound_assertions(binary, artifacts, assertion_context, &mut assertions);

                return assertions;
            }
            BinaryOperator::NotEqual(_) | BinaryOperator::NotIdentical(_) | BinaryOperator::AngledNotEqual(_) => {
                return scrape_inequality_assertions(
                    binary.lhs,
                    &binary.operator,
                    binary.rhs,
                    artifacts,
                    assertion_context,
                );
            }
            BinaryOperator::NullCoalesce(_) => {
                let rhs = unwrap_expression(binary.rhs);
                if matches!(rhs, Expression::Literal(Literal::Null(_))) {
                    let var_name = assertion_context.get_expression_id(binary.lhs);

                    if let Some(var_name) = var_name {
                        let holds =
                            if reads_property(binary.lhs) { Assertion::IsNotType(TAtomic::Null) } else { Assertion::IsIsset };
                        if_types.insert(var_name, vec![vec![holds]]);
                    }
                }
            }
            BinaryOperator::GreaterThan(_)
            | BinaryOperator::GreaterThanOrEqual(_)
            | BinaryOperator::LessThan(_)
            | BinaryOperator::LessThanOrEqual(_)
                if let Some(null_position) = has_null_variable(binary.lhs, binary.rhs, artifacts) =>
            {
                return scrape_null_order_assertions(binary, artifacts, assertion_context, null_position);
            }
            BinaryOperator::GreaterThan(_) | BinaryOperator::GreaterThanOrEqual(_) => {
                let mut assertions = scrape_greater_than_assertions(
                    binary.lhs,
                    &binary.operator,
                    binary.rhs,
                    artifacts,
                    assertion_context,
                );
                add_not_nan_assertions(binary.lhs, binary.rhs, artifacts, assertion_context, &mut assertions);
                add_count_bound_assertions(binary, artifacts, assertion_context, &mut assertions);

                return assertions;
            }
            BinaryOperator::LessThan(_) | BinaryOperator::LessThanOrEqual(_) => {
                let mut assertions = scrape_lesser_than_assertions(
                    binary.lhs,
                    &binary.operator,
                    binary.rhs,
                    artifacts,
                    assertion_context,
                );
                add_not_nan_assertions(binary.lhs, binary.rhs, artifacts, assertion_context, &mut assertions);
                add_count_bound_assertions(binary, artifacts, assertion_context, &mut assertions);

                return assertions;
            }
            BinaryOperator::Instanceof(_) => {
                return scrape_instanceof_assertions(binary.lhs, binary.rhs, artifacts, assertion_context);
            }
            _ => {}
        },
        _ => {}
    }

    if if_types.is_empty() { vec![] } else { vec![if_types] }
}

/// The id of an assignment's assigned expression, which `TypeSpecifier::create()` specifies with its variable. An
/// expression reading the variable itself (`$name = $name->value`) describes the value before the assignment.
pub(crate) fn assigned_expression_id<A>(
    assignment: &Assignment,
    assertion_context: AssertionContext<'_, '_, A>,
) -> Option<Word>
where
    A: Arena,
{
    if !assignment.operator.is_assign() {
        return None;
    }

    let rhs_id = assertion_context.get_expression_id(assignment.rhs)?;
    match assertion_context.get_expression_id(assignment.lhs) {
        Some(lhs_id) if crate::context::scope::var_has_root(rhs_id, lhs_id) => None,
        _ => Some(rhs_id),
    }
}

/// PHP compares a value with `null` through `""` or `false`, so `$x > null` holds where `$x != null`
/// does and `$x <= null` where `$x == null` does, while `>=` always holds and `<` never does.
fn scrape_null_order_assertions<A>(
    binary: &Binary,
    artifacts: &AnalysisArtifacts,
    assertion_context: AssertionContext<'_, '_, A>,
    null_position: OtherValuePosition,
) -> Vec<WordMap<AssertionSet>>
where
    A: Arena,
{
    let greater = matches!(binary.operator, BinaryOperator::GreaterThan(_) | BinaryOperator::GreaterThanOrEqual(_))
        == matches!(null_position, OtherValuePosition::Right);
    let or_equal =
        matches!(binary.operator, BinaryOperator::GreaterThanOrEqual(_) | BinaryOperator::LessThanOrEqual(_));

    match (greater, or_equal) {
        (true, false) => {
            get_null_inequality_assertions(binary.lhs, false, binary.rhs, artifacts, assertion_context, null_position)
        }
        (false, true) => {
            get_null_equality_assertions(binary.lhs, false, binary.rhs, artifacts, assertion_context, null_position)
        }
        _ => vec![],
    }
}

/// `isset($object->name)` finds a property its class does not declare, as `property_exists()` does.
pub(crate) fn get_found_property_assertion<A>(
    value: &Expression,
    artifacts: &AnalysisArtifacts,
    assertion_context: AssertionContext<'_, '_, A>,
) -> Option<(Word, Assertion)>
where
    A: Arena,
{
    let Expression::Access(Access::Property(access)) = unwrap_expression(value) else {
        return None;
    };

    let ClassLikeMemberSelector::Identifier(name) = &access.property else {
        return None;
    };

    let property_id = concat_word!("$", name.value);
    let object_type = artifacts.get_expression_type(access.object)?;
    let declares_nowhere = object_type.types.iter().all(|atomic| {
        matches!(atomic, TAtomic::Object(TObject::Named(named))
            if !assertion_context.codebase.property_exists(named.name.as_bytes(), property_id.as_bytes()))
    });

    if !declares_nowhere {
        return None;
    }

    let object_id = assertion_context.get_expression_id(access.object)?;

    Some((object_id, Assertion::IsType(TAtomic::Object(TObject::new_has_property(word(name.value))))))
}

/// A destructuring that is truthy had an array for its source: a variable whose item every array
/// of the source has, and never as null, is not null.
fn get_destructuring_assertions<A>(
    target: &Expression,
    source: &Expression,
    artifacts: &AnalysisArtifacts,
    assertion_context: AssertionContext<'_, '_, A>,
) -> WordMap<AssertionSet>
where
    A: Arena,
{
    let mut if_types = WordMap::default();
    let elements = match unwrap_expression(target) {
        Expression::Array(array) => &array.elements,
        Expression::List(list) => &list.elements,
        Expression::LegacyArray(array) => &array.elements,
        _ => return if_types,
    };

    let Some(source_type) = artifacts.get_expression_type(source) else {
        return if_types;
    };

    let mut arrays = vec![];
    let mut may_be_null = false;
    for atomic in source_type.types.as_ref() {
        match atomic {
            TAtomic::Null => may_be_null = true,
            TAtomic::Scalar(scalar) if scalar.is_false() => may_be_null = true,
            TAtomic::Array(array) => arrays.push(array),
            _ => return if_types,
        }
    }

    if !may_be_null || arrays.is_empty() {
        return if_types;
    }

    for (offset, element) in elements.iter().enumerate() {
        let (key, value) = match element {
            ArrayElement::Value(element) => (ArrayKey::Integer(offset as i64), element.value),
            ArrayElement::KeyValue(element) => {
                let Some(key_type) = artifacts.get_expression_type(element.key) else {
                    continue;
                };

                match (key_type.get_single_literal_int_value(), key_type.get_single_literal_string_value()) {
                    (Some(key), _) => (ArrayKey::Integer(key), element.value),
                    (_, Some(key)) => (ArrayKey::String(word(key)), element.value),
                    _ => continue,
                }
            }
            _ => continue,
        };

        let Some(variable_id) = assertion_context.get_expression_id(value) else {
            continue;
        };

        let always_set = arrays.iter().all(|array| {
            let item = match (array, key) {
                (TArray::List(list), ArrayKey::Integer(index)) => {
                    usize::try_from(index).ok().and_then(|index| list.known_elements.as_ref()?.get(&index))
                }
                (TArray::Keyed(keyed), key) => keyed.known_items.as_ref().and_then(|items| items.get(&key)),
                _ => None,
            };

            item.is_some_and(|(optional, item_type)| !optional && !item_type.has_null() && !item_type.has_mixed())
        });

        if always_set {
            if_types.insert(variable_id, vec![vec![Assertion::IsNotType(TAtomic::Null)]]);
        }
    }

    if_types
}

fn process_custom_assertions(expression_span: Span, artifacts: &AnalysisArtifacts) -> WordMap<AssertionSet> {
    let range = (expression_span.start.offset, expression_span.end.offset);
    let mut assertions = artifacts.if_true_assertions.get(&range).cloned().unwrap_or_default();

    assertions.retain(|_, assertion_set| {
        assertion_set.retain(|assertions| !assertions.iter().any(Assertion::has_equality));
        !assertion_set.is_empty()
    });

    // Several variables in `@assert-if-false` are not each narrowed in the true branch: one failing is enough
    if let Some(if_false_assertions) = artifacts.if_false_assertions.get(&range)
        && if_false_assertions.len() == 1
    {
        for (variable, assertion_set) in if_false_assertions {
            for assertion_group in assertion_set {
                // an overwrite has no negation to narrow the truthy branch with
                if assertion_group.iter().any(|a| a.has_equality() || matches!(a, Assertion::Overwrite(_))) {
                    continue;
                }

                assertions.entry(*variable).or_default().extend(negate_assertion_set(vec![assertion_group.clone()]));
            }
        }
    }

    assertions
}

fn get_argument_for_parameter<'ast, 'arena>(
    function_call: &'ast FunctionCall<'arena>,
    function_metadata: Option<&FunctionLikeMetadata>,
    position: usize,
) -> Option<&'ast Expression<'arena>> {
    let arguments = &function_call.argument_list.arguments;
    if let Some(Argument::Positional(argument)) = arguments.get(position) {
        return Some(argument.value);
    }

    let parameter_name = function_metadata?.parameters.get(position)?.get_name().0;
    let parameter_name = parameter_name.as_bytes().strip_prefix(b"$").unwrap_or(parameter_name.as_bytes());
    arguments.iter().find_map(|argument| match argument {
        Argument::Named(named) if named.name.value == parameter_name => Some(named.value),
        _ => None,
    })
}

fn scrape_special_function_call_assertions<A>(
    assertion_context: AssertionContext<'_, '_, A>,
    artifacts: &AnalysisArtifacts,
    function_call: &FunctionCall,
) -> WordMap<AssertionSet>
where
    A: Arena,
{
    let mut if_types = WordMap::default();

    let Expression::Identifier(function_identifier) = function_call.function else {
        return if_types;
    };

    let function_name = ascii_lowercase_word(function_identifier.value());
    let resolved_function_name = ascii_lowercase_word(assertion_context.resolved_names.get(function_identifier));
    let should_check_against_unresolved = function_identifier.is_local()
        && !assertion_context.resolved_names.is_imported(function_identifier)
        && !assertion_context.codebase.function_exists(resolved_function_name.as_bytes());

    let function_metadata = assertion_context.codebase.get_function(resolved_function_name.as_bytes()).or_else(|| {
        should_check_against_unresolved
            .then(|| assertion_context.codebase.get_function(function_name.as_bytes()))
            .flatten()
    });
    let argument = |position: usize| get_argument_for_parameter(function_call, function_metadata, position);

    let is_subclass_of_call = (should_check_against_unresolved && function_name.as_bytes() == b"is_subclass_of")
        || resolved_function_name.as_bytes() == b"is_subclass_of";

    let is_array_key_exists = |name: &[u8]| matches!(name, b"array_key_exists" | b"key_exists");
    if (should_check_against_unresolved && is_array_key_exists(function_name.as_bytes()))
        || is_array_key_exists(resolved_function_name.as_bytes())
    {
        let key_argument = argument(0);
        let array_argument = argument(1);

        if let (Some(key_argument), Some(array_argument)) = (key_argument, array_argument)
            && get_expression_array_key(artifacts, key_argument).is_none()
        {
            if let Some(array_id) = assertion_context.get_expression_id(array_argument)
                && let Some(index_id) = get_index_id(
                    key_argument,
                    assertion_context.this_class_name,
                    assertion_context.resolved_names,
                    Some(assertion_context.codebase),
                )
            {
                let access_id = concat_word!(array_id.as_bytes(), b"[", index_id.as_bytes(), b"]");
                if_types.insert(access_id, vec![vec![Assertion::ArrayKeyExists]]);
            }

            if let Some(key_id) = assertion_context.get_expression_id(key_argument)
                && let Some(array_type) = artifacts.get_expression_type(array_argument)
                && let Some(input_key_type) = artifacts.get_expression_type(key_argument)
                && let Some(key_type) =
                    get_possible_array_key_argument_type(array_type, input_key_type, assertion_context.codebase)
            {
                if_types.insert(key_id, vec![vec![Assertion::InArray(key_type)]]);
            }

            if !if_types.is_empty() {
                return if_types;
            }
        }
    }

    // `is_finite()` only says the float it got is none of `INF`, `-INF` and `NAN`: an int or a numeric string
    // (coerced outside strict types) stays what it was.
    if ((should_check_against_unresolved && function_name.as_bytes() == b"is_finite")
        || resolved_function_name.as_bytes() == b"is_finite")
        && let Some(argument) = argument(0)
        && let Some(variable_id) = assertion_context.get_expression_id(argument)
    {
        if_types.insert(
            variable_id,
            [TFloat::PositiveInfinite, TFloat::NegativeInfinite, TFloat::Nan]
                .into_iter()
                .map(|special| vec![Assertion::IsNotType(TAtomic::Scalar(TScalar::Float(special)))])
                .collect(),
        );

        return if_types;
    }

    // An array `in_array()` finds a value in is not empty; not finding one says nothing about its size.
    if ((should_check_against_unresolved && function_name.as_bytes() == b"in_array")
        || resolved_function_name.as_bytes() == b"in_array")
        && let (Some(needle), Some(haystack)) = (argument(0), argument(1))
        && let Some(haystack_id) = assertion_context.get_expression_id(haystack)
        && in_array_proves_non_empty(needle, haystack, argument(2), artifacts, assertion_context.codebase)
    {
        if_types.insert(haystack_id, vec![vec![Assertion::NonEmptyCountable(false)]]);
    }

    let (argument_variable_id_position, function_assertions) = {
        let ctype_assertion = |asserted: TString| {
            let asserted = TAtomic::Scalar(TScalar::String(asserted));
            let argument_type = argument(0).and_then(|argument| artifacts.get_expression_type(argument));

            if argument_type.is_some_and(|argument_type| {
                argument_type.types.iter().any(
                    |atomic| matches!(atomic, TAtomic::Scalar(TScalar::String(string)) if string.literal.is_some()),
                ) || union_comparator::is_contained(
                    assertion_context.codebase,
                    argument_type,
                    &TUnion::from_atomic(asserted.clone()),
                )
            }) {
                return None;
            }

            Some((0, vec![Assertion::IsType(asserted)]))
        };

        let get_builtin_assertion = |name: &[u8]| match name {
            b"array_key_exists" | b"key_exists" => argument(0)
                .and_then(|array_key| get_expression_array_key(artifacts, array_key))
                .map(|key| (1, vec![Assertion::HasArrayKey(key)])),
            b"is_array" if assertion_context.codebase.get_function(resolved_function_name.as_bytes())
                .is_none_or(|function| function.flags.is_built_in()) => {
                // IsArrayFunctionTypeSpecifyingExtension uses explicit mixed for both parameters.
                let mixed = std::sync::Arc::new(TUnion::from_atomic(TAtomic::Mixed(TMixed::new().with_is_explicit(true))));
                Some((0, vec![Assertion::IsType(TAtomic::Array(TArray::Keyed(TKeyedArray::new_with_parameters(
                    mixed.clone(), mixed,
                ))))]))
            }
            b"is_countable" => Some((0, vec![Assertion::Countable])),
            b"is_infinite" => Some((
                0,
                vec![
                    Assertion::IsType(TAtomic::Scalar(TScalar::Float(TFloat::PositiveInfinite))),
                    Assertion::IsType(TAtomic::Scalar(TScalar::Float(TFloat::NegativeInfinite))),
                ],
            )),
            b"is_nan" => Some((0, vec![Assertion::IsType(TAtomic::Scalar(TScalar::Float(TFloat::Nan)))])),
            b"ctype_digit" => {
                ctype_assertion(TString::general_with_props(true, false, false, false, TStringCasing::Unspecified))
            }
            b"ctype_lower" => {
                ctype_assertion(TString::general_with_props(false, false, true, false, TStringCasing::Lowercase))
            }
            b"ctype_upper" => {
                ctype_assertion(TString::general_with_props(false, false, true, false, TStringCasing::Uppercase))
            }
            b"count" => Some((0, vec![Assertion::HasAtLeastCount(1)])),
            // With an explicit encoding, a stateful one (`ISO-2022-JP`) counts its escape sequences as no characters.
            b"strlen" => Some((0, vec![Assertion::StringLengthGreaterThanOrEqual(1)])),
            b"mb_strlen" if argument(1).is_none() => Some((0, vec![Assertion::StringLengthGreaterThanOrEqual(1)])),
            b"function_exists" => {
                Some((0, vec![Assertion::IsType(TAtomic::Scalar(TScalar::String(TString::callable())))]))
            }
            b"method_exists" if assertion_context.trust_existence_checks => {
                let method_name = argument(1)
                    .and_then(|expr| artifacts.get_expression_type(expr))
                    .and_then(|ty| ty.get_single_literal_string_value())?;

                Some((0, vec![Assertion::IsType(TAtomic::Object(TObject::new_has_method(word(method_name))))]))
            }
            b"property_exists" if assertion_context.trust_existence_checks => {
                // PropertyExistsTypeSpecifyingExtension asserts nothing of a value that may be a string, `mixed`
                // included: only an object, or a type that cannot be a string, has the property afterwards.
                let subject = argument(0).and_then(|expr| artifacts.get_expression_type(expr))?;
                if subject.is_mixed()
                    || subject.types.iter().any(|atomic| {
                        matches!(
                            atomic,
                            TAtomic::Scalar(
                                TScalar::String(_)
                                    | TScalar::ArrayKey
                                    | TScalar::Generic
                                    | TScalar::ClassLikeString(_)
                            )
                        )
                    })
                {
                    return None;
                }

                let property_name = argument(1)
                    .and_then(|expr| artifacts.get_expression_type(expr))
                    .and_then(|ty| ty.get_single_literal_string_value())?;

                Some((0, vec![Assertion::IsType(TAtomic::Object(TObject::new_has_property(word(property_name))))]))
            }
            b"is_a" | b"is_subclass_of" => {
                let class_name_type = argument(1).and_then(|expr| artifacts.get_expression_type(expr))?;

                let is_subclass_of_call = name == b"is_subclass_of";
                let allow_string = argument(2)
                    .and_then(|argument| artifacts.get_expression_type(argument))
                    .map_or(is_subclass_of_call, |t| !t.is_false());

                let subject_is_string_only =
                    argument(0).and_then(|expr| artifacts.get_expression_type(expr)).is_some_and(|subject| {
                        !subject.types.is_empty()
                            && subject
                                .types
                                .iter()
                                .all(|atomic| matches!(atomic, TAtomic::Scalar(scalar) if scalar.is_any_string()))
                    });

                let mut assertions = vec![];
                for atomic in class_name_type.types.as_ref() {
                    let Some(resolved) = get_class_name_from_atomic(assertion_context.codebase, atomic) else {
                        continue;
                    };

                    let object_type = resolved.get_object_type(assertion_context.codebase);
                    let names_template = matches!(
                        atomic,
                        TAtomic::GenericParameter(_)
                            | TAtomic::Scalar(TScalar::ClassLikeString(TClassLikeString::Generic { .. }))
                    );
                    let assertion = if resolved.fqcn.is_some()
                        && (resolved.is_from_literal_class_string() || (resolved.is_final && !names_template))
                    {
                        if is_subclass_of_call { Assertion::IsStrictSubclassOf } else { Assertion::IsType }
                    } else {
                        Assertion::IsIdentical
                    };

                    if allow_string {
                        assertions.push(assertion(TAtomic::Scalar(TScalar::class_string_of_type(object_type.clone()))));
                    }

                    if !(allow_string && subject_is_string_only) {
                        assertions.push(assertion(object_type));
                    }
                }

                if assertions.is_empty() {
                    return None;
                }

                Some((0, assertions))
            }
            b"in_array" => {
                let should_strict_check = argument(2)
                    .and_then(|argument| artifacts.get_expression_type(argument))
                    .is_some_and(TUnion::is_true);

                if !should_strict_check {
                    return None;
                }

                let checked_array = argument(1).and_then(|expr| artifacts.get_expression_type(expr))?;

                get_in_array_assertions(checked_array, assertion_context.codebase)
                    .map(|value_assertions| (0, value_assertions))
            }
            _ => None,
        };

        let mut result = None;
        if should_check_against_unresolved {
            result = get_builtin_assertion(function_name.as_bytes());
        }

        if result.is_none() {
            result = get_builtin_assertion(resolved_function_name.as_bytes());
        }

        let Some(found_assertions) = result else {
            return if_types;
        };

        found_assertions
    };

    let extract_expression_id = |argument_expression: &Expression| {
        if let Some(id) = assertion_context.get_expression_id(argument_expression) {
            return Some((id, false));
        }

        if let Expression::Binary(binary) = unwrap_expression(argument_expression)
            && matches!(binary.operator, BinaryOperator::NullCoalesce(_))
            && matches!(unwrap_expression(binary.rhs), Expression::Literal(Literal::Null(_)))
            && let Some(lhs_id) = assertion_context.get_expression_id(binary.lhs)
        {
            return Some((lhs_id, !reads_property(binary.lhs)));
        }

        None
    };

    if let Some(argument) = argument(argument_variable_id_position)
        && let Some((variable_id, needs_isset)) = extract_expression_id(argument)
    {
        let mut assertions = vec![function_assertions];
        if is_subclass_of_call {
            // `is_subclass_of()` is strict: the target class is not a subclass of itself.
            for excluded in
                get_is_subclass_of_self_exclusions(assertion_context, artifacts, function_call, function_metadata)
            {
                assertions.insert(0, vec![Assertion::IsNotIdentical(excluded)]);
            }
        }

        if needs_isset {
            assertions.push(vec![Assertion::IsIsset]);
        }

        if_types.insert(variable_id, assertions);
    }

    if_types
}

/// The id under which the body of `if (in_array($needle, $haystack[, $strict]))` remembers the call held, rooted
/// at the haystack so any change to it forgets the fact. `array_search()` with the same arguments then cannot
/// return `false`.
pub(crate) fn get_in_array_fact_id<A>(
    assertion_context: AssertionContext<'_, '_, A>,
    artifacts: &AnalysisArtifacts,
    call: &FunctionCall,
    strict: Option<bool>,
) -> Option<Word>
where
    A: Arena,
{
    if call.argument_list.arguments.iter().any(Argument::is_unpacked) {
        return None;
    }

    let function_metadata = assertion_context.codebase.get_function(b"in_array");
    let argument = |position: usize| get_argument_for_parameter(call, function_metadata, position);
    let needle = argument(0)?;
    let haystack_id = assertion_context.get_expression_id(argument(1)?)?;
    let needle_id = get_index_id(
        needle,
        assertion_context.this_class_name,
        assertion_context.resolved_names,
        Some(assertion_context.codebase),
    )?;
    let strict = strict.unwrap_or_else(|| {
        argument(2).and_then(|argument| artifacts.get_expression_type(argument)).is_some_and(TUnion::is_true)
    });

    Some(concat_word!(
        haystack_id.as_bytes(),
        b"::in_array(",
        needle_id.as_bytes(),
        if strict { b", strict)" as &[u8] } else { b")" }
    ))
}

/// Pun: as PHPStan's `InArrayFunctionTypeSpecifyingExtension`, a true `in_array()` makes its haystack non-empty
/// when the comparison is strict, or as good as strict (both sides ints, floats, strings or bools), or when the
/// items' type covers the needle: a loose `in_array($string, $ints)` says nothing.
fn in_array_proves_non_empty(
    needle: &Expression,
    haystack: &Expression,
    strict: Option<&Expression>,
    artifacts: &AnalysisArtifacts,
    codebase: &CodebaseMetadata,
) -> bool {
    let is_strict = strict.and_then(|strict| artifacts.get_expression_type(strict)).is_some_and(TUnion::is_true);
    let Some(needle_type) = artifacts.get_expression_type(needle) else {
        return false;
    };

    artifacts.get_expression_type(haystack).is_some_and(|haystack_type| {
        haystack_type.types.iter().all(|atomic| {
            let TAtomic::Array(array) = atomic else {
                return false;
            };

            let value_type = get_array_value_parameter(array, codebase);
            let both = |is_kind: fn(&TAtomic) -> bool| {
                needle_type.types.iter().chain(value_type.types.iter()).all(is_kind)
            };

            is_strict
                || both(TAtomic::is_int)
                || both(TAtomic::is_float)
                || both(TAtomic::is_any_string)
                || both(TAtomic::is_bool)
                || union_comparator::is_contained_by(
                    codebase,
                    needle_type,
                    &value_type,
                    false,
                    false,
                    false,
                    &mut ComparisonResult::new(),
                )
        })
    })
}

fn get_in_array_assertions(haystack: &TUnion, codebase: &CodebaseMetadata) -> Option<Vec<Assertion>> {
    let mut value_types = None;
    let mut required_values: Option<BTreeSet<TAtomic>> = None;
    for atomic in haystack.types.as_ref() {
        let TAtomic::Array(array) = atomic else {
            return None;
        };

        let array_value_type = get_array_value_parameter(array, codebase);
        let mut array_required_values = BTreeSet::new();
        let mut add_required_value = |value_type: &TUnion| {
            if !value_type.is_single() {
                return;
            }

            let value = value_type.get_single();
            if value.is_literal()
                || value.is_literal_class_string()
                || matches!(value, TAtomic::Object(TObject::Enum(r#enum)) if r#enum.case.is_some())
            {
                array_required_values.insert(value.clone());
            }
        };

        if array.is_non_empty() {
            add_required_value(&array_value_type);
        }

        match array {
            TArray::Keyed(keyed) => {
                if let Some(items) = keyed.get_known_items() {
                    for (optional, value_type) in items.values() {
                        if !optional {
                            add_required_value(value_type);
                        }
                    }
                }
            }
            TArray::List(list) => {
                if let Some(items) = list.get_known_elements() {
                    for (optional, value_type) in items.values() {
                        if !optional {
                            add_required_value(value_type);
                        }
                    }
                }
            }
        }

        if let Some(required_values) = &mut required_values {
            required_values.retain(|value| array_required_values.contains(value));
        } else {
            required_values = Some(array_required_values);
        }

        value_types = Some(add_optional_union_type(array_value_type, value_types.as_ref(), codebase));
    }

    let value_types = value_types?;
    let required_values = required_values?;
    let has_unknown_values = value_types.types.iter().any(|value| !required_values.contains(value));
    let mut value_assertions = required_values
        .into_iter()
        .map(|value| {
            if matches!(value, TAtomic::Object(TObject::Enum(_))) {
                Assertion::IsType(value)
            } else {
                Assertion::IsIdentical(value)
            }
        })
        .collect::<Vec<_>>();

    if has_unknown_values {
        value_assertions.insert(0, Assertion::InArray(value_types));
    }

    Some(value_assertions)
}

/// Returns the literal class-strings in the subject of an `is_subclass_of()` call that name the
/// target class itself. `is_subclass_of(Foo::class, Foo::class)` is `false`, so these literals
/// must be removed when the call is true, and kept when it is false.
fn get_is_subclass_of_self_exclusions<A>(
    assertion_context: AssertionContext<'_, '_, A>,
    artifacts: &AnalysisArtifacts,
    function_call: &FunctionCall,
    function_metadata: Option<&FunctionLikeMetadata>,
) -> Vec<TAtomic>
where
    A: Arena,
{
    let argument = |position: usize| get_argument_for_parameter(function_call, function_metadata, position);
    let allow_string =
        argument(2).and_then(|argument| artifacts.get_expression_type(argument)).is_none_or(|t| !t.is_false());
    if !allow_string {
        return vec![];
    }

    let Some(target_name) = argument(1)
        .and_then(|argument| artifacts.get_expression_type(argument))
        .filter(|target| target.is_single())
        .and_then(|target| get_class_name_from_atomic(assertion_context.codebase, target.get_single()))
        .and_then(|resolved| resolved.fqcn)
    else {
        return vec![];
    };

    let Some(subject) = argument(0).and_then(|argument| artifacts.get_expression_type(argument)) else {
        return vec![];
    };

    subject
        .types
        .iter()
        .filter(|atomic| {
            matches!(
                atomic,
                TAtomic::Scalar(TScalar::ClassLikeString(TClassLikeString::Literal { value }))
                    if value.as_bytes().eq_ignore_ascii_case(target_name.as_bytes())
            )
        })
        .cloned()
        .collect()
}

fn get_possible_array_key_argument_type(
    array_type: &TUnion,
    input_key_type: &TUnion,
    codebase: &CodebaseMetadata,
) -> Option<TUnion> {
    let mut key_type = None;

    for atomic in array_type.types.as_ref() {
        let TAtomic::Array(array) = atomic else {
            continue;
        };

        match array {
            TArray::Keyed(keyed) => {
                if let Some(known_items) = keyed.get_known_items() {
                    for key in known_items.keys() {
                        add_possible_key_argument_type(&key.to_atomic(), input_key_type, &mut key_type, codebase);
                    }
                }

                if let Some((parameter, _)) = keyed.get_generic_parameters() {
                    for atomic in parameter.types.as_ref() {
                        add_possible_key_argument_type(atomic, input_key_type, &mut key_type, codebase);
                    }
                }
            }
            TArray::List(list) => {
                if !list.get_element_type().is_never() {
                    add_possible_key_argument_type(
                        &TAtomic::Scalar(TScalar::Integer(TInteger::unspecified())),
                        input_key_type,
                        &mut key_type,
                        codebase,
                    );

                    continue;
                }

                if let Some(known_elements) = list.get_known_elements() {
                    for index in known_elements.keys() {
                        let Ok(index) = i64::try_from(*index) else {
                            add_possible_key_argument_type(
                                &TAtomic::Scalar(TScalar::Integer(TInteger::unspecified())),
                                input_key_type,
                                &mut key_type,
                                codebase,
                            );

                            break;
                        };

                        add_possible_key_argument_type(
                            &ArrayKey::Integer(index).to_atomic(),
                            input_key_type,
                            &mut key_type,
                            codebase,
                        );
                    }
                }
            }
        }
    }

    key_type
}

fn add_possible_key_argument_type(
    key: &TAtomic,
    input_key_type: &TUnion,
    possible_type: &mut Option<TUnion>,
    codebase: &CodebaseMetadata,
) {
    let add = |candidate, possible_type: &mut Option<TUnion>| {
        *possible_type = Some(add_optional_union_type(candidate, possible_type.as_ref(), codebase));
    };

    let accepts_all_scalars = input_key_type.is_mixed() || input_key_type.has_scalar();

    // Pun: ArrayKeyExistsFunctionTypeSpecifyingExtension narrows the key to the array's key type, with its string form
    // when the key may be a string; PHP casts a float or bool key, so neither is ever kept.
    match key {
        TAtomic::Scalar(TScalar::Integer(integer)) => {
            if accepts_all_scalars
                || input_key_type.types.iter().any(|atomic| match atomic {
                    TAtomic::Scalar(scalar) => {
                        matches!(scalar, TScalar::Integer(_) | TScalar::ArrayKey | TScalar::Numeric)
                    }
                    TAtomic::GenericParameter(parameter) => parameter.constraint.has_int(),
                    _ => false,
                })
            {
                add(TUnion::from_atomic(key.clone()), possible_type);
            }

            if accepts_all_scalars || input_key_type.has_string() {
                if let Some(value) = integer.get_literal_value() {
                    add(TUnion::from_atomic(TAtomic::Scalar(TScalar::literal_string(i64_word(value)))), possible_type);
                } else {
                    add(get_numeric_string(), possible_type);
                }
            }
        }
        TAtomic::Scalar(TScalar::ArrayKey) => add(get_arraykey(), possible_type),
        _ => add(TUnion::from_atomic(key.clone()), possible_type),
    }
}

pub(super) fn scrape_equality_assertions<A>(
    left: &Expression,
    is_identity: bool,
    right: &Expression,
    artifacts: &AnalysisArtifacts,
    assertion_context: AssertionContext<'_, '_, A>,
) -> Vec<WordMap<AssertionSet>>
where
    A: Arena,
{
    if let Some(assertions) =
        scrape_get_class_or_gettype_equality_assertions(left, right, artifacts, assertion_context, false)
    {
        return assertions;
    }

    if let Some(assertions) =
        scrape_class_constant_equality_assertions(left, right, artifacts, assertion_context, false)
    {
        return assertions;
    }

    if let Some(assertions) = scrape_string_length_equality_assertions(left, right, artifacts, assertion_context, false)
    {
        return assertions;
    }

    if let Some(assertions) = scrape_string_function_result_assertions(left, right, artifacts, assertion_context, false)
    {
        return assertions;
    }

    match resolve_count_comparison(left, right, artifacts, assertion_context) {
        (None, Some(number_on_right)) => {
            let mut if_types = WordMap::default();

            if let Some(array_variable_id) = get_first_argument_expression_id(assertion_context, left) {
                if number_on_right == 0 {
                    if_types.insert(array_variable_id, vec![vec![Assertion::EmptyCountable]]);
                } else {
                    if_types.insert(array_variable_id, vec![vec![Assertion::HasExactCount(number_on_right as usize)]]);
                }
            } else if number_on_right != 0
                && let Some(array_variable_id) = get_coalesced_count_argument_id(assertion_context, left)
            {
                if_types.insert(array_variable_id, vec![vec![Assertion::HasExactCount(number_on_right as usize)]]);
            }

            return if if_types.is_empty() { vec![] } else { vec![if_types] };
        }
        (Some(number_on_left), None) => {
            let mut if_types = WordMap::default();

            if let Some(array_variable_id) = get_first_argument_expression_id(assertion_context, right) {
                if number_on_left == 0 {
                    if_types.insert(array_variable_id, vec![vec![Assertion::EmptyCountable]]);
                } else {
                    if_types.insert(array_variable_id, vec![vec![Assertion::HasExactCount(number_on_left as usize)]]);
                }
            } else if number_on_left != 0
                && let Some(array_variable_id) = get_coalesced_count_argument_id(assertion_context, right)
            {
                if_types.insert(array_variable_id, vec![vec![Assertion::HasExactCount(number_on_left as usize)]]);
            }

            return if if_types.is_empty() { vec![] } else { vec![if_types] };
        }
        _ => {
            // Continue to check for other conditions
        }
    }

    if let Some(null_position) = has_null_variable(left, right, artifacts) {
        return get_null_equality_assertions(left, is_identity, right, artifacts, assertion_context, null_position);
    }

    if let Some(true_position) = has_true_variable(left, right, artifacts) {
        return get_true_equality_assertions(left, is_identity, right, artifacts, assertion_context, true_position);
    }

    if let Some(false_position) = has_false_variable(left, right, artifacts) {
        return get_false_equality_assertions(left, is_identity, right, assertion_context, false_position);
    }

    if let Some(empty_array_position) = has_empty_array_variable(left, right) {
        return get_empty_array_equality_assertions(left, is_identity, right, assertion_context, empty_array_position);
    }

    if let Some(enum_case_position) = has_enum_case_comparison(left, right, artifacts) {
        return get_enum_case_equality_assertions(left, right, assertion_context, artifacts, enum_case_position);
    }

    if let Some(typed_value_position) = has_typed_value_comparison(left, right, artifacts, assertion_context) {
        return get_typed_value_equality_assertions(
            left,
            is_identity,
            right,
            artifacts,
            assertion_context,
            typed_value_position,
        );
    }

    if is_identity
        && let (
            Expression::Variable(Variable::Direct(left_variable)),
            Expression::Variable(Variable::Direct(right_variable)),
        ) = (unwrap_expression(left), unwrap_expression(right))
        && let (Some(left_type), Some(right_type)) =
            (artifacts.get_expression_type(&left.span()), artifacts.get_expression_type(&right.span()))
    {
        if left_type == right_type {
            return vec![];
        }

        let (left_overlap, right_overlap) =
            union_comparator::strict_equality_overlap(assertion_context.codebase, left_type, right_type);

        if !left_overlap.is_never() && !right_overlap.is_never() {
            let mut if_types = WordMap::default();

            if left_type != &left_overlap {
                let left_assertions: Vec<Assertion> =
                    left_overlap.types.iter().cloned().map(Assertion::IsIdentical).collect();
                if_types.insert(word(left_variable.name), vec![left_assertions]);
            }

            if right_type != &right_overlap {
                let right_assertions: Vec<Assertion> =
                    right_overlap.types.iter().cloned().map(Assertion::IsIdentical).collect();
                if_types.insert(word(right_variable.name), vec![right_assertions]);
            }

            if !if_types.is_empty() {
                // Keep the comparison itself: its type consequences alone are not equivalent to equality.
                let comparison_id =
                    Word::from(format!("*{}-{}", left.span().start.offset, right.span().end.offset).as_str());
                if_types.insert(comparison_id, vec![vec![Assertion::Truthy]]);
                return vec![if_types];
            }
        }
    }

    vec![]
}

fn scrape_inequality_assertions<A>(
    left: &Expression,
    operator: &BinaryOperator,
    right: &Expression,
    artifacts: &AnalysisArtifacts,
    assertion_context: AssertionContext<'_, '_, A>,
) -> Vec<WordMap<AssertionSet>>
where
    A: Arena,
{
    if let Some(assertions) =
        scrape_get_class_or_gettype_equality_assertions(left, right, artifacts, assertion_context, true)
    {
        return assertions;
    }

    if let Some(assertions) = scrape_class_constant_equality_assertions(left, right, artifacts, assertion_context, true)
    {
        return assertions;
    }

    if let Some(assertions) = scrape_string_length_equality_assertions(left, right, artifacts, assertion_context, true)
    {
        return assertions;
    }

    if let Some(assertions) = scrape_string_function_result_assertions(left, right, artifacts, assertion_context, true)
    {
        return assertions;
    }

    match resolve_count_comparison(left, right, artifacts, assertion_context) {
        (None, Some(number_on_right)) => {
            let mut if_types = WordMap::default();

            if let Some(array_variable_id) = get_first_argument_expression_id(assertion_context, left) {
                if number_on_right == 0 {
                    if_types.insert(array_variable_id, vec![vec![Assertion::NonEmptyCountable(true)]]);
                } else {
                    if_types.insert(
                        array_variable_id,
                        vec![vec![Assertion::DoesNotHaveExactCount(number_on_right as usize)]],
                    );
                }
            } else if number_on_right != 0
                && let Some(array_variable_id) = get_coalesced_count_argument_id(assertion_context, left)
            {
                if_types
                    .insert(array_variable_id, vec![vec![Assertion::DoesNotHaveExactCount(number_on_right as usize)]]);
            }

            return if if_types.is_empty() { vec![] } else { vec![if_types] };
        }
        (Some(number_on_left), None) => {
            let mut if_types = WordMap::default();

            if let Some(array_variable_id) = get_first_argument_expression_id(assertion_context, right) {
                if number_on_left == 0 {
                    if_types.insert(array_variable_id, vec![vec![Assertion::NonEmptyCountable(true)]]);
                } else {
                    if_types.insert(
                        array_variable_id,
                        vec![vec![Assertion::DoesNotHaveExactCount(number_on_left as usize)]],
                    );
                }
            } else if number_on_left != 0
                && let Some(array_variable_id) = get_coalesced_count_argument_id(assertion_context, right)
            {
                if_types
                    .insert(array_variable_id, vec![vec![Assertion::DoesNotHaveExactCount(number_on_left as usize)]]);
            }

            return if if_types.is_empty() { vec![] } else { vec![if_types] };
        }
        _ => {
            // Continue to check for other conditions
        }
    }

    if let Some(null_position) = has_null_variable(left, right, artifacts) {
        return get_null_inequality_assertions(
            left,
            operator.is_identity(),
            right,
            artifacts,
            assertion_context,
            null_position,
        );
    }

    if let Some(false_position) = has_false_variable(left, right, artifacts) {
        return get_false_inquality_assertions(left, right, assertion_context, false_position);
    }

    if let Some(true_position) = has_true_variable(left, right, artifacts) {
        return get_true_inquality_assertions(left, right, assertion_context, true_position);
    }

    if let Some(empty_array_position) = has_empty_array_variable(left, right) {
        return get_empty_array_inequality_assertions(left, operator, right, assertion_context, empty_array_position);
    }

    if let Some(enum_case_position) = has_enum_case_comparison(left, right, artifacts) {
        return get_enum_case_inequality_assertions(left, right, assertion_context, artifacts, enum_case_position);
    }

    if let Some(typed_value_position) = has_typed_value_comparison(left, right, artifacts, assertion_context) {
        return get_typed_value_inequality_assertions(
            left,
            operator,
            right,
            artifacts,
            assertion_context,
            typed_value_position,
        );
    }

    vec![]
}

/// Whether an object of this type can run out of classes to compare its name with. PHPStan never takes a class out of
/// the object where `$a::class === Foo::class` does not hold (IdenticalNarrowingHelper), only out of `$a::class`. Mago
/// has no type for that expression, so the members of a union and the subtypes of a sealed class are taken out of the
/// object, and `match` and `switch` know when they are complete.
fn can_run_out(object: Option<&TUnion>, codebase: &CodebaseMetadata) -> bool {
    object.is_some_and(|object| {
        object.types.iter().filter(|atomic| !atomic.is_null()).count() > 1
            || object.types.iter().any(|atomic| match atomic {
                TAtomic::GenericParameter(parameter) => can_run_out(Some(&parameter.constraint), codebase),
                TAtomic::Object(TObject::Named(named)) => {
                    codebase.get_class_like(named.name.as_bytes()).is_some_and(|metadata| {
                        metadata.permitted_inheritors.is_some()
                            && (!metadata.kind.is_class() || metadata.flags.is_abstract())
                    })
                }
                _ => false,
            })
    })
}

/// Scrapes assertions for comparisons like `$foo::class === Bar::class`.
/// This is treated as equivalent to an `instanceof` check.
fn scrape_class_constant_equality_assertions<A>(
    left: &Expression,
    right: &Expression,
    artifacts: &AnalysisArtifacts,
    assertion_context: AssertionContext<'_, '_, A>,
    negated: bool,
) -> Option<Vec<WordMap<AssertionSet>>>
where
    A: Arena,
{
    let left_class_part = is_class_constant_access(left);
    let right_class_part = is_class_constant_access(right);

    let is_this_class = |part: &Expression| {
        assertion_context.this_class_name.is_some() && matches!(unwrap_expression(part), Expression::Static(_))
    };

    let (variable_expr, class_name_expr) = match (left_class_part, right_class_part) {
        // Case 1: Both sides are `::class` expressions (e.g., `$var::class === Foo::class`)
        (Some(left_part), Some(right_part)) => {
            let left_is_static = is_static_class_reference(left_part) && !is_this_class(left_part);
            let right_is_static = is_static_class_reference(right_part) && !is_this_class(right_part);

            if !left_is_static && right_is_static {
                // $var::class === Foo::class  =>  $var is the variable, Foo::class is the type
                (left_part, right)
            } else if left_is_static && !right_is_static {
                // Foo::class === $var::class  =>  $var is the variable, Foo::class is the type
                (right_part, left)
            } else if is_this_class(right_part) && !is_this_class(left_part) {
                // $var::class === static::class  =>  $var is the variable, static::class is the type
                (left_part, right)
            } else if is_this_class(left_part) && !is_this_class(right_part) {
                (right_part, left)
            } else {
                // Both are dynamic ($a::class === $b::class) or both static (A::class === B::class).
                // Let the standard reconciler handle these comparisons.
                return None;
            }
        }
        // Case 2: Only the left side is `::class`
        (Some(part), None) => (part, right),
        // Case 3: Only the right side is `::class`
        (None, Some(part)) => (part, left),
        // Case 4: Neither side is `::class`
        (None, None) => return None,
    };

    let variable_id = if is_this_class(variable_expr) {
        word("$this")
    } else {
        assertion_context.get_expression_id(variable_expr)?
    };

    let class_name_type = artifacts.get_expression_type(class_name_expr)?;

    let mut assertions = vec![];
    for atomic in class_name_type.types.iter() {
        if let Some(resolved_class) = get_class_name_from_atomic(assertion_context.codebase, atomic) {
            let object_type = resolved_class.get_object_type(assertion_context.codebase);
            let names_final_class = (resolved_class.is_final
                || atomic.get_literal_string_value().is_some_and(|name| {
                    assertion_context.codebase.get_class_like(name).is_some_and(|metadata| {
                        metadata.original_name.as_bytes() == name
                            && (metadata.flags.is_final() || metadata.kind.is_enum())
                    })
                }))
                && can_run_out(artifacts.get_expression_type(variable_expr), assertion_context.codebase);

            assertions.push(if negated {
                if names_final_class {
                    Assertion::IsNotType(object_type)
                } else {
                    Assertion::IsNotIdentical(object_type)
                }
            } else if names_final_class {
                Assertion::IsType(object_type)
            } else {
                Assertion::IsIdentical(object_type)
            });
        }
    }

    if assertions.is_empty() {
        return None;
    }

    let mut if_types = WordMap::default();
    if_types.insert(variable_id, vec![assertions]);
    Some(vec![if_types])
}

/// Scrapes assertions for comparisons like `get_class($var) === Class::class`,
/// `gettype($var) === "string"`, or `$var === Class::class`.
///
/// Treated as equivalent to an `instanceof` check: inside the matching branch,
/// `$var` is narrowed to the class (or scalar type) named on the other side.
fn scrape_get_class_or_gettype_equality_assertions<A>(
    left: &Expression,
    right: &Expression,
    artifacts: &AnalysisArtifacts,
    assertion_context: AssertionContext<'_, '_, A>,
    negated: bool,
) -> Option<Vec<WordMap<AssertionSet>>>
where
    A: Arena,
{
    let (target, compared) = match (
        get_builtin_get_class_or_gettype_call(left, assertion_context.resolved_names, assertion_context.codebase),
        get_builtin_get_class_or_gettype_call(right, assertion_context.resolved_names, assertion_context.codebase),
    ) {
        (Some(target), None) => (Some(target), Some(right)),
        (None, Some(target)) => (Some(target), Some(left)),
        _ => (None, None),
    };

    let Some((kind, argument)) = target else {
        return scrape_class_constant_vs_string_variable(left, right, artifacts, assertion_context, negated);
    };
    let compared = compared?;

    let variable_id = assertion_context.get_expression_id(argument)?;
    let compared_type = artifacts.get_expression_type(compared)?;

    let [atomic] = compared_type.types.as_ref() else {
        return None;
    };

    let get_class_assertion = || {
        let resolved = get_class_name_from_atomic(assertion_context.codebase, atomic)?;
        if resolved.is_invalid() || resolved.is_possibly_invalid() {
            return None;
        }
        let object_type = resolved.get_object_type(assertion_context.codebase);
        let narrows =
            resolved.is_final && can_run_out(artifacts.get_expression_type(argument), assertion_context.codebase);
        Some(if narrows { Assertion::IsType(object_type) } else { Assertion::IsIdentical(object_type) })
    };

    let assertion = match kind {
        BuiltinNarrowingFunction::Class => get_class_assertion()?,
        BuiltinNarrowingFunction::Type => Assertion::IsType(gettype_literal_to_scalar(atomic)?),
        BuiltinNarrowingFunction::DebugType => match get_debug_type_literal_to_type(atomic) {
            Some(debug_type) => Assertion::IsType(debug_type),
            None => get_class_assertion()?,
        },
    };

    let assertion = if negated {
        match assertion {
            Assertion::IsType(t) => Assertion::IsNotType(t),
            Assertion::IsIdentical(t) => Assertion::IsNotIdentical(t),
            other => other,
        }
    } else {
        assertion
    };

    let mut if_types = WordMap::default();
    if_types.insert(variable_id, vec![vec![assertion]]);
    Some(vec![if_types])
}

fn gettype_literal_to_scalar(atomic: &TAtomic) -> Option<TAtomic> {
    let TAtomic::Scalar(TScalar::String(string)) = atomic else {
        return None;
    };
    let value = string.get_known_literal_value()?;
    match value {
        b"string" => Some(TAtomic::Scalar(TScalar::string())),
        b"integer" => Some(TAtomic::Scalar(TScalar::int())),
        b"double" => Some(TAtomic::Scalar(TScalar::float())),
        b"boolean" => Some(TAtomic::Scalar(TScalar::bool())),
        b"object" => Some(TAtomic::Object(TObject::Any)),
        b"NULL" => Some(TAtomic::Null),
        b"array" => Some(get_mixed_keyed_array().get_single_owned()),
        b"resource" => Some(get_open_resource().get_single_owned()),
        b"resource (closed)" => Some(get_closed_resource().get_single_owned()),
        _ => None,
    }
}

fn get_debug_type_literal_to_type(atomic: &TAtomic) -> Option<TAtomic> {
    let TAtomic::Scalar(TScalar::String(string)) = atomic else {
        return None;
    };
    match string.get_known_literal_value()? {
        b"null" => Some(TAtomic::Null),
        b"bool" => Some(TAtomic::Scalar(TScalar::bool())),
        b"int" => Some(TAtomic::Scalar(TScalar::int())),
        b"float" => Some(TAtomic::Scalar(TScalar::float())),
        b"string" => Some(TAtomic::Scalar(TScalar::string())),
        b"array" => Some(get_mixed_keyed_array().get_single_owned()),
        b"resource (closed)" => Some(get_closed_resource().get_single_owned()),
        _ => None,
    }
}

/// Scrapes assertions for comparisons like `$var === Class::class` where `$var` is a
/// string-typed variable, narrowing `$var` to `class-string<Class>`.
fn scrape_class_constant_vs_string_variable<A>(
    left: &Expression,
    right: &Expression,
    artifacts: &AnalysisArtifacts,
    assertion_context: AssertionContext<'_, '_, A>,
    negated: bool,
) -> Option<Vec<WordMap<AssertionSet>>>
where
    A: Arena,
{
    let (class_expr, variable_expr) = match (is_bare_class_constant_access(left), is_bare_class_constant_access(right))
    {
        (Some(class_expr), None) => (class_expr, right),
        (None, Some(class_expr)) => (class_expr, left),
        _ => return None,
    };

    let variable_id = assertion_context.get_expression_id(variable_expr)?;
    let variable_type = artifacts.get_expression_type(variable_expr)?;
    if !matches!(variable_expr, Expression::Variable(Variable::Direct(_)))
        || !variable_type.types.iter().any(|atomic| matches!(atomic, TAtomic::Scalar(TScalar::String(_))))
    {
        return None;
    }

    let class_name = match class_expr {
        Expression::Identifier(name) => assertion_context.resolved_names.get(name),
        _ => return None,
    };

    let class_string = TAtomic::Scalar(TScalar::ClassLikeString(TClassLikeString::literal(word(class_name))));
    let assertion = Assertion::IsType(class_string);
    let assertion = if negated {
        Assertion::IsNotType(match assertion {
            Assertion::IsType(t) => t,
            _ => unreachable!(),
        })
    } else {
        assertion
    };

    let mut if_types = WordMap::default();
    if_types.insert(variable_id, vec![vec![assertion]]);
    Some(vec![if_types])
}

fn is_bare_class_constant_access<'arena>(expression: &'arena Expression<'arena>) -> Option<&'arena Expression<'arena>> {
    if let Expression::Access(Access::ClassConstant(ClassConstantAccess {
        class,
        constant: ClassLikeConstantSelector::Identifier(LocalIdentifier { value, .. }),
        ..
    })) = unwrap_expression(expression)
        && value.eq_ignore_ascii_case(b"class")
    {
        match &**class {
            Expression::Identifier(_) => Some(class),
            _ => None,
        }
    } else {
        None
    }
}

/// Helper to check if an expression is a `::class` constant access.
/// Returns the expression for the class part (e.g., `$foo` in `$foo::class`).
#[inline]
fn is_class_constant_access<'arena>(expr: &'arena Expression<'arena>) -> Option<&'arena Expression<'arena>> {
    if let Expression::Access(Access::ClassConstant(ClassConstantAccess {
        class,
        constant: ClassLikeConstantSelector::Identifier(LocalIdentifier { value, .. }),
        ..
    })) = unwrap_expression(expr)
        && value.eq_ignore_ascii_case(b"class")
    {
        Some(class)
    } else {
        None
    }
}

/// Helper to determine if the class part of a `::class` expression is a static reference.
#[inline]
fn is_static_class_reference(expr: &Expression) -> bool {
    matches!(
        unwrap_expression(expr),
        Expression::Identifier(_) | Expression::Self_(_) | Expression::Static(_) | Expression::Parent(_)
    )
}

pub(crate) fn get_class_type_relations<A>(
    expression: &Expression,
    assertion_context: AssertionContext<'_, '_, A>,
) -> Vec<(Word, Word)>
where
    A: Arena,
{
    let expression = unwrap_expression(expression);
    if let Expression::Binary(binary) = expression {
        if matches!(binary.operator, BinaryOperator::And(_) | BinaryOperator::LowAnd(_)) {
            let mut relations = get_class_type_relations(binary.lhs, assertion_context);
            relations.extend(get_class_type_relations(binary.rhs, assertion_context));

            return relations;
        }

        if matches!(binary.operator, BinaryOperator::Identical(_))
            && let (Some(left), Some(right)) =
                (is_class_constant_access(binary.lhs), is_class_constant_access(binary.rhs))
            && !is_static_class_reference(left)
            && !is_static_class_reference(right)
            && let (Some(left), Some(right)) =
                (assertion_context.get_expression_id(left), assertion_context.get_expression_id(right))
        {
            return vec![(left, right), (right, left)];
        }

        return vec![];
    }

    let Expression::Call(Call::Function(function_call)) = expression else {
        return vec![];
    };
    let Expression::Identifier(identifier) = function_call.function else {
        return vec![];
    };

    let name = identifier.value();
    let resolved_name = assertion_context.resolved_names.get(identifier);
    if !name.eq_ignore_ascii_case(b"is_a")
        && !name.eq_ignore_ascii_case(b"is_subclass_of")
        && !resolved_name.eq_ignore_ascii_case(b"is_a")
        && !resolved_name.eq_ignore_ascii_case(b"is_subclass_of")
    {
        return vec![];
    }

    let Some(source) = function_call
        .argument_list
        .arguments
        .first()
        .filter(|argument| !argument.is_unpacked())
        .map(mago_syntax::cst::Argument::value)
    else {
        return vec![];
    };
    let Some(target) = function_call
        .argument_list
        .arguments
        .get(1)
        .map(mago_syntax::cst::Argument::value)
        .and_then(is_class_constant_access)
    else {
        return vec![];
    };

    let (Some(source), Some(target)) =
        (assertion_context.get_expression_id(source), assertion_context.get_expression_id(target))
    else {
        return vec![];
    };

    vec![(source, target)]
}

fn get_empty_array_equality_assertions<A>(
    left: &Expression,
    is_identity: bool,
    right: &Expression,
    assertion_context: AssertionContext<'_, '_, A>,
    null_position: OtherValuePosition,
) -> Vec<WordMap<AssertionSet>>
where
    A: Arena,
{
    let mut if_types = WordMap::default();
    let base_conditional = match null_position {
        OtherValuePosition::Left => right,
        OtherValuePosition::Right => left,
    };

    let var_name = assertion_context.get_expression_id(base_conditional);

    if let Some(var_name) = var_name {
        if is_identity {
            if_types.insert(
                var_name,
                vec![vec![Assertion::IsIdentical(TAtomic::Array(TArray::Keyed(TKeyedArray::new())))]],
            );
        } else {
            if_types.insert(
                var_name,
                vec![vec![
                    Assertion::IsIdentical(TAtomic::Array(TArray::Keyed(TKeyedArray::new()))),
                    Assertion::IsType(TAtomic::Null),
                    Assertion::IsType(TAtomic::Scalar(TScalar::r#false())),
                ]],
            );
        }
    }

    if if_types.is_empty() { vec![] } else { vec![if_types] }
}

fn get_empty_array_inequality_assertions<A>(
    left: &Expression,
    operator: &BinaryOperator,
    right: &Expression,
    assertion_context: AssertionContext<'_, '_, A>,
    null_position: OtherValuePosition,
) -> Vec<WordMap<AssertionSet>>
where
    A: Arena,
{
    let mut if_types = WordMap::default();
    let base_conditional = match null_position {
        OtherValuePosition::Left => right,
        OtherValuePosition::Right => left,
    };

    let var_name = assertion_context.get_expression_id(base_conditional);

    if let Some(var_name) = var_name {
        if operator.is_identity() {
            if_types.insert(var_name, vec![vec![Assertion::NonEmptyCountable(true)]]);
        } else {
            if_types.insert(
                var_name,
                vec![
                    vec![Assertion::NonEmptyCountable(true)],
                    vec![Assertion::IsNotType(TAtomic::Null)],
                    vec![Assertion::IsNotType(TAtomic::Scalar(TScalar::r#false()))],
                ],
            );
        }
    }

    if if_types.is_empty() { vec![] } else { vec![if_types] }
}

fn get_enum_case_equality_assertions<A>(
    left: &Expression,
    right: &Expression,
    assertion_context: AssertionContext<'_, '_, A>,
    artifacts: &AnalysisArtifacts,
    enum_case_position: OtherValuePosition,
) -> Vec<WordMap<AssertionSet>>
where
    A: Arena,
{
    let (variable_expression, Some(enum_case_type)) = (match enum_case_position {
        OtherValuePosition::Left => (right, artifacts.get_expression_type(left)),
        OtherValuePosition::Right => (left, artifacts.get_expression_type(right)),
    }) else {
        return vec![];
    };

    let mut if_types = WordMap::default();

    let var_name = assertion_context.get_expression_id(variable_expression);

    if let Some(var_name) = var_name {
        if_types.insert(var_name, vec![vec![Assertion::IsType(enum_case_type.get_single().clone())]]);
    }

    vec![if_types]
}

fn get_enum_case_inequality_assertions<A>(
    left: &Expression,
    right: &Expression,
    assertion_context: AssertionContext<'_, '_, A>,
    artifacts: &AnalysisArtifacts,
    enum_case_position: OtherValuePosition,
) -> Vec<WordMap<AssertionSet>>
where
    A: Arena,
{
    let (variable_expression, Some(enum_case_type)) = (match enum_case_position {
        OtherValuePosition::Left => (right, artifacts.get_expression_type(left)),
        OtherValuePosition::Right => (left, artifacts.get_expression_type(right)),
    }) else {
        return vec![];
    };

    let mut if_types = WordMap::default();

    let var_name = assertion_context.get_expression_id(variable_expression);

    if let Some(var_name) = var_name {
        if_types.insert(var_name, vec![vec![Assertion::IsNotType(enum_case_type.get_single().clone())]]);
    }

    vec![if_types]
}

/// Whether `expression` reads a property. A `??` condition on one says only that the property has a value: PHPStan
/// leaves its object nullable, while add_nested_assertions() proves the object from an `isset()` of the property.
fn reads_property(expression: &Expression) -> bool {
    matches!(unwrap_expression(expression), Expression::Access(Access::Property(_) | Access::NullSafeProperty(_)))
}

fn get_null_equality_assertions<A>(
    left: &Expression,
    is_identity: bool,
    right: &Expression,
    artifacts: &AnalysisArtifacts,
    assertion_context: AssertionContext<'_, '_, A>,
    null_position: OtherValuePosition,
) -> Vec<WordMap<AssertionSet>>
where
    A: Arena,
{
    let mut if_types = WordMap::default();
    let base_conditional = match null_position {
        OtherValuePosition::Left => right,
        OtherValuePosition::Right => left,
    };

    let (base_conditional, null_assertion) = if let Expression::Binary(binary) = unwrap_expression(base_conditional)
        && let BinaryOperator::NullCoalesce(_) = binary.operator
        && let Expression::Literal(Literal::Null(_)) = unwrap_expression(binary.rhs)
    {
        let missing =
            if reads_property(binary.lhs) { Assertion::IsType(TAtomic::Null) } else { Assertion::IsNotIsset };
        (binary.lhs, missing)
    } else {
        (base_conditional, Assertion::IsType(TAtomic::Null))
    };

    if let Some(var_name) = assertion_context.get_expression_id(base_conditional) {
        let mut assertions = vec![null_assertion];
        if !is_identity {
            assertions.extend([
                Assertion::IsIdentical(TAtomic::Scalar(TScalar::r#false())),
                Assertion::IsIdentical(TAtomic::Scalar(TScalar::literal_int(0))),
                Assertion::IsIdentical(TAtomic::Scalar(TScalar::literal_float(0.0))),
                Assertion::IsIdentical(EMPTY_STRING_ATOMIC.clone()),
                Assertion::IsIdentical(EMPTY_KEYED_ARRAY_ATOMIC.clone()),
            ]);

            if let Some(existing_type) = artifacts.get_expression_type(base_conditional) {
                assertions.retain(|assertion| {
                    assertion.get_type().is_none_or(|atomic| {
                        existing_type
                            .types
                            .iter()
                            .any(|existing| can_contain_null_equivalent(existing, atomic, assertion_context.codebase))
                    })
                });
            }
        }

        if !assertions.is_empty() {
            if_types.insert(var_name, vec![assertions]);
        }
    }

    vec![if_types]
}

fn can_contain_null_equivalent(existing: &TAtomic, value: &TAtomic, codebase: &CodebaseMetadata) -> bool {
    if let TAtomic::GenericParameter(parameter) = existing {
        return parameter
            .constraint
            .types
            .iter()
            .any(|existing| can_contain_null_equivalent(existing, value, codebase));
    }

    atomic_comparator::is_contained_by(codebase, value, existing, true, &mut ComparisonResult::new())
}

fn get_null_inequality_assertions<A>(
    left: &Expression,
    is_identity: bool,
    right: &Expression,
    artifacts: &AnalysisArtifacts,
    assertion_context: AssertionContext<'_, '_, A>,
    null_position: OtherValuePosition,
) -> Vec<WordMap<AssertionSet>>
where
    A: Arena,
{
    if !is_identity {
        return get_null_equality_assertions(left, false, right, artifacts, assertion_context, null_position)
            .into_iter()
            .map(|assertions| {
                assertions.into_iter().map(|(key, assertions)| (key, negate_assertion_set(assertions))).collect()
            })
            .collect();
    }

    let mut if_types = WordMap::default();
    let base_conditional = match null_position {
        OtherValuePosition::Left => right,
        OtherValuePosition::Right => left,
    };

    if let Expression::Binary(binary) = unwrap_expression(base_conditional)
        && matches!(binary.operator, BinaryOperator::NullCoalesce(_))
        && matches!(unwrap_expression(binary.rhs), Expression::Literal(Literal::Null(_)))
    {
        let coalesce_lhs = binary.lhs;

        if let Some(var_name) = assertion_context.get_expression_id(coalesce_lhs) {
            let present =
                if reads_property(coalesce_lhs) { Assertion::IsNotType(TAtomic::Null) } else { Assertion::IsIsset };
            if_types.insert(var_name, vec![vec![present]]);
        } else if let Expression::ArrayAccess(array_access) = coalesce_lhs
            && let Some(root_array_id) = assertion_context.get_expression_id(array_access.array)
        {
            if_types.insert(root_array_id, vec![vec![Assertion::IsEqualIsset], vec![Assertion::Truthy]]);
        }
    } else {
        let var_name = assertion_context.get_expression_id(base_conditional);

        if let Some(var_name) = var_name {
            if_types.insert(var_name, vec![vec![Assertion::IsNotType(TAtomic::Null)]]);
        }
    }

    if if_types.is_empty() { vec![] } else { vec![if_types] }
}

fn get_false_inquality_assertions<A>(
    left: &Expression,
    right: &Expression,
    assertion_context: AssertionContext<'_, '_, A>,
    false_position: OtherValuePosition,
) -> Vec<WordMap<AssertionSet>>
where
    A: Arena,
{
    let mut if_types = WordMap::default();
    let base_conditional = match false_position {
        OtherValuePosition::Left => right,
        OtherValuePosition::Right => left,
    };

    if let Some(var_name) = false_coalesce_id(base_conditional, &assertion_context) {
        if_types.insert(var_name, vec![vec![Assertion::IsIsset], vec![Assertion::IsNotType(TAtomic::Scalar(TScalar::r#false()))]]);
        return vec![if_types];
    }

    let var_name = assertion_context.get_expression_id(base_conditional);

    if let Some(var_name) = var_name {
        if_types.insert(var_name, vec![vec![Assertion::IsNotType(TAtomic::Scalar(TScalar::r#false()))]]);
    }

    vec![if_types]
}

/// The left side of `$x ?? false`.
fn false_coalesce_id<A>(e: &Expression, assertion_context: &AssertionContext<'_, '_, A>) -> Option<Word>
where
    A: Arena,
{
    let Expression::Binary(binary) = unwrap_expression(e) else { return None };
    if !matches!(binary.operator, BinaryOperator::NullCoalesce(_))
        || !matches!(unwrap_expression(binary.rhs), Expression::Literal(Literal::False(_)))
    {
        return None;
    }
    assertion_context.get_expression_id(binary.lhs)
}

fn get_true_inquality_assertions<A>(
    left: &Expression,
    right: &Expression,
    assertion_context: AssertionContext<'_, '_, A>,
    true_position: OtherValuePosition,
) -> Vec<WordMap<AssertionSet>>
where
    A: Arena,
{
    let mut if_types = WordMap::default();
    let base_conditional = match true_position {
        OtherValuePosition::Left => right,
        OtherValuePosition::Right => left,
    };

    let var_name = assertion_context.get_expression_id(base_conditional);

    if let Some(var_name) = var_name {
        if_types.insert(var_name, vec![vec![Assertion::IsNotType(TAtomic::Scalar(TScalar::r#true()))]]);
    }

    vec![if_types]
}

/// `NAN` fails `<`, `<=`, `>` and `>=`, so a float side bounded by an int literal is not `NAN` either. It goes in
/// its own clause, so the negated branch reads "not below the bound, or `NAN`".
fn add_not_nan_assertions<A>(
    left: &Expression,
    right: &Expression,
    artifacts: &AnalysisArtifacts,
    assertion_context: AssertionContext<'_, '_, A>,
    assertions: &mut [WordMap<AssertionSet>],
) {
    for side in [left, right] {
        if !artifacts.get_expression_type(side).is_some_and(|side_type| {
            side_type
                .types
                .iter()
                .any(|atomic| matches!(atomic, TAtomic::Scalar(TScalar::Float(TFloat::Float | TFloat::Nan))))
        }) {
            continue;
        }

        let Some(id) = assertion_context.get_expression_id(side) else {
            continue;
        };

        for and_clauses in assertions.iter_mut().filter_map(|if_types| if_types.get_mut(&id)) {
            if and_clauses.iter().any(|clause| {
                matches!(
                    clause.as_slice(),
                    [Assertion::IsLessThan(_)
                        | Assertion::IsLessThanOrEqual(_)
                        | Assertion::IsGreaterThan(_)
                        | Assertion::IsGreaterThanOrEqual(_)]
                )
            }) {
                and_clauses.push(vec![Assertion::IsNotType(TAtomic::Scalar(TScalar::Float(TFloat::Nan)))]);
            }
        }
    }
}

/// `count($a)` equal to, or at least, a variable known to be positive makes `$a` non-empty.
/// Literal bounds are handled where the count comparison is resolved.
fn add_count_bound_assertions<A>(
    binary: &Binary,
    artifacts: &AnalysisArtifacts,
    assertion_context: AssertionContext<'_, '_, A>,
    assertions: &mut Vec<WordMap<AssertionSet>>,
) where
    A: Arena,
{
    let (count, bound, count_on_left) = if is_count_or_size_of_call(binary.lhs, artifacts, assertion_context) {
        (binary.lhs, binary.rhs, true)
    } else if is_count_or_size_of_call(binary.rhs, artifacts, assertion_context) {
        (binary.rhs, binary.lhs, false)
    } else {
        return;
    };

    if get_expression_integer_value(artifacts, bound).and_then(|integer| integer.get_literal_value()).is_some() {
        return;
    }

    let Some(minimum) = artifacts
        .get_expression_type(bound)
        .filter(|bound_type| !bound_type.types.is_empty() && bound_type.types.iter().all(TAtomic::is_int))
        .and_then(TUnion::get_minimum_int_value)
    else {
        return;
    };

    let required_minimum = match (&binary.operator, count_on_left) {
        (BinaryOperator::Equal(_) | BinaryOperator::Identical(_), _) => 1,
        (BinaryOperator::GreaterThan(_), true) | (BinaryOperator::LessThan(_), false) => 0,
        (BinaryOperator::GreaterThanOrEqual(_), true) | (BinaryOperator::LessThanOrEqual(_), false) => 1,
        _ => return,
    };

    if minimum < required_minimum {
        return;
    }

    let Some(array_variable_id) = get_first_argument_expression_id(assertion_context, count) else {
        return;
    };

    if assertions.is_empty() {
        assertions.push(WordMap::default());
    }

    for if_types in assertions {
        if_types.entry(array_variable_id).or_default().push(vec![Assertion::NonEmptyCountable(false)]);
    }
}

fn scrape_lesser_than_assertions<A>(
    left: &Expression,
    operator: &BinaryOperator,
    right: &Expression,
    artifacts: &AnalysisArtifacts,
    assertion_context: AssertionContext<'_, '_, A>,
) -> Vec<WordMap<AssertionSet>>
where
    A: Arena,
{
    match resolve_count_comparison(left, right, artifacts, assertion_context) {
        (None, Some(number_on_right)) => {
            let mut if_types = WordMap::default();

            if let Some(array_variable_id) = get_first_argument_expression_id(assertion_context, left) {
                let maximum_count = if matches!(operator, BinaryOperator::LessThan(_)) {
                    number_on_right.saturating_sub(1)
                } else {
                    number_on_right
                };

                match maximum_count.cmp(&0) {
                    Ordering::Less => {
                        // This branch is logically unreachable, e.g. `count($arr) < 0`.
                    }
                    Ordering::Equal => {
                        if_types.insert(array_variable_id, vec![vec![Assertion::EmptyCountable]]);
                    }
                    Ordering::Greater => {
                        if_types.insert(
                            array_variable_id,
                            vec![vec![Assertion::DoesNotHasAtLeastCount((maximum_count as usize).saturating_add(1))]],
                        );
                    }
                }
            }

            return if if_types.is_empty() { vec![] } else { vec![if_types] };
        }
        (Some(number_on_left), None) => {
            let mut if_types = WordMap::default();

            if let Some(array_variable_id) = get_first_argument_expression_id(assertion_context, right) {
                let minimum_count = if matches!(operator, BinaryOperator::LessThan(_)) {
                    number_on_left.saturating_add(1)
                } else {
                    number_on_left
                };

                if minimum_count == 1 {
                    if_types.insert(array_variable_id, vec![vec![Assertion::NonEmptyCountable(true)]]);
                } else if minimum_count > 1 {
                    if_types.insert(array_variable_id, vec![vec![Assertion::HasAtLeastCount(minimum_count as usize)]]);
                }
            }

            return if if_types.is_empty() { vec![] } else { vec![if_types] };
        }
        _ => {
            // Not a count comparison, so we proceed to the main logic.
        }
    }

    let or_equal = matches!(operator, BinaryOperator::LessThanOrEqual(_));
    let (left_integer, right_integer) =
        get_comparison_literal_operand(artifacts, left, right, false, or_equal, assertion_context);

    if left_integer.is_none() && right_integer.is_none() {
        return vec![];
    }

    let mut if_types: WordMap<AssertionSet> = WordMap::default();

    if let Some(right_value) = right_integer.as_ref().and_then(TInteger::get_literal_value) {
        let bound = if matches!(operator, BinaryOperator::LessThanOrEqual(_)) {
            right_value.saturating_add(1)
        } else {
            right_value
        };
        let assertion = Assertion::StringLengthLessThan(bound);

        if let Some(argument_id) = get_strlen_argument_expression_id(assertion_context, left, &assertion) {
            if_types.insert(argument_id, vec![vec![assertion]]);
        }
    }

    if let Some(left_value) = left_integer.as_ref().and_then(TInteger::get_literal_value) {
        let bound = if matches!(operator, BinaryOperator::LessThanOrEqual(_)) {
            left_value
        } else {
            left_value.saturating_add(1)
        };
        let assertion = Assertion::StringLengthGreaterThanOrEqual(bound);

        if let Some(argument_id) = get_strlen_argument_expression_id(assertion_context, right, &assertion) {
            if_types.insert(argument_id, vec![vec![assertion]]);
        }
    }

    let left_id = assertion_context.get_expression_id(left);

    let right_id = assertion_context.get_expression_id(right);

    if let (Some(left_var_id), Some(right_var_id)) = (left_id, right_id)
        && !left_integer.as_ref().is_some_and(TInteger::is_literal)
        && !right_integer.as_ref().is_some_and(TInteger::is_literal)
    {
        let relation = if matches!(operator, BinaryOperator::LessThanOrEqual(_)) {
            Assertion::IsLessThanOrEqualVariable(right_var_id)
        } else {
            Assertion::IsLessThanVariable(right_var_id)
        };

        if_types.entry(left_var_id).or_default().push(vec![relation]);
    }

    // Generate assertions for the left variable based on the right variable's type.
    // For an expression `$a < $b`, this asserts `$a` is less than the upper bound of `$b`.
    // A non-literal bound is only a one-way implication: the assertion narrows
    // the true branch but must not narrow the negated branch.
    if let (Some(left_var_id), Some(right_int)) = (left_id, &right_integer) {
        let assertion_result = if matches!(operator, BinaryOperator::LessThanOrEqual(_)) {
            match *right_int {
                TInteger::Literal(count) => Some((Assertion::IsLessThanOrEqual(count), count)),
                TInteger::To(upper_bound) => Some((Assertion::IsLessThanOrEqualFromBound(upper_bound), upper_bound)),
                TInteger::Range(_, upper_bound) => {
                    Some((Assertion::IsLessThanOrEqualFromBound(upper_bound), upper_bound))
                }
                _ => None,
            }
        } else {
            match *right_int {
                TInteger::Literal(count) => Some((Assertion::IsLessThan(count), count)),
                TInteger::To(upper_bound) => Some((Assertion::IsLessThanFromBound(upper_bound), upper_bound)),
                TInteger::Range(_, upper_bound) => Some((Assertion::IsLessThanFromBound(upper_bound), upper_bound)),
                // Below an int is below `PHP_INT_MAX`, so `$a + 1` cannot overflow.
                _ if assertion_context.strict_arithmetic && right_int.get_maximum_value().is_none() => {
                    Some((Assertion::IsLessThanFromBound(i64::MAX), i64::MAX))
                }
                _ => None,
            }
        };

        if let Some((assertion, bound)) = assertion_result {
            let mut is_redundant = false;
            if !is_int_range_bound(&assertion)
                && !right_int.is_literal()
                && let Some(left_int) = &left_integer
                && let Some(max_val) = left_int.get_maximum_value()
            {
                is_redundant = if matches!(operator, BinaryOperator::LessThanOrEqual(_)) {
                    max_val <= bound
                } else {
                    max_val < bound
                };
            }

            if !is_redundant {
                if_types.entry(left_var_id).or_default().push(vec![assertion]);
            }
        }
    }

    // Generate assertions for the right variable based on the left variable's type.
    // For an expression `$a < $b`, this asserts `$b` is greater than the lower bound of `$a`.
    // As above, a non-literal bound only narrows the true branch.
    if let (Some(right_var_id), Some(left_int)) = (right_id, &left_integer) {
        let assertion_result = if matches!(operator, BinaryOperator::LessThanOrEqual(_)) {
            match *left_int {
                TInteger::Literal(count) => Some((Assertion::IsGreaterThanOrEqual(count), count)),
                TInteger::From(lower_bound) | TInteger::Range(lower_bound, _) => {
                    Some((Assertion::IsGreaterThanOrEqualFromBound(lower_bound), lower_bound))
                }
                _ => None,
            }
        } else {
            match *left_int {
                TInteger::Literal(count) => Some((Assertion::IsGreaterThan(count), count)),
                TInteger::From(lower_bound) | TInteger::Range(lower_bound, _) => {
                    Some((Assertion::IsGreaterThanFromBound(lower_bound), lower_bound))
                }
                _ if assertion_context.strict_arithmetic && left_int.get_minimum_value().is_none() => {
                    Some((Assertion::IsGreaterThanFromBound(i64::MIN), i64::MIN))
                }
                _ => None,
            }
        };

        if let Some((assertion, bound)) = assertion_result {
            let mut is_redundant = false;
            if !is_int_range_bound(&assertion)
                && !left_int.is_literal()
                && let Some(right_int) = &right_integer
                && let Some(min_val) = right_int.get_minimum_value()
            {
                is_redundant = if matches!(operator, BinaryOperator::LessThanOrEqual(_)) {
                    min_val >= bound
                } else {
                    min_val > bound
                };
            }

            if !is_redundant {
                if_types.entry(right_var_id).or_default().push(vec![assertion]);
            }
        }
    }

    if if_types.is_empty() { vec![] } else { vec![if_types] }
}

fn scrape_greater_than_assertions<A>(
    left: &Expression,
    operator: &BinaryOperator,
    right: &Expression,
    artifacts: &AnalysisArtifacts,
    assertion_context: AssertionContext<'_, '_, A>,
) -> Vec<WordMap<AssertionSet>>
where
    A: Arena,
{
    match resolve_count_comparison(left, right, artifacts, assertion_context) {
        (None, Some(number_on_right)) => {
            let mut if_types = WordMap::default();

            if let Some(array_variable_id) = get_first_argument_expression_id(assertion_context, left) {
                let minimum_count = if matches!(operator, BinaryOperator::GreaterThan(_)) {
                    number_on_right.saturating_add(1)
                } else {
                    number_on_right
                };

                if minimum_count == 1 {
                    if_types.insert(array_variable_id, vec![vec![Assertion::NonEmptyCountable(true)]]);
                } else if minimum_count > 1 {
                    if_types.insert(array_variable_id, vec![vec![Assertion::HasAtLeastCount(minimum_count as usize)]]);
                }
            }

            return if if_types.is_empty() { vec![] } else { vec![if_types] };
        }
        (Some(number_on_left), None) => {
            let mut if_types = WordMap::default();

            if let Some(array_variable_id) = get_first_argument_expression_id(assertion_context, right) {
                let maximum_count = if matches!(operator, BinaryOperator::GreaterThan(_)) {
                    number_on_left.saturating_sub(1)
                } else {
                    number_on_left
                };

                match maximum_count.cmp(&0) {
                    Ordering::Less => {
                        // This branch is logically unreachable, e.g. `-1 > count($arr)`.
                    }
                    Ordering::Equal => {
                        if_types.insert(array_variable_id, vec![vec![Assertion::EmptyCountable]]);
                    }
                    Ordering::Greater => {
                        if_types.insert(
                            array_variable_id,
                            vec![vec![Assertion::DoesNotHasAtLeastCount((maximum_count as usize).saturating_add(1))]],
                        );
                    }
                }
            }

            return if if_types.is_empty() { vec![] } else { vec![if_types] };
        }
        _ => {
            // Not a count comparison, so we proceed to the main logic.
        }
    }

    let or_equal = matches!(operator, BinaryOperator::GreaterThanOrEqual(_));
    let (left_integer, right_integer) =
        get_comparison_literal_operand(artifacts, left, right, true, or_equal, assertion_context);

    if left_integer.is_none() && right_integer.is_none() {
        return vec![];
    }

    let mut if_types: WordMap<AssertionSet> = WordMap::default();

    if let Some(right_value) = right_integer.as_ref().and_then(TInteger::get_literal_value) {
        let bound = if matches!(operator, BinaryOperator::GreaterThanOrEqual(_)) {
            right_value
        } else {
            right_value.saturating_add(1)
        };
        let assertion = Assertion::StringLengthGreaterThanOrEqual(bound);

        if let Some(argument_id) = get_strlen_argument_expression_id(assertion_context, left, &assertion) {
            if_types.insert(argument_id, vec![vec![assertion]]);
        }
    }

    if let Some(left_value) = left_integer.as_ref().and_then(TInteger::get_literal_value) {
        let bound = if matches!(operator, BinaryOperator::GreaterThanOrEqual(_)) {
            left_value.saturating_add(1)
        } else {
            left_value
        };
        let assertion = Assertion::StringLengthLessThan(bound);

        if let Some(argument_id) = get_strlen_argument_expression_id(assertion_context, right, &assertion) {
            if_types.insert(argument_id, vec![vec![assertion]]);
        }
    }

    let left_id = assertion_context.get_expression_id(left);
    let right_id = assertion_context.get_expression_id(right);

    if let (Some(left_var_id), Some(right_var_id)) = (left_id, right_id)
        && !left_integer.as_ref().is_some_and(TInteger::is_literal)
        && !right_integer.as_ref().is_some_and(TInteger::is_literal)
    {
        let relation = if matches!(operator, BinaryOperator::GreaterThanOrEqual(_)) {
            Assertion::IsGreaterThanOrEqualVariable(right_var_id)
        } else {
            Assertion::IsGreaterThanVariable(right_var_id)
        };

        if_types.entry(left_var_id).or_default().push(vec![relation]);
    }

    // Generate assertions for the left variable based on the right variable's type.
    // For an expression `$a > $b`, this asserts `$a` is greater than the lower bound of `$b`.
    // A non-literal bound is only a one-way implication: the assertion narrows
    // the true branch but must not narrow the negated branch.
    if let Some(right_int) = &right_integer
        && let Some(left_var_id) = assertion_context.get_expression_id(left)
    {
        let assertion_result = if matches!(operator, BinaryOperator::GreaterThanOrEqual(_)) {
            match *right_int {
                TInteger::Literal(count) => Some((Assertion::IsGreaterThanOrEqual(count), count)),
                TInteger::From(lower_bound) => {
                    Some((Assertion::IsGreaterThanOrEqualFromBound(lower_bound), lower_bound))
                }
                TInteger::Range(lower_bound, _) => {
                    Some((Assertion::IsGreaterThanOrEqualFromBound(lower_bound), lower_bound))
                }
                _ => None,
            }
        } else {
            match *right_int {
                TInteger::Literal(count) => Some((Assertion::IsGreaterThan(count), count)),
                TInteger::From(lower_bound) => Some((Assertion::IsGreaterThanFromBound(lower_bound), lower_bound)),
                TInteger::Range(lower_bound, _) => Some((Assertion::IsGreaterThanFromBound(lower_bound), lower_bound)),
                // Above an int is above `PHP_INT_MIN`, so `$a - 1` cannot overflow.
                _ if assertion_context.strict_arithmetic && right_int.get_minimum_value().is_none() => {
                    Some((Assertion::IsGreaterThanFromBound(i64::MIN), i64::MIN))
                }
                _ => None,
            }
        };

        if let Some((assertion, bound)) = assertion_result {
            let mut is_redundant = false;
            if !is_int_range_bound(&assertion)
                && !right_int.is_literal()
                && let Some(left_int) = &left_integer
                && let Some(min_val) = left_int.get_minimum_value()
            {
                is_redundant = if matches!(operator, BinaryOperator::GreaterThanOrEqual(_)) {
                    min_val >= bound
                } else {
                    min_val > bound
                };
            }

            if !is_redundant {
                if_types.entry(left_var_id).or_default().push(vec![assertion]);
            }
        }
    }

    // Generate assertions for the right variable based on the left variable's type.
    // For an expression `$a > $b`, this asserts `$b` is less than the upper bound of `$a`.
    // As above, range-derived facts must not be treated as the negation of the
    // full comparison in the false branch.
    if let Some(left_int) = &left_integer
        && let Some(right_var_id) = assertion_context.get_expression_id(right)
    {
        let assertion_result = if matches!(operator, BinaryOperator::GreaterThanOrEqual(_)) {
            match *left_int {
                TInteger::Literal(count) => Some((Assertion::IsLessThanOrEqual(count), count)),
                TInteger::To(upper_bound) => Some((Assertion::IsLessThanOrEqualFromBound(upper_bound), upper_bound)),
                TInteger::Range(_, upper_bound) => {
                    Some((Assertion::IsLessThanOrEqualFromBound(upper_bound), upper_bound))
                }
                _ => None,
            }
        } else {
            match *left_int {
                TInteger::Literal(count) => Some((Assertion::IsLessThan(count), count)),
                TInteger::To(upper_bound) => Some((Assertion::IsLessThanFromBound(upper_bound), upper_bound)),
                TInteger::Range(_, upper_bound) => Some((Assertion::IsLessThanFromBound(upper_bound), upper_bound)),
                _ if assertion_context.strict_arithmetic && left_int.get_maximum_value().is_none() => {
                    Some((Assertion::IsLessThanFromBound(i64::MAX), i64::MAX))
                }
                _ => None,
            }
        };

        if let Some((assertion, bound)) = assertion_result {
            let mut is_redundant = false;
            if !is_int_range_bound(&assertion)
                && !left_int.is_literal()
                && let Some(right_int) = &right_integer
                && let Some(max_val) = right_int.get_maximum_value()
            {
                is_redundant = if matches!(operator, BinaryOperator::GreaterThanOrEqual(_)) {
                    max_val <= bound
                } else {
                    max_val < bound
                };
            }

            if !is_redundant {
                if_types.entry(right_var_id).or_default().push(vec![assertion]);
            }
        }
    }

    if if_types.is_empty() { vec![] } else { vec![if_types] }
}

fn scrape_instanceof_assertions<A>(
    left: &Expression,
    right: &Expression,
    artifacts: &AnalysisArtifacts,
    context: AssertionContext<'_, '_, A>,
) -> Vec<WordMap<AssertionSet>>
where
    A: Arena,
{
    let mut if_types = WordMap::default();

    let left = unwrap_expression(left);
    let assertion_target = match left {
        Expression::Binary(binary)
            if matches!(binary.operator, BinaryOperator::NullCoalesce(_))
                && matches!(unwrap_expression(binary.rhs), Expression::Literal(Literal::Null(_))) =>
        {
            binary.lhs
        }
        _ => left,
    };

    let variable_id =
        get_expression_id(assertion_target, context.this_class_name, context.resolved_names, Some(context.codebase))
            .map(|id| get_non_nullsafe_expression_id(id).unwrap_or(id));

    if let Some(counter_variable_id) = variable_id {
        match right {
            Expression::Identifier(identifier) => {
                let resolved_name = context.resolved_names.get(identifier);

                if_types.insert(
                    counter_variable_id,
                    vec![vec![Assertion::IsType(TAtomic::Object(TObject::Named(TNamedObject::new(word(
                        resolved_name,
                    )))))]],
                );
            }
            Expression::Self_(_) => {
                if let Some(self_class) = context.this_class_name {
                    if_types.insert(
                        counter_variable_id,
                        vec![vec![Assertion::IsType(TAtomic::Object(TObject::Named(TNamedObject::new(
                            context
                                .codebase
                                .get_class_like(self_class.as_bytes())
                                .map_or(self_class, |class| class.original_name),
                        ))))]],
                    );
                }
            }
            Expression::Static(_) => {
                if let Some(self_class) = context.this_class_name {
                    let mut static_object = TNamedObject::new(self_class);
                    static_object.is_static = true;
                    if_types.insert(
                        counter_variable_id,
                        vec![vec![Assertion::IsIdentical(TAtomic::Object(TObject::Named(static_object)))]],
                    );
                }
            }
            Expression::Parent(_) => {
                if let Some(self_class) = context.this_class_name
                    && let Some(self_meta) = context.codebase.get_class_like(self_class.as_bytes())
                    && let Some(parent_id_ref) = self_meta.direct_parent_class.as_ref()
                {
                    if_types.insert(
                        counter_variable_id,
                        vec![vec![Assertion::IsType(TAtomic::Object(TObject::Named(TNamedObject::new(
                            context
                                .codebase
                                .get_class_like(parent_id_ref.as_bytes())
                                .map_or(*parent_id_ref, |class| class.original_name),
                        ))))]],
                    );
                }
            }
            expression => {
                if let Some(expression_type) = artifacts.get_expression_type(expression) {
                    let mut assertions = vec![];
                    let names_one_class = expression_type.types.len() == 1;
                    for atomic in expression_type.types.as_ref() {
                        let Some(name) = get_class_name_from_atomic(context.codebase, atomic) else {
                            continue;
                        };

                        let mut object_type = name.get_object_type(context.codebase);
                        if let (TAtomic::Object(TObject::Named(source)), TAtomic::Object(TObject::Named(target))) =
                            (atomic, &mut object_type)
                            && source.is_static
                        {
                            target.is_static = true;
                        }

                        // The class is only known exactly for a literal class string or a final
                        // class. Otherwise, the rhs may name a subclass, so a failed check says
                        // nothing about the lhs: use an identity assertion, whose negation does
                        // not remove the type.
                        if names_one_class
                            && name.fqcn.is_some()
                            && (name.is_from_literal_class_string() || name.is_final)
                        {
                            assertions.push(Assertion::IsType(object_type));
                        } else {
                            assertions.push(Assertion::IsIdentical(object_type));
                        }
                    }

                    // If we failed to resolve the class-name on the rhs of
                    // `instanceof`, assert that the lhs is a generic `object`.
                    if assertions.is_empty() && !expression_type.is_objecty() {
                        assertions.push(Assertion::IsIdentical(TAtomic::Object(TObject::Any)));
                    }

                    if !assertions.is_empty() {
                        if_types.insert(counter_variable_id, vec![assertions]);
                    }
                }
            }
        }
    }

    if if_types.is_empty() { vec![] } else { vec![if_types] }
}

/// Checks if a binary operation is a comparison between a `count()` or `sizeof()`
/// call and an integer literal. It looks for `<`, `<=`, `>`, and `>=` operators.
///
/// # Returns
///
/// A tuple `(Option<i64>, Option<i64>)`.
///
/// If the `count()` call is on the left, it returns `(None, Some(right_value))`.
/// If the `count()` call is on the right, it returns `(Some(left_value), None)`.
///
/// If the expression is not a size comparison, or the other operand is not an
/// integer literal, it returns `(None, None)`. The returned tuple will never
/// contain a value for both the left and right sides.
fn resolve_count_comparison<A>(
    left: &Expression,
    right: &Expression,
    artifacts: &AnalysisArtifacts,
    assertion_context: AssertionContext<'_, '_, A>,
) -> (Option<i64>, Option<i64>)
where
    A: Arena,
{
    if is_count_or_size_of_call(left, artifacts, assertion_context) {
        (None, get_expression_integer_value(artifacts, right).and_then(|integer| integer.get_literal_value()))
    } else if is_count_or_size_of_call(right, artifacts, assertion_context) {
        (get_expression_integer_value(artifacts, left).and_then(|integer| integer.get_literal_value()), None)
    } else {
        (None, None)
    }
}

/// The ints compared on each side. Under `strict_arithmetic` a plain `int` is kept too, since it is still below
/// `PHP_INT_MAX` and above `PHP_INT_MIN`.
fn get_comparison_literal_operand<A>(
    artifacts: &AnalysisArtifacts,
    left: &Expression,
    right: &Expression,
    left_is_greater: bool,
    or_equal: bool,
    assertion_context: AssertionContext<'_, '_, A>,
) -> (Option<TInteger>, Option<TInteger>) {
    let operand = |expression: &Expression, variable: &Expression, variable_is_greater: bool| {
        let integer = artifacts.get_expression_type(expression).and_then(|union| {
            union.get_single_int().or_else(|| {
                union
                    .types
                    .iter()
                    .all(TAtomic::is_int)
                    .then(|| TInteger::from_bounds(union.get_minimum_int_value(), union.get_maximum_int_value()))
            })
        });

        get_literal_integer_value(expression)
            .or(match integer {
                Some(TInteger::Unspecified) => assertion_context.strict_arithmetic.then_some(TInteger::Unspecified),
                integer => integer,
            })
            .or_else(|| {
                get_float_bound(
                    artifacts,
                    expression,
                    variable,
                    variable_is_greater != or_equal,
                )
            })
    };

    (operand(left, right, !left_is_greater), operand(right, left, left_is_greater))
}

/// The int bound a finite float literal sets: `$n > 0.5` and `$n <= 0.5` hold for an int exactly when they hold for
/// `floor(0.5)`, `$n >= 0.5` and `$n < 0.5` for `ceil(0.5)`.
///
/// A fractional bound is left out when the compared value holds a float literal, which it would misjudge, and
/// between -1 and 0, where `null < -0.5` holds but `null < 0` does not.
fn get_float_bound(
    artifacts: &AnalysisArtifacts,
    expression: &Expression,
    variable: &Expression,
    round_down: bool,
) -> Option<TInteger> {
    let value = match unwrap_expression(expression) {
        Expression::Literal(Literal::Float(float)) => *float.value,
        Expression::UnaryPrefix(UnaryPrefix { operator: UnaryPrefixOperator::Negation(_), operand }) => {
            let Expression::Literal(Literal::Float(float)) = unwrap_expression(operand) else {
                return None;
            };

            -*float.value
        }
        _ => match artifacts.get_expression_type(expression)?.types.as_ref() {
            [TAtomic::Scalar(TScalar::Float(TFloat::Literal(value)))] => **value,
            _ => return None,
        },
    };

    if !value.is_finite() {
        return None;
    }

    let bound = if round_down { value.floor() } else { value.ceil() };
    if bound != value
        && ((-1.0 < value && value < 0.0)
            || artifacts.get_expression_type(variable).is_none_or(|variable_type| {
                variable_type
                    .types
                    .iter()
                    .any(|atomic| matches!(atomic, TAtomic::Scalar(TScalar::Float(TFloat::Literal(_)))))
            }))
    {
        return None;
    }

    let two_pow_63 = 2f64.powi(63);
    (-two_pow_63..two_pow_63).contains(&bound).then_some(TInteger::Literal(bound as i64))
}

fn get_expression_integer_value(artifacts: &AnalysisArtifacts, expression: &Expression) -> Option<TInteger> {
    artifacts
        .get_expression_type(expression)
        .and_then(TUnion::get_single_int)
        .filter(|integer| !integer.is_unspecified())
        .or_else(|| get_literal_integer_value(expression))
}

fn get_literal_integer_value(expression: &Expression) -> Option<TInteger> {
    match expression {
        Expression::Literal(Literal::Integer(lit)) => lit.value.map(|v| TInteger::Literal(v as i64)),
        Expression::UnaryPrefix(UnaryPrefix { operator: UnaryPrefixOperator::Negation(_), operand }) => {
            if let Expression::Literal(Literal::Integer(lit)) = operand {
                lit.value.map(|v| TInteger::Literal(-(v as i64)))
            } else {
                None
            }
        }
        _ => None,
    }
}

pub(crate) fn get_isset_expression_id<A>(
    expression: &Expression,
    artifacts: &AnalysisArtifacts,
    assertion_context: AssertionContext<'_, '_, A>,
) -> Option<Word> {
    let Expression::ArrayAccess(access) = unwrap_expression(expression) else {
        return assertion_context.get_expression_id(expression);
    };

    let array_id = get_isset_expression_id(access.array, artifacts, assertion_context)?;
    let index_id = if let Some(key) = get_literal_array_key(access.index, artifacts) {
        get_array_key_id(key)
    } else if expression_has_observable_side_effect(access.index) {
        return None;
    } else {
        get_index_id(
            access.index,
            assertion_context.this_class_name,
            assertion_context.resolved_names,
            Some(assertion_context.codebase),
        )?
    };

    Some(concat_word!(array_id.as_bytes(), b"[", index_id.as_bytes(), b"]"))
}

pub(crate) fn get_isset_array_id<A>(
    expression: &Expression,
    artifacts: &AnalysisArtifacts,
    assertion_context: AssertionContext<'_, '_, A>,
) -> Option<Word> {
    let Expression::ArrayAccess(access) = unwrap_expression(expression) else {
        return None;
    };

    get_isset_expression_id(access.array, artifacts, assertion_context)
        .or_else(|| get_isset_array_id(access.array, artifacts, assertion_context))
}

fn get_expression_array_key(artifacts: &AnalysisArtifacts, expression: &Expression) -> Option<ArrayKey> {
    artifacts.get_expression_type(expression).and_then(mago_codex::ttype::union::TUnion::get_single_array_key)
}

fn is_count_or_size_of_call<A>(
    expression: &Expression,
    artifacts: &AnalysisArtifacts,
    assertion_context: AssertionContext<'_, '_, A>,
) -> bool
where
    A: Arena,
{
    const COUNT_FUNCTIONS: &[&[u8]] = &[b"count", b"sizeof"];

    let Expression::Call(Call::Function(FunctionCall { argument_list, .. })) = expression else {
        return false;
    };

    if argument_list
        .arguments
        .first()
        .and_then(|argument| artifacts.get_expression_type(argument.value()))
        .is_some_and(|argument_type| argument_type.has_object_type() && !argument_type.has_array())
    {
        return false;
    }

    if argument_list.arguments.len() == 2
        && let Some(mode) = argument_list.arguments.get(1)
        && !mode.is_unpacked()
        && is_count_normal(mode.value())
    {
        return is_function_call_with_arguments_to_one_of(expression, assertion_context, COUNT_FUNCTIONS, 2);
    }

    is_function_call_to_one_of(expression, assertion_context, COUNT_FUNCTIONS)
}

fn is_count_normal(mode: &Expression) -> bool {
    match unwrap_expression(mode) {
        Expression::ConstantAccess(constant) => {
            let name = constant.name.value();
            name.strip_prefix(b"\\").unwrap_or(name) == b"COUNT_NORMAL"
        }
        Expression::Literal(Literal::Integer(integer)) => integer.value == Some(0),
        _ => false,
    }
}

fn get_strlen_argument_expression_id<A>(
    assertion_context: AssertionContext<'_, '_, A>,
    expression: &Expression,
    assertion: &Assertion,
) -> Option<Word>
where
    A: Arena,
{
    let counts_bytes = is_function_call_to(expression, assertion_context, b"strlen");
    let counts_characters = !counts_bytes
        && is_function_call_to(expression, assertion_context, b"mb_strlen")
        && matches!(assertion, Assertion::StringLengthLessThan(1) | Assertion::StringLengthGreaterThanOrEqual(1));

    if !counts_bytes && !counts_characters {
        return None;
    }

    get_first_argument_expression_id(assertion_context, expression)
}

fn scrape_string_length_equality_assertions<A>(
    left: &Expression,
    right: &Expression,
    artifacts: &AnalysisArtifacts,
    assertion_context: AssertionContext<'_, '_, A>,
    negated: bool,
) -> Option<Vec<WordMap<AssertionSet>>>
where
    A: Arena,
{
    let literal = |expression: &Expression| {
        artifacts
            .get_expression_type(expression)
            .and_then(|expression_type| expression_type.get_single_literal_int_value())
    };

    let (call, length) = match (literal(left), literal(right)) {
        (None, Some(length)) => (left, length),
        (Some(length), None) => (right, length),
        _ => return None,
    };

    let argument_id =
        get_strlen_argument_expression_id(assertion_context, call, &Assertion::StringLengthGreaterThanOrEqual(1))?;
    let lower = if is_function_call_to(call, assertion_context, b"strlen") { length } else { length.min(1) };
    let upper = length.saturating_add(1);
    let assertions = match (length, negated) {
        (0, false) => vec![vec![Assertion::StringLengthLessThan(1)]],
        (0, true) => vec![vec![Assertion::StringLengthGreaterThanOrEqual(1)]],
        (1.., false) => {
            vec![vec![Assertion::StringLengthGreaterThanOrEqual(lower)], vec![Assertion::StringLengthLessThan(upper)]]
        }
        (1.., true) => {
            vec![vec![Assertion::StringLengthLessThan(lower), Assertion::StringLengthGreaterThanOrEqual(upper)]]
        }
        _ => return None,
    };

    let mut if_types = WordMap::default();
    if_types.insert(argument_id, assertions);

    Some(vec![if_types])
}

fn scrape_string_function_result_assertions<A>(
    left: &Expression,
    right: &Expression,
    artifacts: &AnalysisArtifacts,
    assertion_context: AssertionContext<'_, '_, A>,
    negated: bool,
) -> Option<Vec<WordMap<AssertionSet>>>
where
    A: Arena,
{
    let literal = |expression: &Expression| {
        artifacts
            .get_expression_type(expression)
            .and_then(|expression_type| expression_type.get_single_literal_string_value())
    };

    let (call, value) = match (literal(left), literal(right)) {
        (None, Some(value)) => (left, value),
        (Some(value), None) => (right, value),
        _ => return None,
    };

    // PHPStan narrows the argument of `trim()` compared with `''`, not of a case function (`strtolower($s) === ''`
    // leaves `$s` a `string`), so upstream's case functions are left out.
    if !is_function_call_with_arguments_to_one_of(call, assertion_context, &[b"trim", b"ltrim", b"rtrim"], 1)
        && !is_function_call_with_arguments_to_one_of(call, assertion_context, &[b"trim", b"ltrim", b"rtrim"], 2)
    {
        return None;
    }

    let subject_id = get_first_argument_expression_id(assertion_context, call)?;
    let non_empty = TAtomic::Scalar(TScalar::String(TString::non_empty()));
    let assertion = match (value.is_empty(), negated) {
        (true, false) => Assertion::IsNotIdentical(non_empty),
        (true, true) => Assertion::IsIdentical(non_empty),
        _ => return None,
    };

    let mut if_types = WordMap::default();
    if_types.insert(subject_id, vec![vec![assertion]]);

    Some(vec![if_types])
}

fn is_function_call_to<A>(
    expression: &Expression,
    assertion_context: AssertionContext<'_, '_, A>,
    function_name: &[u8],
) -> bool
where
    A: Arena,
{
    is_function_call_to_one_of(expression, assertion_context, &[function_name])
}

#[inline]
fn is_function_call_to_one_of<A>(
    expression: &Expression,
    assertion_context: AssertionContext<'_, '_, A>,
    functions: &[&[u8]],
) -> bool
where
    A: Arena,
{
    is_function_call_with_arguments_to_one_of(expression, assertion_context, functions, 1)
}

#[inline]
fn is_function_call_with_arguments_to_one_of<A>(
    expression: &Expression,
    assertion_context: AssertionContext<'_, '_, A>,
    functions: &[&[u8]],
    argument_count: usize,
) -> bool
where
    A: Arena,
{
    let Expression::Call(Call::Function(FunctionCall { function, argument_list })) = expression else {
        return false;
    };

    if argument_list.arguments.len() != argument_count {
        return false;
    }

    let Expression::Identifier(function_identifier) = function else {
        return false;
    };

    let resolved_function_name = assertion_context.resolved_names.get(function_identifier);

    functions.iter().any(|name| resolved_function_name.eq_ignore_ascii_case(name))
        || (!assertion_context.codebase.function_exists(resolved_function_name)
            && functions.iter().any(|name| function_identifier.value().eq_ignore_ascii_case(name)))
}

fn get_true_equality_assertions<A>(
    left: &Expression,
    is_identity: bool,
    right: &Expression,
    artifacts: &AnalysisArtifacts,
    assertion_context: AssertionContext<'_, '_, A>,
    true_position: OtherValuePosition,
) -> Vec<WordMap<AssertionSet>>
where
    A: Arena,
{
    let mut if_types = WordMap::default();
    let base_conditional = match true_position {
        OtherValuePosition::Left => right,
        OtherValuePosition::Right => left,
    };

    let var_name = assertion_context.get_expression_id(base_conditional);

    if let Some(var_name) = var_name {
        if is_identity {
            if_types.insert(var_name, vec![vec![Assertion::IsType(TAtomic::Scalar(TScalar::r#true()))]]);
        } else {
            if_types.insert(var_name, vec![vec![Assertion::Truthy]]);
        }

        vec![if_types]
    } else {
        // If we can't get an expression ID, we can still assert that the expression is truthy.
        scrape_assertions(base_conditional, artifacts, assertion_context)
    }
}

pub fn has_typed_value_comparison<A>(
    left: &Expression,
    right: &Expression,
    artifacts: &AnalysisArtifacts,
    assertion_context: AssertionContext<'_, '_, A>,
) -> Option<OtherValuePosition>
where
    A: Arena,
{
    let left_var_id = assertion_context.get_expression_id(left);

    let right_var_id = assertion_context.get_expression_id(right);

    let left_is_class_constant =
        left_var_id.as_ref().is_some_and(|id| memchr::memmem::find(id.as_bytes(), b"::").is_some());
    let right_is_simple_var = right_var_id.as_ref().is_some_and(|id| id.as_bytes().starts_with(b"$"));

    if left_is_class_constant
        && right_is_simple_var
        && let Some(left_type) = artifacts.get_expression_type(&left.span())
        && left_type.is_single()
        && !left_type.is_mixed()
    {
        return Some(OtherValuePosition::Left);
    }

    if let Some(right_type) = artifacts.get_expression_type(&right.span())
        && (left_var_id.is_some() || right_var_id.is_none())
        && right_type.is_single()
        && !right_type.is_mixed()
    {
        return Some(OtherValuePosition::Right);
    }

    if let Some(left_type) = artifacts.get_expression_type(&left.span())
        && left_type.is_single()
        && !left_type.is_mixed()
    {
        return Some(OtherValuePosition::Left);
    }

    None
}

/// PHP compares an object with a string through `__toString()`, which a class that is not final may
/// gain in a subclass, so such an object may be loosely equal to a string.
fn may_equal_string_loosely(codebase: &CodebaseMetadata, atomic: &TAtomic) -> bool {
    match atomic {
        TAtomic::Object(TObject::Any) => true,
        TAtomic::Object(TObject::Named(named)) => codebase.get_class_like(named.name.as_bytes()).is_none_or(|class| {
            !class.kind.is_enum()
                && (!class.flags.is_final() || codebase.method_exists(named.name.as_bytes(), b"__toString"))
        }),
        _ => false,
    }
}

fn get_false_equality_assertions<A>(
    left: &Expression,
    is_identity: bool,
    right: &Expression,
    assertion_context: AssertionContext<'_, '_, A>,
    false_position: OtherValuePosition,
) -> Vec<WordMap<AssertionSet>>
where
    A: Arena,
{
    let mut if_types = WordMap::default();
    let base_conditional = match false_position {
        OtherValuePosition::Left => right,
        OtherValuePosition::Right => left,
    };

    // TypeSpecifier::create() narrows the left side of `$x ?? false` against a `false` it compares with
    if is_identity && let Some(var_name) = false_coalesce_id(base_conditional, &assertion_context) {
        if_types.insert(var_name, vec![vec![Assertion::IsNotIsset, Assertion::IsType(TAtomic::Scalar(TScalar::r#false()))]]);
        return vec![if_types];
    }

    let var_name = assertion_context.get_expression_id(base_conditional);

    if let Some(var_name) = var_name {
        if is_identity {
            if_types.insert(var_name, vec![vec![Assertion::IsType(TAtomic::Scalar(TScalar::r#false()))]]);
        } else {
            if_types.insert(var_name, vec![vec![Assertion::Falsy]]);
        }

        return vec![if_types];
    }

    vec![]
}

/// For an access `$array[$key]` known to hold a value, narrows `$key` to the keys `$array` can have.
fn get_existing_key_assertion<A>(
    value: &Expression,
    artifacts: &AnalysisArtifacts,
    assertion_context: AssertionContext<'_, '_, A>,
) -> Option<(Word, Assertion)>
where
    A: Arena,
{
    let Expression::ArrayAccess(array_access) = unwrap_expression(value) else {
        return None;
    };

    if !matches!(unwrap_expression(array_access.index), Expression::Variable(_)) {
        return None;
    }

    let key_id = assertion_context.get_expression_id(array_access.index)?;
    let array_type = artifacts.get_expression_type(array_access.array)?;
    if !array_type.types.iter().all(|atomic| matches!(atomic, TAtomic::Array(_))) {
        return None;
    }

    let input_key_type = artifacts.get_expression_type(array_access.index)?;
    if !input_key_type
        .types
        .iter()
        .all(|atomic| matches!(atomic, TAtomic::Scalar(TScalar::String(_) | TScalar::Integer(_))))
    {
        return None;
    }

    let key_type = get_possible_array_key_argument_type(array_type, input_key_type, assertion_context.codebase)?;

    Some((key_id, Assertion::InArray(key_type)))
}

fn get_typed_value_equality_assertions<A>(
    left: &Expression,
    is_identity: bool,
    right: &Expression,
    artifacts: &AnalysisArtifacts,
    assertion_context: AssertionContext<'_, '_, A>,
    typed_value_position: OtherValuePosition,
) -> Vec<WordMap<AssertionSet>>
where
    A: Arena,
{
    let mut if_types = WordMap::default();

    let (var_name, other_value_var_name, var_type, other_value_type) = match typed_value_position {
        OtherValuePosition::Right => (
            assertion_context.get_expression_id(left),
            assertion_context.get_expression_id(right),
            artifacts.get_expression_type(&left.span()),
            artifacts.get_expression_type(&right.span()),
        ),
        OtherValuePosition::Left => (
            assertion_context.get_expression_id(right),
            assertion_context.get_expression_id(left),
            artifacts.get_expression_type(&right.span()),
            artifacts.get_expression_type(&left.span()),
        ),
    };

    let Some(var_name) = var_name else {
        return vec![];
    };

    let Some(other_value_type) = other_value_type else {
        return vec![];
    };

    let loosely_compares_arrays = !is_identity
        && (other_value_type.types.iter().any(TAtomic::is_array)
            || var_type.is_some_and(|var_type| var_type.types.iter().any(TAtomic::is_array)));
    if loosely_compares_arrays {
        return vec![];
    }

    let codebase = assertion_context.codebase;
    let has_string = |union: &TUnion| union.types.iter().any(|atomic| atomic.is_string() || atomic.is_mixed());
    let has_stringable_object =
        |union: &TUnion| union.types.iter().any(|atomic| may_equal_string_loosely(codebase, atomic));
    if !is_identity
        && let Some(var_type) = var_type
        && ((has_string(var_type) && has_stringable_object(other_value_type))
            || (has_stringable_object(var_type) && has_string(other_value_type)))
    {
        return vec![];
    }

    // has_typed_value_comparison selected this single atomic type.
    let mut other_value_atomic = other_value_type.get_single().clone();
    if !is_identity
        && let TAtomic::GenericParameter(parameter) = &other_value_atomic
        && parameter.constraint.is_single()
    {
        other_value_atomic = parameter.constraint.get_single().clone();
    }
    let orred_types = if is_identity {
        vec![Assertion::IsIdentical(other_value_atomic)]
    } else {
        vec![Assertion::IsEqual(other_value_atomic)]
    };

    if_types.insert(var_name, vec![orred_types]);

    // Strict equality specifies both operands, including an impossible comparison.
    if is_identity
        && let Some(other_value_var_name) = other_value_var_name
        && let Some(var_type) = var_type
        && !var_type.is_mixed()
        && var_type.is_single()
    {
        let orred_types = vec![Assertion::IsIdentical(var_type.get_single().clone())];
        if_types.insert(other_value_var_name, vec![orred_types]);
    }

    if if_types
        .values()
        .flatten()
        .flatten()
        .any(|assertion| assertion.get_type().is_some_and(|atomic| !has_single_value(atomic)))
    {
        let comparison_id = Word::from(format!("*{}-{}", left.span().start.offset, right.span().end.offset).as_str());
        if_types.insert(comparison_id, vec![vec![Assertion::Truthy]]);
    }

    if is_identity && !other_value_type.has_nullish() {
        let value = match typed_value_position {
            OtherValuePosition::Right => left,
            OtherValuePosition::Left => right,
        };

        if let Some((key_id, assertion)) = get_existing_key_assertion(value, artifacts, assertion_context) {
            if_types.entry(key_id).or_default().push(vec![assertion]);
        }
    }

    if if_types.is_empty() { vec![] } else { vec![if_types] }
}

fn has_single_value(atomic: &TAtomic) -> bool {
    if atomic.is_literal()
        || atomic.is_literal_class_string()
        || matches!(atomic, TAtomic::Object(TObject::Enum(enumeration)) if enumeration.case.is_some())
    {
        return true;
    }

    let known_value =
        |(optional, value): &(bool, TUnion)| !optional && value.is_single() && has_single_value(value.get_single());

    match atomic {
        TAtomic::Array(TArray::List(list)) => {
            list.element_type.is_never()
                && list.get_known_elements().is_none_or(|elements| elements.values().all(known_value))
        }
        TAtomic::Array(TArray::Keyed(array)) => {
            array.parameters.is_none()
                && array.get_known_items().is_none_or(|items| items.len() <= 1 && items.values().all(known_value))
        }
        _ => false,
    }
}

fn get_typed_value_inequality_assertions<A>(
    left: &Expression,
    operator: &BinaryOperator,
    right: &Expression,
    artifacts: &AnalysisArtifacts,
    assertion_context: AssertionContext<'_, '_, A>,
    typed_value_position: OtherValuePosition,
) -> Vec<WordMap<AssertionSet>>
where
    A: Arena,
{
    let mut if_types = WordMap::default();

    let (var_name, other_value_var_name, var_type, other_value_type) = match typed_value_position {
        OtherValuePosition::Right => (
            assertion_context.get_expression_id(left),
            assertion_context.get_expression_id(right),
            artifacts.get_expression_type(&left.span()),
            artifacts.get_expression_type(&right.span()),
        ),
        OtherValuePosition::Left => (
            assertion_context.get_expression_id(right),
            assertion_context.get_expression_id(left),
            artifacts.get_expression_type(&right.span()),
            artifacts.get_expression_type(&left.span()),
        ),
    };

    if let Some(var_name) = var_name
        && let Some(other_value_type) = other_value_type
    {
        if other_value_type.is_single() {
            let orred_types = if operator.is_identity() {
                vec![Assertion::IsNotIdentical(other_value_type.get_single().clone())]
            } else {
                vec![Assertion::IsNotEqual(other_value_type.get_single().clone())]
            };

            if_types.insert(var_name, vec![orred_types]);
        }

        if let Some(other_value_var_name) = other_value_var_name
            && let Some(var_type) = var_type
            && !var_type.is_mixed()
            && var_type.is_single()
        {
            let orred_types = if operator.is_identity() {
                vec![Assertion::IsNotIdentical(var_type.get_single().clone())]
            } else {
                vec![Assertion::IsNotEqual(var_type.get_single().clone())]
            };

            if_types.insert(other_value_var_name, vec![orred_types]);
        }
    }

    if if_types.is_empty() { vec![] } else { vec![if_types] }
}

#[inline]
fn get_coalesced_count_argument_id<A>(
    assertion_context: AssertionContext<'_, '_, A>,
    expression: &Expression,
) -> Option<Word>
where
    A: Arena,
{
    let Expression::Call(Call::Function(FunctionCall { argument_list, .. })) = expression else {
        return None;
    };

    let argument = argument_list.arguments.first()?;
    if argument.is_unpacked() {
        return None;
    }

    let Expression::Binary(Binary { lhs, operator: BinaryOperator::NullCoalesce(_), rhs }) =
        unwrap_expression(argument.value())
    else {
        return None;
    };

    let is_empty_array = match unwrap_expression(rhs) {
        Expression::Array(array) => array.elements.is_empty(),
        Expression::LegacyArray(array) => array.elements.is_empty(),
        _ => false,
    };

    if !is_empty_array {
        return None;
    }

    get_expression_id(
        lhs,
        assertion_context.this_class_name,
        assertion_context.resolved_names,
        Some(assertion_context.codebase),
    )
}

fn get_first_argument_expression_id<A>(
    assertion_context: AssertionContext<'_, '_, A>,
    expression: &Expression,
) -> Option<Word>
where
    A: Arena,
{
    let Expression::Call(Call::Function(FunctionCall { argument_list, .. })) = expression else {
        return None;
    };

    let argument = argument_list.arguments.first()?;
    if argument.is_unpacked() {
        return None;
    }

    get_expression_id(
        argument.value(),
        assertion_context.this_class_name,
        assertion_context.resolved_names,
        Some(assertion_context.codebase),
    )
}

#[inline]
pub fn has_enum_case_comparison(
    left: &Expression,
    right: &Expression,
    artifacts: &AnalysisArtifacts,
) -> Option<OtherValuePosition> {
    if let Expression::Access(Access::ClassConstant(class_constant_access)) = unwrap_expression(right)
        && artifacts
            .get_expression_type(class_constant_access)
            .is_some_and(mago_codex::ttype::union::TUnion::is_single_enum_case)
    {
        return Some(OtherValuePosition::Right);
    }

    if let Expression::Access(Access::ClassConstant(class_constant_access)) = unwrap_expression(left)
        && artifacts
            .get_expression_type(class_constant_access)
            .is_some_and(mago_codex::ttype::union::TUnion::is_single_enum_case)
    {
        return Some(OtherValuePosition::Left);
    }

    None
}

fn has_literal_operand(
    left: &Expression,
    right: &Expression,
    artifacts: &AnalysisArtifacts,
    is_literal: fn(&Expression) -> bool,
    is_type: fn(&TUnion) -> bool,
) -> Option<OtherValuePosition> {
    let has_type = |operand: &Expression| artifacts.get_expression_type(operand).is_some_and(is_type);

    if is_literal(unwrap_expression(right)) {
        Some(OtherValuePosition::Right)
    } else if is_literal(unwrap_expression(left)) {
        Some(OtherValuePosition::Left)
    } else if has_type(right) {
        Some(OtherValuePosition::Right)
    } else if has_type(left) {
        Some(OtherValuePosition::Left)
    } else {
        None
    }
}

#[inline]
pub fn has_null_variable(
    left: &Expression,
    right: &Expression,
    artifacts: &AnalysisArtifacts,
) -> Option<OtherValuePosition> {
    has_literal_operand(
        left,
        right,
        artifacts,
        |expression| matches!(expression, Expression::Literal(Literal::Null(_))),
        TUnion::is_null,
    )
}

#[inline]
pub fn has_false_variable(
    left: &Expression,
    right: &Expression,
    artifacts: &AnalysisArtifacts,
) -> Option<OtherValuePosition> {
    has_literal_operand(
        left,
        right,
        artifacts,
        |expression| matches!(expression, Expression::Literal(Literal::False(_))),
        TUnion::is_false,
    )
}

#[inline]
pub fn has_true_variable(
    left: &Expression,
    right: &Expression,
    artifacts: &AnalysisArtifacts,
) -> Option<OtherValuePosition> {
    has_literal_operand(
        left,
        right,
        artifacts,
        |expression| matches!(expression, Expression::Literal(Literal::True(_))),
        TUnion::is_true,
    )
}

#[inline]
pub fn has_empty_array_variable(left: &Expression, right: &Expression) -> Option<OtherValuePosition> {
    match unwrap_expression(right) {
        Expression::Array(array) if array.elements.is_empty() => {
            return Some(OtherValuePosition::Right);
        }
        Expression::LegacyArray(legacy_array) if legacy_array.elements.is_empty() => {
            return Some(OtherValuePosition::Right);
        }
        _ => {}
    }

    match unwrap_expression(left) {
        Expression::Array(array) if array.elements.is_empty() => {
            return Some(OtherValuePosition::Left);
        }
        Expression::LegacyArray(legacy_array) if legacy_array.elements.is_empty() => {
            return Some(OtherValuePosition::Left);
        }
        _ => {}
    }

    None
}

/// Pun: IdenticalNarrowingHelper's string functions. `strtolower($x) === 'http'` (or the needle of a strict
/// `in_array()` over literals) means a string argument was non-empty, and non-falsy when every literal is: the
/// argument is narrowed to that. An argument `$a['k'] ?? ''` narrows its left side instead when the right side is
/// ruled out, and the offset's key is set on a shape, as TypeSpecifier::create() does for a coalesce.
fn string_function_argument_assertions<A>(
    call: &Expression,
    values: &[Vec<u8>],
    artifacts: &AnalysisArtifacts,
    assertion_context: AssertionContext<'_, '_, A>,
) -> Option<WordMap<AssertionSet>>
where
    A: Arena,
{
    const FUNCTIONS: &[&[u8]] = &[
        b"substr",
        b"strstr",
        b"stristr",
        b"strchr",
        b"strrchr",
        b"strtolower",
        b"strtoupper",
        b"ucfirst",
        b"lcfirst",
        b"mb_substr",
        b"mb_strstr",
        b"mb_stristr",
        b"mb_strchr",
        b"mb_strrchr",
        b"mb_strtolower",
        b"mb_strtoupper",
        b"mb_ucfirst",
        b"mb_lcfirst",
        b"ucwords",
        b"mb_convert_case",
        b"mb_convert_kana",
    ];
    let call = unwrap_expression(call);
    let Expression::Call(Call::Function(FunctionCall { function: Expression::Identifier(identifier), argument_list })) =
        call
    else {
        return None;
    };
    let resolved = assertion_context.resolved_names.get(identifier);
    let known = FUNCTIONS.iter().any(|name| resolved.eq_ignore_ascii_case(name))
        || (!assertion_context.codebase.function_exists(resolved)
            && FUNCTIONS.iter().any(|name| identifier.value().eq_ignore_ascii_case(name)));
    if !known || values.iter().any(Vec::is_empty) {
        return None;
    }
    let argument = argument_list.arguments.first().map(mago_syntax::cst::Argument::value)?;
    if !artifacts.get_expression_type(argument)?.is_string() {
        return None;
    }
    let truthy = values.iter().all(|value| value.as_slice() != b"0");
    let asserted = TString::general_with_props(false, truthy, true, false, TStringCasing::Unspecified);
    let asserted_union = TUnion::from_atomic(TAtomic::Scalar(TScalar::String(asserted)));
    let assertion = || vec![vec![Assertion::IsType(TAtomic::Scalar(TScalar::String(asserted)))]];
    let mut if_types = WordMap::default();
    if let Some(id) = assertion_context.get_expression_id(argument) {
        if_types.insert(id, assertion());
        return Some(if_types);
    }
    let Expression::Binary(Binary { lhs, operator: BinaryOperator::NullCoalesce(_), rhs }) = unwrap_expression(argument)
    else {
        return None;
    };
    let right = artifacts.get_expression_type(rhs)?;
    if union_comparator::can_expression_types_be_identical(assertion_context.codebase, right, &asserted_union, false, false)
    {
        return None;
    }
    let left = assertion_context.get_expression_id(lhs)?;
    if_types.insert(left, assertion());
    let mut fetch = *lhs;
    while let Expression::ArrayAccess(access) = unwrap_expression(fetch) {
        let (Some(index), Some(array_id), Some(array_type)) = (
            artifacts.get_expression_type(access.index),
            assertion_context.get_expression_id(access.array),
            artifacts.get_expression_type(access.array),
        ) else {
            break;
        };
        let Some(key) = index
            .get_single_literal_int_value()
            .map(ArrayKey::Integer)
            .or_else(|| index.get_single_literal_string_value().map(|key| ArrayKey::String(word(key))))
        else {
            break;
        };
        let is_shape = !array_type.types.is_empty()
            && array_type.types.iter().all(|atomic| match atomic {
                TAtomic::Array(TArray::Keyed(keyed)) => keyed.known_items.is_some(),
                TAtomic::Array(TArray::List(list)) => list.known_elements.is_some(),
                _ => false,
            });
        if is_shape {
            if_types.entry(array_id).or_insert_with(|| vec![vec![Assertion::HasNonnullEntryForKey(key)]]);
        }
        fetch = access.array;
    }
    Some(if_types)
}

/// Whether an assertion is the implicit `< PHP_INT_MAX` or `> PHP_INT_MIN` that `strict_arithmetic` derives from
/// comparing with any int; it never makes a condition redundant.
pub(crate) fn is_int_range_bound(assertion: &Assertion) -> bool {
    matches!(assertion, Assertion::IsLessThanFromBound(i64::MAX) | Assertion::IsGreaterThanFromBound(i64::MIN))
}
