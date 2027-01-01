use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::Arc;

use mago_allocator::Arena;
use mago_codex::assertion::Assertion;
use mago_codex::identifier::function_like::FunctionLikeIdentifier;
use mago_codex::metadata::CodebaseMetadata;
use mago_codex::metadata::class_like::ClassLikeMetadata;
use mago_codex::misc::GenericParent;
use mago_codex::ttype::TType;
use mago_codex::ttype::atomic::TAtomic;
use mago_codex::ttype::atomic::array::TArray;
use mago_codex::ttype::atomic::array::keyed::KnownItems;
use mago_codex::ttype::atomic::array::key::ArrayKey;
use mago_codex::ttype::atomic::array::keyed::TKeyedArray;
use mago_codex::ttype::atomic::array::list::TList;
use mago_codex::ttype::atomic::callable::TCallable;
use mago_codex::ttype::atomic::generic::TGenericParameter;
use mago_codex::ttype::atomic::iterable::TIterable;
use mago_codex::ttype::atomic::object::TObject;
use mago_codex::ttype::atomic::object::r#enum::TEnum;
use mago_codex::ttype::atomic::object::named::TNamedObject;
use mago_codex::ttype::atomic::object::with_properties::TObjectWithProperties;
use mago_codex::ttype::atomic::reference::TReference;
use mago_codex::ttype::atomic::scalar::TScalar;
use mago_codex::ttype::atomic::scalar::bool::TBool;
use mago_codex::ttype::atomic::scalar::class_like_string::TClassLikeString;
use mago_codex::ttype::atomic::scalar::class_like_string::TClassLikeStringKind;
use mago_codex::ttype::atomic::scalar::class_like_string::is_valid_class_name;
use mago_codex::ttype::atomic::scalar::float::TFloat;
use mago_codex::ttype::atomic::scalar::int::TInteger;
use mago_codex::ttype::atomic::scalar::string::TString;
use mago_codex::ttype::atomic::scalar::string::TStringLiteral;
use mago_codex::ttype::cast::can_atomic_be_callable;
use mago_codex::ttype::cast::cast_atomic_to_callable;
use mago_codex::ttype::combiner;
use mago_codex::ttype::combiner::CombinerOptions;
use mago_codex::ttype::comparator::ComparisonResult;
use mago_codex::ttype::comparator::atomic_comparator;
use mago_codex::ttype::comparator::atomic_comparator::is_contained_by;
use mago_codex::ttype::comparator::atomic_comparator::scalars_can_be_identical_with_coercion;
use mago_codex::ttype::comparator::union_comparator::can_expression_types_be_identical;
use mago_codex::ttype::expander;
use mago_codex::ttype::expander::TypeExpansionOptions;
use mago_codex::ttype::get_int;
use mago_codex::ttype::get_iterable_parameters;
use mago_codex::ttype::get_mixed;
use mago_codex::ttype::get_mixed_callable;
use mago_codex::ttype::get_mixed_maybe_from_loop;
use mago_codex::ttype::get_never;
use mago_codex::ttype::get_true;
use mago_codex::ttype::get_undefined_null;
use mago_codex::ttype::intersect_union_types;
use mago_codex::ttype::template::TemplateResult;
use mago_codex::ttype::template::inferred_type_replacer;
use mago_codex::ttype::union::TUnion;
use mago_codex::ttype::wrap_atomic;
use mago_php_version::PHPVersion;
use mago_span::Span;
use mago_word::Word;
use mago_word::word;

use crate::context::Context;
use crate::expression::binary::concat::php_float_string;
use crate::reconciler::map_generic_constraint_or_else;
use crate::reconciler::negated_assertion_reconciler;
use crate::reconciler::simple_assertion_reconciler;
use crate::reconciler::simple_assertion_reconciler::list_of_sealed_shape;
use crate::reconciler::trigger_issue_for_impossible;
use crate::utils::php_emulation::numeric_string_equals_int;
use crate::utils::php_emulation::str_is_numeric_bytes;
use crate::utils::php_emulation::string_to_float;

pub fn reconcile<A>(
    context: &mut Context<'_, '_, A>,
    assertion: &Assertion,
    existing_var_type: Option<&TUnion>,
    key: Option<&[u8]>,
    inside_loop: bool,
    span: Option<&Span>,
    can_report_issues: bool,
    negated: bool,
) -> TUnion
where
    A: Arena,
{
    match assertion {
        Assertion::IsStrictSubclassOf(atomic) => {
            let assertion = Assertion::IsType(atomic.clone());

            return reconcile(
                context,
                &assertion,
                existing_var_type,
                key,
                inside_loop,
                span,
                can_report_issues,
                negated,
            );
        }
        Assertion::IsNotStrictSubclassOf(atomic) => {
            return match existing_var_type {
                Some(existing) => remove_strict_subclasses(context.codebase, existing, atomic),
                None => get_mixed(),
            };
        }
        _ => {}
    }

    let from_docblock = existing_var_type.is_some_and(TUnion::from_docblock);
    // A recursive alias stays an alias one level down: unfold it before narrowing it.
    let unfolded_aliases = existing_var_type
        .filter(|existing| existing.types.iter().any(|atomic| matches!(atomic, TAtomic::Alias(_))))
        .map(|existing| {
            let mut unfolded = existing.clone();
            expander::expand_union(context.codebase, &mut unfolded, &TypeExpansionOptions::default());
            unfolded
        });
    let existing_var_type = unfolded_aliases.as_ref().or(existing_var_type);
    let previous = std::mem::replace(&mut context.reconciling_docblock_type, from_docblock);
    let mut result =
        reconcile_existing(context, assertion, existing_var_type, key, inside_loop, span, can_report_issues, negated);
    context.reconciling_docblock_type = previous;

    let determined_by_assertion =
        matches!(assertion, Assertion::IsType(_) | Assertion::IsIdentical(_) | Assertion::IsEqual(_))
            && assertion
                .get_type()
                .is_some_and(|asserted| matches!(result.types.as_ref(), [atomic] if atomic == asserted));

    result.set_from_docblock(from_docblock && !determined_by_assertion);

    result
}

/// What fails `is_subclass_of($x, C::class)`: anything but a strict subclass of `C`, so `C` itself stays.
fn remove_strict_subclasses(codebase: &CodebaseMetadata, existing: &TUnion, target: &TAtomic) -> TUnion {
    let class_of = |atomic: &TAtomic| -> Option<Word> {
        match atomic {
            TAtomic::Object(TObject::Named(named)) => Some(named.name),
            TAtomic::Object(TObject::Enum(enum_object)) => Some(enum_object.name),
            TAtomic::Scalar(TScalar::ClassLikeString(TClassLikeString::Literal { value })) => Some(*value),
            TAtomic::Scalar(TScalar::ClassLikeString(TClassLikeString::OfType { constraint, .. })) => {
                match constraint.as_ref() {
                    TAtomic::Object(TObject::Named(named)) => Some(named.name),
                    TAtomic::Object(TObject::Enum(enum_object)) => Some(enum_object.name),
                    _ => None,
                }
            }
            _ => None,
        }
    };

    let Some(target_class) = class_of(target) else {
        return existing.clone();
    };

    let target_is_class_string = matches!(target, TAtomic::Scalar(TScalar::ClassLikeString(_)));
    let kept: Vec<TAtomic> = existing
        .types
        .iter()
        .filter(|atomic| {
            matches!(atomic, TAtomic::Scalar(TScalar::ClassLikeString(_))) != target_is_class_string
                || !class_of(atomic).is_some_and(|class| {
                    !class.as_bytes().eq_ignore_ascii_case(target_class.as_bytes())
                        && codebase.is_instance_of(class.as_bytes(), target_class.as_bytes())
                })
        })
        .cloned()
        .collect();

    if kept.len() == existing.types.len() {
        existing.clone()
    } else if kept.is_empty() {
        get_never()
    } else {
        existing.clone_with_types(kept)
    }
}

fn reconcile_existing<A>(
    context: &mut Context<'_, '_, A>,
    assertion: &Assertion,
    existing_var_type: Option<&TUnion>,
    key: Option<&[u8]>,
    inside_loop: bool,
    span: Option<&Span>,
    can_report_issues: bool,
    negated: bool,
) -> TUnion
where
    A: Arena,
{
    let codebase = context.codebase;
    let is_negation = assertion.is_negation();

    if let Assertion::Overwrite(atomic) = assertion {
        return TUnion::from_atomic(atomic.clone());
    }

    let Some(existing_var_type) = existing_var_type else {
        return get_missing_type(assertion, key, inside_loop);
    };

    if is_negation {
        let old_var_type_atom = existing_var_type.get_id();
        return negated_assertion_reconciler::reconcile(
            context,
            assertion,
            existing_var_type,
            key,
            old_var_type_atom,
            if can_report_issues { span } else { None },
            negated,
        );
    }

    // `is_nan()` and `is_infinite()` check a kind of float, not a value, so they intersect below.
    let checks_float_kind = matches!(
        assertion,
        Assertion::IsType(TAtomic::Scalar(TScalar::Float(
            TFloat::Nan | TFloat::PositiveInfinite | TFloat::NegativeInfinite
        )))
    );

    if assertion.has_literal_value()
        && !checks_float_kind
        && let Some(assertion_type) = assertion.get_type()
    {
        let old_var_type_atom = existing_var_type.get_id();
        return handle_literal_equality(
            context,
            assertion,
            assertion_type,
            existing_var_type,
            key,
            old_var_type_atom,
            if can_report_issues { span } else { None },
            negated,
        );
    }

    if let Assertion::IsEqual(TAtomic::GenericParameter(_)) = assertion {
        return existing_var_type.clone();
    }

    let simple_asserted_type = simple_assertion_reconciler::reconcile(
        context,
        assertion,
        existing_var_type,
        key,
        if can_report_issues { span } else { None },
        negated,
        inside_loop,
    );

    if let Some(simple_asserted_type) = simple_asserted_type {
        return simple_asserted_type;
    }

    if let Some(assertion_type) = assertion.get_type() {
        let mut refined_type = refine_atomic_with_union(context, assertion_type, existing_var_type);

        if can_report_issues && let (Some(key), Some(span)) = (key, span) {
            if existing_var_type.types == refined_type.types {
                if !assertion.has_equality() && !assertion_type.is_mixed() {
                    trigger_issue_for_impossible(
                        context,
                        existing_var_type.get_id(),
                        key,
                        assertion,
                        true,
                        negated,
                        span,
                    );
                }
            } else if refined_type.is_never() {
                trigger_issue_for_impossible(context, existing_var_type.get_id(), key, assertion, false, negated, span);
            }
        }

        expander::expand_union(codebase, &mut refined_type, &TypeExpansionOptions::default());

        return refined_type;
    }

    get_mixed()
}

pub(crate) fn refine_atomic_with_union<A>(
    context: &mut Context<'_, '_, A>,
    new_type: &TAtomic,
    existing_var_type: &TUnion,
) -> TUnion
where
    A: Arena,
{
    if new_type.is_mixed() {
        return existing_var_type.clone();
    }

    if let TAtomic::Array(TArray::Keyed(TKeyedArray {
        known_items: Some(known_items),
        non_empty: new_type_non_empty,
        parameters: new_type_parameters,
        ..
    })) = new_type
    {
        let sealed = new_type_parameters.is_none();
        let mut acceptable_atomic_types = vec![];

        for existing_var_type_part in existing_var_type.types.as_ref() {
            let TAtomic::Array(TArray::Keyed(existing_keyed_array)) = existing_var_type_part else {
                continue;
            };

            // `array{}` is a sealed shape whose keys are all optional.
            if sealed
                && existing_keyed_array.known_items.is_none()
                && existing_keyed_array.parameters.is_none()
                && known_items.values().all(|(optional, _)| *optional)
            {
                acceptable_atomic_types.push(existing_var_type_part.clone());
                continue;
            }

            let Some(existing_known_items) = &existing_keyed_array.known_items else {
                continue;
            };

            if !known_items.keys().any(|k| existing_known_items.contains_key(k))
                || (sealed
                    && existing_known_items
                        .iter()
                        .any(|(key, (optional, _))| !optional && !known_items.contains_key(key)))
            {
                continue;
            }

            let mut new_known_items = Arc::clone(existing_known_items);
            let mut has_non_optional = false;
            let mut variant_compatible = true;
            for (key, (new_is_optional, new_item_type)) in known_items.iter() {
                if let Some((is_optional, existing_item_type)) = Arc::make_mut(&mut new_known_items).get_mut(key) {
                    match intersect_union_with_union(context, existing_item_type, new_item_type) {
                        Some(intersected) if !intersected.is_never() => {
                            *is_optional = *is_optional && *new_is_optional;
                            *existing_item_type = intersected;
                        }
                        _ => {
                            variant_compatible = false;
                            break;
                        }
                    }

                    if !*new_is_optional {
                        has_non_optional = true;
                    }
                } else if let Some((parameter_key, parameter_value)) = &existing_keyed_array.parameters {
                    match intersect_union_with_union(context, &key.to_union(), parameter_key)
                        .and_then(|_| intersect_union_with_union(context, parameter_value, new_item_type))
                    {
                        Some(intersected) if !intersected.is_never() => {
                            Arc::make_mut(&mut new_known_items).insert(*key, (*new_is_optional, intersected));
                        }
                        _ if *new_is_optional => {}
                        _ => {
                            variant_compatible = false;
                            break;
                        }
                    }

                    if !*new_is_optional {
                        has_non_optional = true;
                    }
                }
            }

            if !variant_compatible {
                continue;
            }

            if sealed {
                Arc::make_mut(&mut new_known_items).retain(|key, _| known_items.contains_key(key));
            }

            acceptable_atomic_types.push(TAtomic::Array(TArray::Keyed(TKeyedArray {
                callable: existing_keyed_array.callable.clone(),
                known_items: Some(new_known_items),
                parameters: if sealed { None } else { existing_keyed_array.parameters.clone() },
                non_empty: has_non_optional || existing_keyed_array.non_empty || *new_type_non_empty,
                known_non_list: existing_keyed_array.known_non_list,
            })));
        }

        if !acceptable_atomic_types.is_empty() {
            return TUnion::from_vec(acceptable_atomic_types);
        }
    }

    if let TAtomic::Array(TArray::List(TList {
        known_elements: Some(known_elements),
        non_empty: new_type_non_empty,
        ..
    })) = new_type
    {
        let mut acceptable_atomic_types = vec![];

        for existing_var_type_part in existing_var_type.types.as_ref() {
            let TAtomic::Array(TArray::List(existing_list)) = existing_var_type_part else {
                continue;
            };

            let Some(existing_known_elements) = &existing_list.known_elements else {
                continue;
            };

            if !known_elements.keys().any(|k| existing_known_elements.contains_key(k)) {
                continue;
            }

            let mut new_known_elements = Arc::clone(existing_known_elements);
            let mut has_non_optional = false;
            let mut variant_compatible = true;
            for (key, (new_is_optional, new_item_type)) in known_elements.iter() {
                if let Some((is_optional, existing_item_type)) = Arc::make_mut(&mut new_known_elements).get_mut(key) {
                    match intersect_union_with_union(context, existing_item_type, new_item_type) {
                        Some(intersected) if !intersected.is_never() => {
                            *is_optional = *is_optional && *new_is_optional;
                            *existing_item_type = intersected;
                        }
                        _ => {
                            variant_compatible = false;
                            break;
                        }
                    }

                    if !*new_is_optional {
                        has_non_optional = true;
                    }
                }
            }

            if !variant_compatible {
                continue;
            }

            acceptable_atomic_types.push(TAtomic::Array(TArray::List(TList {
                callable: existing_list.callable.clone(),
                known_elements: Some(new_known_elements),
                element_type: Arc::clone(&existing_list.element_type),
                non_empty: has_non_optional || existing_list.non_empty || *new_type_non_empty,
                known_count: existing_list.known_count,
            })));
        }

        if !acceptable_atomic_types.is_empty() {
            return TUnion::from_vec(acceptable_atomic_types);
        }
    }

    let intersection_type = intersect_union_with_atomic(context, existing_var_type, new_type);
    if let Some(mut intersection_type) = intersection_type {
        for intersection_atomic_type in intersection_type.types.to_mut() {
            intersection_atomic_type.remove_placeholders();
        }

        return intersection_type;
    }

    get_never()
}

#[cfg(test)]
mod callable_intersection_tests {
    use super::*;
    use mago_allocator::LocalArena;
    use mago_codex::populator::populate_codebase;
    use mago_codex::reference::SymbolReferences;
    use mago_codex::scanner::scan_program;
    use mago_codex::ttype::{get_arraykey, get_mixed_list, get_string};
    use mago_collector::Collector;
    use mago_database::file::File;
    use mago_names::resolver::NameResolver;
    use mago_span::HasSpan;
    use mago_syntax::parser::parse_file;
    use crate::plugin::PluginRegistry;
    use crate::settings::Settings;
    use std::borrow::Cow;

    #[test]
    fn array_intersections_keep_callable_constraints_and_concrete_values() {
        let arena = LocalArena::new();
        let file = File::ephemeral(Cow::Borrowed(b"callable-intersections.php"),
            Cow::Borrowed(b"<?php final class LeftValue {} final class RightValue {}"));
        let program = parse_file(&arena, &file);
        let names = NameResolver::new(&arena).resolve(program);
        let mut codebase = scan_program(&arena, &file, program, &names, PHPVersion::PHP85);
        populate_codebase(&mut codebase, &mut SymbolReferences::new(), Default::default(), Default::default());
        let settings = Settings::default();
        let registry = PluginRegistry::default();
        let mut context = Context::new(&arena, &codebase, &file, &names, &settings, program.span(),
            program.trivia.as_slice(), Collector::new(&arena, &file, program, &[]), &registry, None, None);
        let callable = Arc::new(get_mixed_callable().get_single().clone());
        let value = |class| TUnion::from_vec(vec![get_string().get_single().clone(),
            TAtomic::Object(TObject::Named(TNamedObject::new(word(class))))]);
        for keyed in [false, true] {
            for first_known in [false, true] {
                for second_known in [false, true] {
                    for second_callable in [false, true] {
                        let array = |class, known: bool, callable: Option<Arc<TAtomic>>| {
                            let array = if keyed {
                                TArray::Keyed(TKeyedArray {
                                    parameters: Some((Arc::new(get_arraykey()), Arc::new(value(class)))),
                                    known_items: known.then(|| Arc::new(BTreeMap::from([
                                        (mago_codex::ttype::atomic::array::key::ArrayKey::Integer(1), (false, get_string()))]))),
                                    callable, non_empty: true, known_non_list: false,
                                })
                            } else {
                                TArray::List(TList {
                                    element_type: Arc::new(value(class)),
                                    known_elements: known.then(|| Arc::new(BTreeMap::from([(1, (false, get_string()))]))),
                                    callable, non_empty: true, known_count: None,
                                })
                            };
                            TUnion::from_atomic(TAtomic::Array(array))
                        };
                        let first = array("LeftValue", first_known, Some(Arc::clone(&callable)));
                        let second = array("RightValue", second_known,
                            second_callable.then(|| Arc::clone(&callable)));
                        let result = intersect_union_with_union(&mut context, &first, &second).unwrap();
                        let result = result.get_single_array().unwrap();
                        assert_eq!(result.callable(), Some(callable.as_ref()));
                        // (LeftValue|string) & (RightValue|string) = string for unrelated final classes.
                        let concrete_value = match result {
                            TArray::List(list) => list.element_type.as_ref(),
                            TArray::Keyed(array) => array.parameters.as_ref().unwrap().1.as_ref(),
                        };
                        assert!(concrete_value.is_string(), "{}", concrete_value.get_id());
                        assert!(result.is_non_empty());
                        if first_known || second_known {
                            let view = result.callable_array_view(&codebase).unwrap();
                            assert!(view.known_items.unwrap()[&mago_codex::ttype::atomic::array::key::ArrayKey::Integer(1)].1.is_always_truthy());
                        }
                    }
                }
            }
        }
        let mut list = TList::from_known_elements(BTreeMap::from([(1, (false, get_string()))]));
        list.callable = Some(Arc::clone(&callable));
        let input = TUnion::from_atomic(TAtomic::Array(TArray::List(list.clone())));
        let result = refine_atomic_with_union(&mut context, &TAtomic::Array(TArray::List(list)), &input);
        assert_eq!(result.get_single_array().unwrap().callable(), Some(callable.as_ref()));

        let mut keyed = TKeyedArray::new().with_known_items(BTreeMap::from([
            (mago_codex::ttype::atomic::array::key::ArrayKey::Integer(1), (false, get_string())),
        ]));
        keyed.callable = Some(Arc::clone(&callable));
        let input = TUnion::from_atomic(TAtomic::Array(TArray::Keyed(keyed.clone())));
        let result = refine_atomic_with_union(&mut context, &TAtomic::Array(TArray::Keyed(keyed)), &input);
        assert_eq!(result.get_single_array().unwrap().callable(), Some(callable.as_ref()));

        let assertion = Assertion::IsType(get_mixed_list().get_single().clone());
        for input in [get_mixed_callable(), TUnion::from_atomic(TAtomic::Array(TArray::Keyed(
            TKeyedArray::new_with_parameters(Arc::new(get_int()), Arc::new(get_string())))))] {
            let result = reconcile(&mut context, &assertion, Some(&input), None, false, None, false, false);
            let result = result.get_single_array().unwrap();
            assert_eq!(result.callable().is_some(), input.get_single_array().is_none());
            if input.get_single_array().is_some() {
                assert!(result.get_list().unwrap().element_type.is_string());
            }
        }

        let callable_type = callable.as_ref();
        assert_eq!(intersect_atomic_with_callable(&mut context, callable_type, callable_type), Some(callable_type.clone()));
        let iterable = TAtomic::Iterable(TIterable::mixed());
        assert_eq!(intersect_atomic_with_callable(&mut context, &iterable, callable_type), None);

        let reference = TAtomic::Reference(mago_codex::ttype::atomic::reference::TReference::Symbol {
            name: mago_word::word("UnresolvedInvokable"),
            parameters: None,
            variances: None,
            intersection_types: None,
        });
        for (first, second) in [(&reference, callable_type), (callable_type, &reference)] {
            let result = intersect_atomic_with_atomic(&mut context, first, second).unwrap();
            let TAtomic::Reference(mago_codex::ttype::atomic::reference::TReference::Symbol {
                name, intersection_types, ..
            }) = result else { panic!("callable refinement must retain the concrete reference"); };
            assert_eq!(name, mago_word::word("UnresolvedInvokable"));
            assert_eq!(intersection_types.as_deref().unwrap().as_slice(), &[callable_type.clone()]);
        }
    }
}

fn intersect_union_with_atomic<A>(
    context: &mut Context<'_, '_, A>,
    existing_var_type: &TUnion,
    new_type: &TAtomic,
) -> Option<TUnion>
where
    A: Arena,
{
    let mut acceptable_types = Vec::new();

    for existing_atomic in existing_var_type.types.as_ref() {
        let intersected_atomic_type = intersect_atomic_with_atomic(context, existing_atomic, new_type);
        if let Some(intersected_atomic_type) = intersected_atomic_type {
            acceptable_types.push(intersected_atomic_type);
        }
    }

    if !acceptable_types.is_empty() {
        if acceptable_types.len() > 1 {
            acceptable_types = combiner::combine(acceptable_types, context.codebase, CombinerOptions::default());
        }

        return Some(TUnion::from_vec(acceptable_types));
    }

    None
}

fn intersect_object_shapes<A>(
    context: &Context<'_, '_, A>,
    first: &TObjectWithProperties,
    second: &TObjectWithProperties,
) -> Option<TAtomic>
where
    A: Arena,
{
    let mut known_properties = first.known_properties.clone();
    for (name, (optional, property_type)) in &second.known_properties {
        match known_properties.get_mut(name) {
            Some((existing_optional, existing_type)) => {
                let intersected = intersect_union_types(existing_type, property_type, context.codebase)?;
                if intersected.is_never() {
                    return None;
                }

                *existing_type = intersected;
                *existing_optional = *existing_optional && *optional;
            }
            None if first.sealed => {
                if !*optional {
                    return None;
                }
            }
            None => {
                known_properties.insert(*name, (*optional, property_type.clone()));
            }
        }
    }

    if second.sealed
        && first
            .known_properties
            .iter()
            .any(|(name, (optional, _))| !*optional && !second.known_properties.contains_key(name))
    {
        return None;
    }

    Some(TAtomic::Object(TObject::WithProperties(TObjectWithProperties {
        known_properties,
        sealed: first.sealed || second.sealed,
        template_keys: Default::default(),
    })))
}

fn named_objects_can_intersect<A>(context: &Context<'_, '_, A>, first: &TNamedObject, second: &TNamedObject) -> bool
where
    A: Arena,
{
    let first_name = first.get_name();
    let second_name = second.get_name();

    // Pun: a class that can't be found may extend or implement anything (ObjectType::isSuperTypeOf() answers maybe).
    if !context.codebase.class_like_exists(first_name.as_bytes())
        || !context.codebase.class_like_exists(second_name.as_bytes())
    {
        return true;
    }

    let only_enums_implement = |name: Word| {
        name.as_bytes().eq_ignore_ascii_case(b"UnitEnum") || name.as_bytes().eq_ignore_ascii_case(b"BackedEnum")
    };

    if (only_enums_implement(first_name) && context.codebase.class_exists(second_name.as_bytes()))
        || (only_enums_implement(second_name) && context.codebase.class_exists(first_name.as_bytes()))
    {
        return false;
    }

    let is_interface_or_trait = |name: Word| {
        context.codebase.interface_exists(name.as_bytes()) || context.codebase.trait_exists(name.as_bytes())
    };

    (is_interface_or_trait(first_name) && context.codebase.is_inheritable(second_name.as_bytes()))
        || (is_interface_or_trait(second_name) && context.codebase.is_inheritable(first_name.as_bytes()))
        || ((context.codebase.is_instance_of(first_name.as_bytes(), second_name.as_bytes())
            || context.codebase.is_instance_of(second_name.as_bytes(), first_name.as_bytes()))
            && can_expression_types_be_identical(
                context.codebase,
                &TUnion::from_atomic(TAtomic::Object(TObject::Named(first.clone()))),
                &TUnion::from_atomic(TAtomic::Object(TObject::Named(second.clone()))),
                true,
                false,
            ))
}

/// Pun: [`named_objects_can_intersect`], with an enum beside a class that can't be found.
fn atomic_objects_can_intersect<A>(context: &Context<'_, '_, A>, first: &TAtomic, second: &TAtomic) -> bool
where
    A: Arena,
{
    match (first, second) {
        (TAtomic::Object(TObject::Named(first)), TAtomic::Object(TObject::Named(second))) => {
            named_objects_can_intersect(context, first, second)
        }
        (TAtomic::Object(TObject::Named(named)), TAtomic::Object(TObject::Enum(_)))
        | (TAtomic::Object(TObject::Enum(_)), TAtomic::Object(TObject::Named(named))) => {
            !context.codebase.class_like_exists(named.name.as_bytes())
        }
        _ => false,
    }
}

/// Pun: whether `child` is an instance of `parent` for `CodebaseMetadata::is_instance_of()` only through its
/// `require_extends` / `require_implements`, not through its real ancestry.
fn only_required_by(codebase: &CodebaseMetadata, child: &TNamedObject, parent: &TNamedObject) -> bool {
    let parent_name = mago_word::ascii_lowercase_word(parent.name.as_bytes());
    let Some(metadata) = codebase.get_class_like(child.name.as_bytes()) else {
        return false;
    };
    (metadata.require_extends.contains(&parent_name) || metadata.require_implements.contains(&parent_name))
        && metadata.name != parent_name
        && !metadata.all_parent_classes.contains(&parent_name)
        && !metadata.all_parent_interfaces.contains(&parent_name)
        && !metadata.used_traits.contains(&parent_name)
}

/// Pun: whether `sub` (a plain object, or a class string of one) is contained by the intersection `sup` only because
/// `sub` requires a member of `sup`, so `Seoable` (`@phpstan-require-extends Model`) narrowing `Model&Seoable` stays
/// `Model&Seoable` instead of dropping the model.
fn contained_only_through_requirement(codebase: &CodebaseMetadata, sub: &TAtomic, sup: &TAtomic) -> bool {
    match (sub, sup) {
        (
            TAtomic::Scalar(TScalar::ClassLikeString(TClassLikeString::OfType { constraint: sub, .. })),
            TAtomic::Scalar(TScalar::ClassLikeString(TClassLikeString::OfType { constraint: sup, .. })),
        ) => contained_only_through_requirement(codebase, sub, sup),
        (TAtomic::Object(TObject::Named(sub)), TAtomic::Object(TObject::Named(sup))) => {
            let Some(members) = sup.intersection_types.as_deref() else {
                return false;
            };
            sub.intersection_types.is_none()
                && (only_required_by(codebase, sub, sup)
                    || members.iter().any(
                        |member| matches!(member, TAtomic::Object(TObject::Named(member)) if only_required_by(codebase, sub, member)),
                    ))
        }
        _ => false,
    }
}

pub(crate) fn narrow_class_string_kind<A>(
    context: &Context<'_, '_, A>,
    kind: TClassLikeStringKind,
    asserted: TClassLikeStringKind,
    constraint: &TAtomic,
) -> TClassLikeStringKind
where
    A: Arena,
{
    if kind == TClassLikeStringKind::Class
        && asserted == TClassLikeStringKind::Class
        && let TAtomic::Object(TObject::Named(named)) = constraint
        && context.codebase.interface_exists(named.name.as_bytes())
    {
        TClassLikeStringKind::ClassOrEnum
    } else {
        asserted
    }
}

/// Pun: `first&second`, with a class that exists before one that can't be found, so that its members are found.
fn intersection_of_objects<A>(context: &Context<'_, '_, A>, first: &TAtomic, second: &TAtomic) -> TAtomic
where
    A: Arena,
{
    let exists = |atomic: &TAtomic| {
        matches!(atomic, TAtomic::Object(TObject::Named(named))
            if context.codebase.class_like_exists(named.name.as_bytes()))
    };
    let (root, part) = if !exists(first) && exists(second) { (second, first) } else { (first, second) };
    let mut intersection = root.clone();
    intersection.add_intersection_type(part.clone());

    intersection
}

/// Pun: a class that can't be found stays an unresolved reference in a declared type, while `instanceof` names it as an
/// object. This is the object form of such a reference.
fn missing_class_as_object(atomic: &TAtomic) -> Option<TAtomic> {
    let TAtomic::Reference(TReference::Symbol { name, parameters, variances, intersection_types }) = atomic else {
        return None;
    };

    let mut object = TNamedObject::new(*name)
        .with_type_parameters(parameters.clone())
        .with_variances(variances.as_deref().cloned());
    for part in intersection_types.iter().flat_map(|parts| parts.iter()) {
        object.add_intersection_type(missing_class_as_object(part).unwrap_or_else(|| part.clone()));
    }

    Some(TAtomic::Object(TObject::Named(object)))
}

/// Pun: whether `reference` is a missing class and `other` an object type that doesn't name that same class.
fn is_missing_class_beside_object(reference: &TAtomic, other: &TAtomic) -> bool {
    let TAtomic::Reference(TReference::Symbol { name, .. }) = reference else {
        return false;
    };

    match other {
        TAtomic::Object(TObject::Named(TNamedObject { name: other_name, .. }))
        | TAtomic::Reference(TReference::Symbol { name: other_name, .. }) => {
            !name.as_bytes().eq_ignore_ascii_case(other_name.as_bytes())
        }
        TAtomic::Object(_) | TAtomic::GenericParameter(_) => true,
        _ => false,
    }
}

pub(crate) fn intersect_atomic_with_atomic<A>(
    context: &mut Context<'_, '_, A>,
    first_type: &TAtomic,
    second_type: &TAtomic,
) -> Option<TAtomic>
where
    A: Arena,
{
    let first_object = is_missing_class_beside_object(first_type, second_type)
        .then(|| missing_class_as_object(first_type))
        .flatten();
    let second_object = is_missing_class_beside_object(second_type, first_type)
        .then(|| missing_class_as_object(second_type))
        .flatten();
    let first_type = first_object.as_ref().unwrap_or(first_type);
    let second_type = second_object.as_ref().unwrap_or(second_type);

    if let (
        TAtomic::Scalar(TScalar::ClassLikeString(TClassLikeString::Generic {
            kind,
            parameter_name,
            defining_entity,
            constraint,
        })),
        TAtomic::Scalar(TScalar::ClassLikeString(TClassLikeString::OfType { constraint: other_constraint, .. })),
    ) = (first_type, second_type)
    {
        let narrowed_constraint = intersect_atomic_with_atomic(context, constraint, other_constraint)?;

        return Some(TAtomic::Scalar(TScalar::ClassLikeString(TClassLikeString::generic(
            *kind,
            *parameter_name,
            *defining_entity,
            narrowed_constraint,
        ))));
    }

    // `class_exists()` and its siblings narrow a template's class-string to that kind.
    if let (
        TAtomic::Scalar(TScalar::ClassLikeString(TClassLikeString::Generic {
            kind,
            parameter_name,
            defining_entity,
            constraint,
        })),
        TAtomic::Scalar(TScalar::ClassLikeString(TClassLikeString::Any { kind: other_kind })),
    )
    | (
        TAtomic::Scalar(TScalar::ClassLikeString(TClassLikeString::Any { kind: other_kind })),
        TAtomic::Scalar(TScalar::ClassLikeString(TClassLikeString::Generic {
            kind,
            parameter_name,
            defining_entity,
            constraint,
        })),
    ) = (first_type, second_type)
        && (*kind == TClassLikeStringKind::Class || kind == other_kind)
    {
        return Some(TAtomic::Scalar(TScalar::ClassLikeString(TClassLikeString::generic(
            narrow_class_string_kind(context, *kind, *other_kind, constraint),
            *parameter_name,
            *defining_entity,
            constraint.as_ref().clone(),
        ))));
    }

    // Pun: a `class-string<mixed>` that `class_exists()` takes is a plain `class-string`
    if let (
        TAtomic::Scalar(TScalar::ClassLikeString(TClassLikeString::OfType { constraint, .. })),
        TAtomic::Scalar(TScalar::ClassLikeString(TClassLikeString::Any { .. })),
    ) = (first_type, second_type)
        && constraint.is_mixed()
    {
        return Some(second_type.clone());
    }

    if let (
        TAtomic::Scalar(TScalar::ClassLikeString(TClassLikeString::OfType { kind, constraint })),
        TAtomic::Scalar(TScalar::ClassLikeString(TClassLikeString::Any { kind: other_kind })),
    ) = (first_type, second_type)
        && narrow_class_string_kind(context, *kind, *other_kind, constraint) == TClassLikeStringKind::ClassOrEnum
    {
        return Some(TAtomic::Scalar(TScalar::ClassLikeString(TClassLikeString::OfType {
            kind: TClassLikeStringKind::ClassOrEnum,
            constraint: Arc::clone(constraint),
        })));
    }

    // A literal passes `class_exists()` and its siblings only when it names a class-like.
    // Pun: PHPStan's ClassExistsFunctionTypeSpecifyingExtension checks the kind for `enum_exists()` alone, and the
    // literal stays the string it was, a leading backslash included.
    if let (
        TAtomic::Scalar(TScalar::String(string)),
        TAtomic::Scalar(TScalar::ClassLikeString(TClassLikeString::Any { kind })),
    )
    | (
        TAtomic::Scalar(TScalar::ClassLikeString(TClassLikeString::Any { kind })),
        TAtomic::Scalar(TScalar::String(string)),
    ) = (first_type, second_type)
        && let Some(name) = string.get_known_literal_value()
    {
        let metadata = context.codebase.get_class_like(name.strip_prefix(b"\\").unwrap_or(name))?;
        let is_kind = !matches!(kind, TClassLikeStringKind::Enum) || metadata.kind.is_enum();

        return is_kind.then(|| TAtomic::Scalar(TScalar::String(string.clone())));
    }

    // `enum-string` narrowed to `class-string<C>` names an enum that is a `C`.
    if let (
        TAtomic::Scalar(TScalar::ClassLikeString(TClassLikeString::Any { kind: TClassLikeStringKind::Enum })),
        TAtomic::Scalar(TScalar::ClassLikeString(TClassLikeString::OfType { constraint, .. })),
    )
    | (
        TAtomic::Scalar(TScalar::ClassLikeString(TClassLikeString::OfType { constraint, .. })),
        TAtomic::Scalar(TScalar::ClassLikeString(TClassLikeString::Any { kind: TClassLikeStringKind::Enum })),
    ) = (first_type, second_type)
    {
        return Some(TAtomic::Scalar(TScalar::ClassLikeString(TClassLikeString::OfType {
            kind: TClassLikeStringKind::Enum,
            constraint: Arc::clone(constraint),
        })));
    }

    let specialized_second_type;
    let second_type = if let (TAtomic::Object(TObject::Named(ancestor)), TAtomic::Object(TObject::Named(descendant))) =
        (first_type, second_type)
        && let Some(specialized) = specialize_from_ancestor(context.codebase, descendant, ancestor)
    {
        specialized_second_type = TAtomic::Object(TObject::Named(specialized));
        &specialized_second_type
    } else {
        second_type
    };

    // Pun: `@phpstan-require-extends` / `@phpstan-require-implements` make no subtype in PHPStan (ObjectType's
    // isSuperTypeOf() reads the real ancestry), so a class narrowed by an interface that only requires it is their
    // intersection, `Model&Seoable`, not the interface alone.
    if let (TAtomic::Object(TObject::Named(first_object)), TAtomic::Object(TObject::Named(second_object))) =
        (first_type, second_type)
        && first_object.intersection_types.is_none()
        && second_object.intersection_types.is_none()
        && (only_required_by(context.codebase, second_object, first_object)
            || only_required_by(context.codebase, first_object, second_object))
    {
        let mut intersection = first_type.clone();
        intersection.add_intersection_type(second_type.clone());

        return Some(intersection);
    }

    // Pun: nor does a parent that can't be found: `Missing` narrowed to its subclass `Known` is `Known&Missing`.
    if let (TAtomic::Object(TObject::Named(first_object)), TAtomic::Object(TObject::Named(second_object))) =
        (first_type, second_type)
        && !first_object.name.as_bytes().eq_ignore_ascii_case(second_object.name.as_bytes())
        && first_object.intersection_types.is_none()
        && second_object.intersection_types.is_none()
        && (!context.codebase.class_like_exists(first_object.name.as_bytes())
            || !context.codebase.class_like_exists(second_object.name.as_bytes()))
    {
        return Some(intersection_of_objects(context, first_type, second_type));
    }

    // Pun: the same for class strings, so `class-string<Model>` narrowed by `is_a($class, Commentable::class, true)`
    // is `class-string<Model&Commentable>`.
    if let (
        TAtomic::Scalar(TScalar::ClassLikeString(TClassLikeString::OfType { kind, constraint })),
        TAtomic::Scalar(TScalar::ClassLikeString(TClassLikeString::OfType { constraint: other_constraint, .. })),
    ) = (first_type, second_type)
        && let (TAtomic::Object(TObject::Named(first_object)), TAtomic::Object(TObject::Named(second_object))) =
            (constraint.as_ref(), other_constraint.as_ref())
        && first_object.intersection_types.is_none()
        && second_object.intersection_types.is_none()
        && (only_required_by(context.codebase, second_object, first_object)
            || only_required_by(context.codebase, first_object, second_object))
    {
        let mut intersection = constraint.as_ref().clone();
        intersection.add_intersection_type(other_constraint.as_ref().clone());

        return Some(TAtomic::Scalar(TScalar::ClassLikeString(TClassLikeString::of_type(*kind, intersection))));
    }

    // Pun: `$this` and `static` narrowed by their own class or an ancestor stay `$this` and `static`, as in PHPStan.
    // Mago 1.61 asserts `instanceof self` as the plain class, which the check below also finds containing `$this`.
    if let (TAtomic::Object(TObject::Named(first_object)), TAtomic::Object(TObject::Named(second_object))) =
        (first_type, second_type)
        && first_object.is_static
        && !second_object.is_static
    {
        let mut atomic_comparison_results = ComparisonResult::new();
        if atomic_comparator::is_contained_by(
            context.codebase,
            first_type,
            second_type,
            false,
            &mut atomic_comparison_results,
        ) && !atomic_comparison_results.is_only_accepted
        {
            let first_type = atomic_comparison_results.replacement_atomic_type.unwrap_or_else(|| first_type.clone());

            return intersect_contained_atomic_with_another(
                context,
                second_type,
                &first_type,
                atomic_comparison_results.type_coerced.unwrap_or(false),
            );
        }
    }

    let mut atomic_comparison_results = ComparisonResult::new();
    if atomic_comparator::is_contained_by(
        context.codebase,
        second_type,
        first_type,
        true,
        &mut atomic_comparison_results,
    ) && !atomic_comparison_results.is_only_accepted
        && !contained_only_through_requirement(context.codebase, second_type, first_type)
    {
        if matches!(first_type, TAtomic::Object(TObject::Named(named)) if named.get_type_parameters().is_some_and(|parameters| parameters.iter().any(TUnion::has_template_types)))
            && atomic_comparator::is_contained(context.codebase, first_type, second_type)
        {
            return Some(first_type.clone());
        }

        return intersect_contained_atomic_with_another(
            context,
            first_type,
            second_type,
            atomic_comparison_results.type_coerced.unwrap_or(false),
        );
    }

    atomic_comparison_results = ComparisonResult::new();
    if atomic_comparator::is_contained_by(
        context.codebase,
        first_type,
        second_type,
        false,
        &mut atomic_comparison_results,
    ) && !atomic_comparison_results.is_only_accepted
    {
        return intersect_contained_atomic_with_another(
            context,
            second_type,
            first_type,
            atomic_comparison_results.type_coerced.unwrap_or(false),
        );
    }

    if let Some(string) = first_type.intersect_strings(second_type) {
        return Some(string);
    }

    if let TAtomic::Variable { .. } = first_type {
        return Some(first_type.clone());
    }

    if let TAtomic::Variable { .. } = second_type {
        return Some(second_type.clone());
    }

    if matches!(second_type, TAtomic::Callable(_)) {
        return intersect_atomic_with_callable(context, first_type, second_type);
    }

    if matches!(first_type, TAtomic::Callable(_)) {
        return intersect_atomic_with_callable(context, second_type, first_type);
    }

    if let Some(intersections) = first_type.get_intersection_types().filter(|types| !types.is_empty()) {
        let mut bare_type = first_type.clone();
        if let Some(types) = bare_type.get_intersection_types_mut() {
            types.clear();
        }
        // Pun: an array's intersection is its `callable` conjunct, which has no mutable intersection list.
        match &mut bare_type {
            TAtomic::Array(TArray::Keyed(array)) => array.callable = None,
            TAtomic::Array(TArray::List(array)) => array.callable = None,
            _ => {}
        }

        let mut narrowed_type = intersect_atomic_with_atomic(context, &bare_type, second_type)?;
        for intersection in intersections {
            let missing_class = missing_class_as_object(intersection);
            let intersection = missing_class.as_ref().unwrap_or(intersection);
            if atomic_comparator::is_contained(context.codebase, &narrowed_type, intersection) {
                continue;
            }

            if !atomic_objects_can_intersect(context, &narrowed_type, intersection)
                || narrowed_type.get_intersection_types().unwrap_or_default().iter().any(|part| {
                    matches!(part, TAtomic::Object(TObject::Named(_) | TObject::Enum(_)))
                        && !atomic_objects_can_intersect(context, part, intersection)
                })
            {
                return None;
            }

            narrowed_type.add_intersection_type(intersection.clone());
        }

        return Some(narrowed_type);
    }

    match (first_type, second_type) {
        (
            TAtomic::Object(TObject::WithProperties(first_shape)),
            TAtomic::Object(TObject::WithProperties(second_shape)),
        ) => {
            return intersect_object_shapes(context, first_shape, second_shape);
        }
        (reference @ TAtomic::Reference(TReference::Symbol { name, .. }), TAtomic::Object(TObject::Named(named)))
        | (TAtomic::Object(TObject::Named(named)), reference @ TAtomic::Reference(TReference::Symbol { name, .. }))
            if name.as_bytes().eq_ignore_ascii_case(named.get_name().as_bytes()) =>
        {
            return Some(reference.clone());
        }
        (enum_object @ TAtomic::Object(TObject::Enum(_)), TAtomic::Object(TObject::WithProperties(_)))
        | (TAtomic::Object(TObject::WithProperties(_)), enum_object @ TAtomic::Object(TObject::Enum(_)))
            if can_expression_types_be_identical(
                context.codebase,
                &TUnion::from_atomic(first_type.clone()),
                &TUnion::from_atomic(second_type.clone()),
                true,
                false,
            ) =>
        {
            return Some(enum_object.clone());
        }
        (TAtomic::Object(TObject::Named(named_object)), shape @ TAtomic::Object(TObject::WithProperties(_)))
        | (shape @ TAtomic::Object(TObject::WithProperties(_)), TAtomic::Object(TObject::Named(named_object)))
            if named_object.name.as_bytes().eq_ignore_ascii_case(b"stdClass")
                || can_expression_types_be_identical(
                    context.codebase,
                    &TUnion::from_atomic(first_type.clone()),
                    &TUnion::from_atomic(second_type.clone()),
                    true,
                    false,
                ) =>
        {
            let mut object = TAtomic::Object(TObject::Named(named_object.clone()));
            object.add_intersection_type(shape.clone());

            return Some(object);
        }
        (
            TAtomic::Object(TObject::Named(named_object)),
            structural @ TAtomic::Object(TObject::HasMethod(_) | TObject::HasProperty(_)),
        )
        | (
            structural @ TAtomic::Object(TObject::HasMethod(_) | TObject::HasProperty(_)),
            TAtomic::Object(TObject::Named(named_object)),
        ) => {
            let name = named_object.get_name();
            let is_final = context.codebase.get_class_like(name.as_bytes()).is_some_and(|class| class.flags.is_final());
            let lacks_member = match structural {
                TAtomic::Object(TObject::HasMethod(has_method)) => {
                    !context.codebase.method_exists(name.as_bytes(), has_method.method.as_bytes())
                }
                TAtomic::Object(TObject::HasProperty(has_property)) => {
                    !context.codebase.property_exists(name.as_bytes(), has_property.property.as_bytes())
                }
                _ => false,
            };

            if is_final && lacks_member {
                return None;
            }

            let mut object = TAtomic::Object(TObject::Named(named_object.clone()));
            object.add_intersection_type(structural.clone());

            return Some(object);
        }
        (named @ TAtomic::Object(TObject::Named(_)), enum_object @ TAtomic::Object(TObject::Enum(_)))
        | (enum_object @ TAtomic::Object(TObject::Enum(_)), named @ TAtomic::Object(TObject::Named(_)))
            if atomic_objects_can_intersect(context, named, enum_object) =>
        {
            let mut object = named.clone();
            object.add_intersection_type(enum_object.clone());

            return Some(object);
        }
        (TAtomic::Object(TObject::Enum(first_enum)), TAtomic::Object(TObject::Enum(second_enum))) => {
            if context.codebase.is_instance_of(first_enum.name.as_bytes(), second_enum.name.as_bytes())
                && first_enum.case == second_enum.case
            {
                return Some(first_type.clone());
            }

            return None;
        }
        (TAtomic::Object(TObject::Named(first_object)), TAtomic::Object(TObject::Named(second_object))) => {
            let first_name = first_object.get_name();
            let second_name = second_object.get_name();
            if first_name.as_bytes().eq_ignore_ascii_case(second_name.as_bytes()) {
                let (Some(first_parameters), Some(second_parameters)) =
                    (first_object.get_type_parameters(), second_object.get_type_parameters())
                else {
                    let mut intersection =
                        if second_object.get_type_parameters().is_some() { second_object } else { first_object }
                            .clone();
                    intersection.is_static |= first_object.is_static || second_object.is_static;

                    return Some(TAtomic::Object(TObject::Named(intersection)));
                };

                if first_parameters.len() != second_parameters.len() {
                    return Some(first_type.clone());
                }

                let parameters = first_parameters
                    .iter()
                    .zip(second_parameters)
                    .map(|(first, second)| intersect_union_with_union(context, first, second))
                    .collect::<Option<Vec<_>>>()?;

                return Some(TAtomic::Object(TObject::Named(
                    first_object.clone().with_type_parameters(Some(parameters)),
                )));
            }

            if named_objects_can_intersect(context, first_object, second_object) {
                return Some(intersection_of_objects(context, first_type, second_type));
            }

            // Pun: `File~RemoteDocument` narrowed to `Document` keeps the exclusion, as in
            // PHPStan's TypeCombinator::intersect() (mago-codex's PATCHES.md).
            if (first_object.subtracted_type.is_some() || second_object.subtracted_type.is_some())
                && !first_object.has_intersection_types()
                && !second_object.has_intersection_types()
            {
                return intersect_union_types(
                    &TUnion::from_atomic(first_type.clone()),
                    &TUnion::from_atomic(second_type.clone()),
                    context.codebase,
                )
                .map(|narrowed| narrowed.get_single_owned());
            }
        }
        (
            TAtomic::Scalar(TScalar::ClassLikeString(TClassLikeString::OfType { kind, constraint })),
            TAtomic::Scalar(TScalar::ClassLikeString(TClassLikeString::OfType {
                constraint: other_constraint, ..
            })),
        ) => {
            let narrowed_constraint = intersect_atomic_with_atomic(context, constraint, other_constraint)?;

            return Some(TAtomic::Scalar(TScalar::ClassLikeString(TClassLikeString::of_type(
                *kind,
                narrowed_constraint,
            ))));
        }
        (TAtomic::Scalar(TScalar::String(string)), class_string @ TAtomic::Scalar(TScalar::ClassLikeString(_)))
        | (class_string @ TAtomic::Scalar(TScalar::ClassLikeString(_)), TAtomic::Scalar(TScalar::String(string)))
            if string.is_unspecified_literal() && !string.is_numeric =>
        {
            return Some(class_string.clone());
        }
        (TAtomic::Array(TArray::Keyed(first_array)), TAtomic::Array(TArray::Keyed(second_array))) => {
            return intersect_keyed_arrays(context, first_array, second_array);
        }
        (TAtomic::Array(TArray::List(first_list)), TAtomic::Array(TArray::List(second_list))) => {
            return intersect_list_arrays(context, first_list, second_list);
        }
        (TAtomic::Array(TArray::Keyed(keyed)), TAtomic::Array(TArray::List(list)))
        | (TAtomic::Array(TArray::List(list)), TAtomic::Array(TArray::Keyed(keyed)))
            if keyed.known_items.is_some()
                && keyed
                    .parameters
                    .as_ref()
                    .is_none_or(|(key, _)| !key.has_int() && !key.has_array_key() && !key.has_mixed()) =>
        {
            let known_items = keyed.get_known_items()?;

            return match list_of_sealed_shape(known_items, keyed.non_empty)? {
                TAtomic::Array(TArray::List(shape_list)) => intersect_list_arrays(context, &shape_list, list),
                empty_array => Some(empty_array),
            };
        }
        (TAtomic::Array(TArray::Keyed(keyed)), TAtomic::Array(TArray::List(list)))
        | (TAtomic::Array(TArray::List(list)), TAtomic::Array(TArray::Keyed(keyed)))
            if let (Some(known_items), Some((_, rest_value))) =
                (keyed.get_known_items(), keyed.parameters.as_ref()) =>
        {
            if known_items.iter().any(|(key, (optional, _))| !optional && !matches!(key, ArrayKey::Integer(_))) {
                return None;
            }

            let values = known_items
                .iter()
                .filter(|(key, _)| matches!(key, ArrayKey::Integer(_)))
                .flat_map(|(_, (_, value))| value.types.iter().cloned())
                .chain(rest_value.types.iter().cloned())
                .collect();
            let value = TUnion::from_vec(combiner::combine(values, context.codebase, CombinerOptions::default()));
            let element_type = intersect_union_with_union(context, &value, &list.element_type)?;

            return Some(TAtomic::Array(TArray::List(TList {
                element_type: Arc::new(element_type),
                known_elements: None,
                known_count: None,
                non_empty: keyed.non_empty || list.non_empty,
                callable: None,
            })));
        }
        (TAtomic::Array(TArray::Keyed(keyed)), TAtomic::Array(TArray::List(list)))
        | (TAtomic::Array(TArray::List(list)), TAtomic::Array(TArray::Keyed(keyed)))
            if !keyed.non_empty
                && !list.non_empty
                && keyed.known_items.is_none()
                && keyed.parameters.as_ref().is_some_and(|(key, _)| !key.has_int() && !key.has_mixed()) =>
        {
            return Some(TAtomic::Array(TArray::Keyed(TKeyedArray::new())));
        }
        (TAtomic::Array(TArray::Keyed(keyed)), TAtomic::Array(TArray::List(list)))
        | (TAtomic::Array(TArray::List(list)), TAtomic::Array(TArray::Keyed(keyed)))
            if keyed.known_items.is_none()
                && keyed
                    .parameters
                    .as_ref()
                    .is_some_and(|(key, _)| key.has_int() || key.has_array_key() || key.has_mixed()) =>
        {
            let (_, value) = keyed.parameters.as_ref()?;
            let Some(elements) = list.known_elements.as_ref() else {
                let element_type = intersect_union_with_union(context, value, &list.element_type)?;

                return Some(TAtomic::Array(TArray::List(TList {
                    element_type: Arc::new(element_type),
                    known_elements: None,
                    known_count: list.known_count,
                    non_empty: keyed.non_empty || list.non_empty,
                    callable: list.callable.clone(),
                })));
            };

            let mut known_elements = BTreeMap::new();
            let mut truncated = false;
            for (index, (optional, element)) in elements.iter() {
                match intersect_union_with_union(context, value, element) {
                    Some(element) if !element.is_never() => {
                        known_elements.insert(*index, (*optional, element));
                    }
                    _ if *optional => {
                        truncated = true;
                        break;
                    }
                    _ => return None,
                }
            }

            let element_type = if truncated || list.element_type.is_never() {
                get_never()
            } else {
                intersect_union_with_union(context, value, &list.element_type).unwrap_or_else(get_never)
            };

            if known_elements.is_empty() && element_type.is_never() {
                return (!keyed.non_empty && !list.non_empty)
                    .then(|| TAtomic::Array(TArray::Keyed(TKeyedArray::new())));
            }

            return Some(TAtomic::Array(TArray::List(TList {
                element_type: Arc::new(element_type),
                non_empty: keyed.non_empty || list.non_empty,
                callable: list.callable.clone(),
                known_elements: (!known_elements.is_empty()).then(|| Arc::new(known_elements)),
                known_count: None,
            })));
        }
        // Two templates can hold the same value where their bounds overlap.
        (TAtomic::GenericParameter(first), TAtomic::GenericParameter(second))
            if first.parameter_name != second.parameter_name || first.defining_entity != second.defining_entity =>
        {
            let overlap = intersect_union_with_union(context, &first.constraint, &second.constraint)?;
            if overlap.is_never() {
                return None;
            }

            let mut narrowed = first.clone();
            narrowed.constraint = Arc::new(overlap);

            return Some(TAtomic::GenericParameter(narrowed));
        }
        (TAtomic::GenericParameter(TGenericParameter { constraint, .. }), TAtomic::Object(TObject::Named(_))) => {
            let new_as = intersect_union_with_atomic(context, constraint, second_type);

            if let Some(new_as) = new_as {
                let mut type_1_atomic = first_type.clone();

                if let TAtomic::GenericParameter(TGenericParameter { constraint, .. }) = &mut type_1_atomic {
                    *Arc::make_mut(constraint) = new_as;
                }

                return Some(type_1_atomic);
            }
        }
        (TAtomic::Object(TObject::Named(_)), TAtomic::GenericParameter(TGenericParameter { constraint, .. })) => {
            let new_as = intersect_union_with_atomic(context, constraint, first_type);

            if let Some(new_as) = new_as {
                let mut type_2_atomic = second_type.clone();

                if let TAtomic::GenericParameter(TGenericParameter { constraint, .. }) = &mut type_2_atomic {
                    *Arc::make_mut(constraint) = new_as;
                }

                return Some(type_2_atomic);
            }
        }
        (TAtomic::Iterable(iterable), object @ TAtomic::Object(TObject::Named(named_object)))
        | (object @ TAtomic::Object(TObject::Named(named_object)), TAtomic::Iterable(iterable))
            if object.is_traversable(context.codebase) =>
        {
            return intersect_traversable_with_iterable(context.codebase, named_object, iterable);
        }
        (TAtomic::Iterable(iterable), TAtomic::Object(TObject::Named(named_object)))
        | (TAtomic::Object(TObject::Named(named_object)), TAtomic::Iterable(iterable))
            if context.codebase.is_inheritable(named_object.name.as_bytes()) =>
        {
            let traversable =
                TAtomic::Object(TObject::Named(TNamedObject::new(word("Traversable")).with_type_parameters(Some(
                    vec![iterable.get_key_type().clone(), iterable.get_value_type().clone()],
                ))));

            let mut named_object = named_object.clone();
            named_object.intersection_types.get_or_insert_with(Default::default).push(traversable);

            return Some(TAtomic::Object(TObject::Named(named_object)));
        }
        (TAtomic::Array(array), TAtomic::Iterable(iterable)) | (TAtomic::Iterable(iterable), TAtomic::Array(array)) => {
            let iter_key = iterable.get_key_type();
            let iter_value = iterable.get_value_type();

            return Some(match array {
                TArray::List(list) => {
                    let narrowed_value = intersect_union_types(&list.element_type, iter_value, context.codebase)?;
                    let mut new_list = list.clone();
                    new_list.element_type = Arc::new(narrowed_value);
                    TAtomic::Array(TArray::List(new_list))
                }
                TArray::Keyed(keyed) => {
                    let default_key = mago_codex::ttype::get_arraykey();
                    let default_value = get_mixed();
                    let (array_key, array_value) = match keyed.parameters.as_ref() {
                        Some((k, v)) => (k.as_ref(), v.as_ref()),
                        None => (&default_key, &default_value),
                    };
                    let narrowed_key = intersect_union_types(array_key, iter_key, context.codebase)?;
                    let narrowed_value = intersect_union_types(array_value, iter_value, context.codebase)?;
                    let mut new_keyed = keyed.clone();
                    new_keyed.parameters = Some((Arc::new(narrowed_key), Arc::new(narrowed_value)));
                    TAtomic::Array(TArray::Keyed(new_keyed))
                }
            });
        }
        _ => (),
    }

    None
}

pub(crate) fn can_iterate_as(codebase: &CodebaseMetadata, atomic: &TAtomic, iterable: &TIterable) -> bool {
    let key_type = iterable.get_key_type();
    let value_type = iterable.get_value_type();
    if key_type.is_mixed() && value_type.is_mixed() {
        return true;
    }

    match atomic {
        TAtomic::Iterable(existing) => {
            can_expression_types_be_identical(codebase, existing.get_key_type(), key_type, true, false)
                && can_expression_types_be_identical(codebase, existing.get_value_type(), value_type, true, false)
        }
        TAtomic::Array(TArray::List(list)) if list.known_elements.is_none() => {
            can_expression_types_be_identical(codebase, &get_int(), key_type, true, false)
                && can_expression_types_be_identical(codebase, &list.element_type, value_type, true, false)
        }
        TAtomic::Array(TArray::Keyed(keyed)) if keyed.known_items.is_none() => {
            keyed.parameters.as_ref().is_none_or(|(existing_key_type, existing_value_type)| {
                can_expression_types_be_identical(codebase, existing_key_type, key_type, true, false)
                    && can_expression_types_be_identical(codebase, existing_value_type, value_type, true, false)
            })
        }
        TAtomic::Array(_) => {
            let Some((existing_key_type, existing_value_type)) = get_iterable_parameters(atomic, codebase) else {
                return true;
            };

            (existing_key_type.is_never() && existing_value_type.is_never())
                || (can_expression_types_be_identical(codebase, &existing_key_type, key_type, true, false)
                    && can_expression_types_be_identical(codebase, &existing_value_type, value_type, true, false))
        }
        TAtomic::Object(TObject::Named(object)) => {
            let Some(class_metadata) = codebase.get_class_like(object.name.as_bytes()) else {
                return true;
            };

            let traversable = word("traversable");
            [key_type, value_type].into_iter().enumerate().all(|(slot, iterated_type)| {
                iterated_type.is_mixed()
                    || get_iteration_type(object, class_metadata, traversable, slot).1.is_none_or(|existing_type| {
                        can_expression_types_be_identical(codebase, existing_type, iterated_type, true, false)
                    })
            })
        }
        _ => true,
    }
}

fn intersect_traversable_with_iterable(
    codebase: &CodebaseMetadata,
    object: &TNamedObject,
    iterable: &TIterable,
) -> Option<TAtomic> {
    let Some(class_metadata) = codebase.get_class_like(object.name.as_bytes()) else {
        return Some(TAtomic::Object(TObject::Named(object.clone())));
    };

    let traversable = word("traversable");
    let mut narrowed_parameters: Option<Vec<TUnion>> = None;
    for (slot, iterated_type) in [iterable.get_key_type(), iterable.get_value_type()].into_iter().enumerate() {
        if iterated_type.is_mixed() {
            continue;
        }

        let (index, existing_type) = get_iteration_type(object, class_metadata, traversable, slot);
        let Some(existing_type) = existing_type else {
            continue;
        };

        let refines_argument = object.get_type_parameters().is_none()
            || mago_codex::ttype::comparator::union_comparator::is_contained(codebase, iterated_type, existing_type);
        let (Some(index), true) = (index, refines_argument) else {
            if !can_expression_types_be_identical(codebase, existing_type, iterated_type, true, false) {
                return None;
            }

            continue;
        };

        let existing_type =
            narrowed_parameters.as_ref().and_then(|parameters| parameters.get(index)).unwrap_or(existing_type);
        let narrowed_type = intersect_union_types(existing_type, iterated_type, codebase)?;
        let parameters = narrowed_parameters.get_or_insert_with(|| match object.get_type_parameters() {
            Some(type_parameters) => type_parameters.to_vec(),
            None => class_metadata.template_types.values().map(|template| template.constraint.clone()).collect(),
        });

        parameters[index] = narrowed_type;
    }

    let Some(narrowed_parameters) = narrowed_parameters else {
        return Some(TAtomic::Object(TObject::Named(object.clone())));
    };

    Some(TAtomic::Object(TObject::Named(TNamedObject {
        name: object.name,
        type_parameters: Some(narrowed_parameters.into_boxed_slice()),
        variances: object.variances.clone(),
        is_static: object.is_static,
        is_this: object.is_this,
        is_exact: object.is_exact,
        intersection_types: object.intersection_types.clone(),
        subtracted_type: object.subtracted_type.clone(),
        remapped_parameters: object.remapped_parameters,
    })))
}

fn get_iteration_type<'meta>(
    object: &'meta TNamedObject,
    class_metadata: &'meta ClassLikeMetadata,
    traversable: Word,
    slot: usize,
) -> (Option<usize>, Option<&'meta TUnion>) {
    let index = if class_metadata.name == traversable {
        slot
    } else {
        let Some((_, bound_type)) = class_metadata
            .template_extended_parameters
            .get(&traversable)
            .and_then(|parameters| parameters.get_index(slot))
        else {
            return (None, None);
        };

        let Some(index) = get_bound_template_index(class_metadata, bound_type) else {
            return (None, (!bound_type.has_template()).then_some(bound_type));
        };

        index
    };

    let parameter = match object.get_type_parameters() {
        Some(type_parameters) => type_parameters.get(index),
        None => class_metadata.template_types.get_index(index).map(|(_, template)| &template.constraint),
    };

    (Some(index), parameter)
}

/// Gives a generic descendant named without type arguments the arguments its
/// ancestor carries, through the descendant's `@extends`/`@implements` mapping.
pub fn specialize_from_ancestor(
    codebase: &CodebaseMetadata,
    descendant: &TNamedObject,
    ancestor: &TNamedObject,
) -> Option<TNamedObject> {
    if descendant
        .type_parameters
        .as_ref()
        .is_some_and(|parameters| !parameters.iter().all(TUnion::from_unspecified_template))
    {
        return None;
    }

    let ancestor_arguments = ancestor.get_type_parameters()?;
    let descendant_metadata = codebase.get_class_like(descendant.name.as_bytes())?;
    if descendant_metadata.template_types.is_empty() {
        return None;
    }

    let ancestor_metadata = codebase.get_class_like(ancestor.name.as_bytes())?;
    let extended = descendant_metadata.template_extended_parameters.get(&ancestor_metadata.name)?;

    let mut arguments: Vec<TUnion> =
        descendant_metadata.template_types.values().map(|template| template.constraint.clone()).collect();
    let mut bound_templates = TemplateResult::default();
    let mut specialized = vec![false; arguments.len()];
    for ((template_name, _), argument) in ancestor_metadata.template_types.iter().zip(ancestor_arguments) {
        if let Some(bound) = extended.get(template_name)
            && let Some(index) = get_bound_template_index(descendant_metadata, bound)
            && mago_codex::ttype::comparator::union_comparator::is_contained(codebase, argument, &arguments[index])
        {
            arguments[index] = argument.clone();
            specialized[index] = true;
            if let Some((name, _)) = descendant_metadata.template_types.get_index(index) {
                bound_templates.add_lower_bound(
                    *name,
                    GenericParent::ClassLike(descendant_metadata.name),
                    argument.clone(),
                );
            }
        }
    }

    if !specialized.contains(&true) {
        return None;
    }

    for (argument, _) in arguments
        .iter_mut()
        .zip(&specialized)
        .filter(|(argument, specialized)| !**specialized && argument.has_template_types())
    {
        *argument = inferred_type_replacer::replace(argument, &bound_templates, codebase);
    }

    Some(TNamedObject { type_parameters: Some(arguments.into_boxed_slice()), ..descendant.clone() })
}

fn get_bound_template_index(class_metadata: &ClassLikeMetadata, bound_type: &TUnion) -> Option<usize> {
    if !bound_type.is_single() {
        return None;
    }

    let TAtomic::GenericParameter(TGenericParameter {
        parameter_name,
        defining_entity: GenericParent::ClassLike(defining_class),
        ..
    }) = bound_type.get_single()
    else {
        return None;
    };

    if *defining_class != class_metadata.name {
        return None;
    }

    class_metadata.get_template_index_for_name(*parameter_name)
}

fn intersect_atomic_with_callable<A>(
    context: &Context<'_, '_, A>,
    atomic: &TAtomic,
    callable: &TAtomic,
) -> Option<TAtomic>
where
    A: Arena,
{
    if let TAtomic::Scalar(TScalar::String(string)) = atomic {
        if string.get_known_literal_value().is_some()
            && !cast_atomic_to_callable(atomic, context.codebase, None).is_some_and(|callable| {
                match callable.as_ref() {
                    TCallable::Alias(FunctionLikeIdentifier::Function(name)) => {
                        context.codebase.function_exists(name.as_bytes())
                    }
                    TCallable::Alias(FunctionLikeIdentifier::Method(class, method)) => {
                        context.codebase.method_exists(class.as_bytes(), method.as_bytes())
                    }
                    _ => true,
                }
            })
        {
            return None;
        }

        return Some(TAtomic::Scalar(TScalar::String(string.as_callable())));
    }

    if cast_atomic_to_callable(atomic, context.codebase, None).is_some() {
        if matches!(atomic, TAtomic::Object(TObject::Named(object)) if object.get_name().as_bytes().eq_ignore_ascii_case(b"Closure"))
            && callable != get_mixed_callable().get_single()
        {
            let mut intersection = atomic.clone();
            intersection.add_intersection_type(callable.clone());
            return Some(intersection);
        }
        return Some(atomic.clone());
    }

    if !can_atomic_be_callable(atomic, context.codebase) {
        return None;
    }

    // Strings were handled above; every remaining potentially callable kind supports
    // concrete intersections (arrays, inheritable named objects, references and templates).
    let mut intersected = atomic.clone();
    intersected.add_intersection_type(callable.clone());
    Some(intersected)
}

fn intersect_list_arrays<A>(
    context: &mut Context<'_, '_, A>,
    first_list: &TList,
    second_list: &TList,
) -> Option<TAtomic>
where
    A: Arena,
{
    let element_type = intersect_union_with_union(context, &first_list.element_type, &second_list.element_type);
    let callable = match (&first_list.callable, &second_list.callable) {
        (Some(first), Some(second)) => Some(Arc::new(intersect_atomic_with_atomic(context, first, second)?)),
        (first, second) => first.clone().or_else(|| second.clone()),
    };

    match (first_list.known_elements.as_deref(), second_list.known_elements.as_deref()) {
        (Some(first_list_known_elements), Some(second_list_known_elements)) => {
            let mut second_list_known_elements = second_list_known_elements.clone();
            let mut absent_from = None;

            for (second_key, second_value) in &mut second_list_known_elements {
                let value = if let Some(first_value) = first_list_known_elements.get(second_key) {
                    second_value.0 = second_value.0 && first_value.0;
                    intersect_union_with_union(context, &first_value.1, &second_value.1)
                } else if first_list.element_type.is_never() {
                    None
                } else {
                    intersect_union_with_union(context, &first_list.element_type, &second_value.1)
                };

                match value {
                    Some(value) => second_value.1 = value,
                    None if second_value.0 => {
                        absent_from = Some(*second_key);
                        break;
                    }
                    None => return None,
                }
            }

            if let Some(absent_from) = absent_from {
                if second_list_known_elements.range(absent_from..).any(|(_, (optional, _))| !optional) {
                    return None;
                }

                second_list_known_elements.split_off(&absent_from);
            }

            if let Some(element_type) = element_type {
                let non_empty = first_list.non_empty
                    || second_list.non_empty
                    || second_list_known_elements.values().any(|(optional, _)| !optional);

                return Some(TAtomic::Array(TArray::List(TList {
                    callable,
                    known_elements: Some(second_list_known_elements.into()),
                    element_type: Arc::new(if absent_from.is_some() { get_never() } else { element_type }),
                    non_empty,
                    known_count: None,
                })));
            }

            None
        }
        (None, Some(second_known_elements)) => {
            let mut second_known_elements = second_known_elements.clone();

            for second_value in second_known_elements.values_mut() {
                second_value.1 = intersect_union_with_union(context, &second_value.1, &first_list.element_type)?;
            }

            if let Some(element_type) = element_type {
                return Some(TAtomic::Array(TArray::List(TList {
                    callable,
                    known_elements: Some(second_known_elements.into()),
                    element_type: Arc::new(element_type),
                    non_empty: false,
                    known_count: None,
                })));
            }

            None
        }
        (Some(first_known_elements), None) => {
            let mut first_known_elements = first_known_elements.clone();

            for first_value in first_known_elements.values_mut() {
                first_value.1 = intersect_union_with_union(context, &first_value.1, &second_list.element_type)?;
            }

            if let Some(element_type) = element_type {
                return Some(TAtomic::Array(TArray::List(TList {
                    callable,
                    known_elements: Some(first_known_elements.into()),
                    element_type: Arc::new(element_type),
                    non_empty: false,
                    known_count: None,
                })));
            }

            None
        }
        _ => {
            let non_empty = first_list.non_empty || second_list.non_empty;
            if let Some(element_type) = element_type {
                return Some(TAtomic::Array(TArray::List(TList {
                    callable,
                    known_elements: None,
                    element_type: Arc::new(element_type),
                    non_empty,
                    known_count: None,
                })));
            }

            (!non_empty).then(|| TAtomic::Array(TArray::Keyed(TKeyedArray::new())))
        }
    }
}

fn intersect_keyed_arrays<A>(
    context: &mut Context<'_, '_, A>,
    first_keyed_array: &TKeyedArray,
    second_keyed_array: &TKeyedArray,
) -> Option<TAtomic>
where
    A: Arena,
{
    let known_non_list = first_keyed_array.known_non_list || second_keyed_array.known_non_list;
    let callable = match (&first_keyed_array.callable, &second_keyed_array.callable) {
        (Some(first), Some(second)) => Some(Arc::new(intersect_atomic_with_atomic(context, first, second)?)),
        (first, second) => first.clone().or_else(|| second.clone()),
    };
    let non_empty = first_keyed_array.non_empty || second_keyed_array.non_empty;
    let parameters = match (&first_keyed_array.parameters, &second_keyed_array.parameters) {
        (Some(first_parameters), Some(second_parameters)) => {
            let key = intersect_union_with_union(context, &first_parameters.0, &second_parameters.0);
            let value = intersect_union_with_union(context, &first_parameters.1, &second_parameters.1);

            if let (Some(key), Some(value)) = (key, value) {
                Some((Arc::new(key), Arc::new(value)))
            } else if !non_empty && first_keyed_array.known_items.is_none() && second_keyed_array.known_items.is_none()
            {
                return Some(TAtomic::Array(TArray::Keyed(TKeyedArray::new())));
            } else {
                return None;
            }
        }
        _ => None,
    };

    match (&first_keyed_array.known_items, &second_keyed_array.known_items) {
        (Some(first_known_items), Some(second_known_items)) => {
            let mut intersected_items = KnownItems::default();

            for (second_key, second_value) in second_known_items.iter() {
                let (optional, value) = if let Some(first_value) = first_known_items.get(second_key) {
                    (
                        second_value.0 && first_value.0,
                        intersect_union_with_union(context, &first_value.1, &second_value.1),
                    )
                } else if let Some(first_parameters) = &first_keyed_array.parameters {
                    (
                        second_value.0,
                        intersect_union_with_union(context, &second_key.to_union(), &first_parameters.0)
                            .and_then(|_| intersect_union_with_union(context, &first_parameters.1, &second_value.1)),
                    )
                } else if second_value.0 {
                    continue;
                } else {
                    return None;
                };

                match value {
                    Some(value) => {
                        intersected_items.insert(*second_key, (optional, value));
                    }
                    None if optional => {}
                    None => return None,
                }
            }

            Some(TAtomic::Array(TArray::Keyed(TKeyedArray {
                callable,
                known_items: Some(intersected_items.into()),
                parameters,
                non_empty,
                known_non_list,
            })))
        }
        (None, Some(second_known_items)) => {
            let second_known_items = match &first_keyed_array.parameters {
                Some(first_parameters) => {
                    Arc::new(intersect_items_with_parameters(context, second_known_items, first_parameters)?)
                }
                None if second_keyed_array.parameters.is_none() && second_known_items.values().any(|(o, _)| !o) => {
                    return None;
                }
                None => Arc::clone(second_known_items),
            };

            Some(TAtomic::Array(TArray::Keyed(TKeyedArray {
                callable,
                known_items: Some(second_known_items),
                parameters,
                non_empty,
                known_non_list,
            })))
        }
        (Some(first_known_items), None) => {
            let first_known_items = match &second_keyed_array.parameters {
                Some(second_parameters) => {
                    Arc::new(intersect_items_with_parameters(context, first_known_items, second_parameters)?)
                }
                None if first_keyed_array.parameters.is_none() && first_known_items.values().any(|(o, _)| !o) => {
                    return None;
                }
                None => Arc::clone(first_known_items),
            };

            Some(TAtomic::Array(TArray::Keyed(TKeyedArray {
                callable,
                known_items: Some(first_known_items),
                parameters,
                non_empty,
                known_non_list,
            })))
        }
        _ => Some(TAtomic::Array(TArray::Keyed(TKeyedArray {
            callable,
            known_items: None,
            parameters,
            non_empty,
            known_non_list,
        }))),
    }
}

/// The known items of a shape that a general array with `parameters` can also hold: an item whose key or value the
/// general array cannot have is dropped when optional, and makes the intersection empty when required.
fn intersect_items_with_parameters<A>(
    context: &mut Context<'_, '_, A>,
    items: &KnownItems,
    parameters: &(Arc<TUnion>, Arc<TUnion>),
) -> Option<KnownItems>
where
    A: Arena,
{
    let mut intersected_items = KnownItems::default();
    for (key, (optional, value)) in items {
        let value = intersect_union_with_union(context, &key.to_union(), &parameters.0)
            .and_then(|_| intersect_union_with_union(context, value, &parameters.1));

        match value {
            Some(value) => {
                intersected_items.insert(*key, (*optional, value));
            }
            None if *optional => {}
            None => return None,
        }
    }

    Some(intersected_items)
}

pub(crate) fn intersect_union_with_union<A>(
    context: &mut Context<'_, '_, A>,
    type_1_param: &TUnion,
    type_2_param: &TUnion,
) -> Option<TUnion>
where
    A: Arena,
{
    match (type_1_param.is_single(), type_2_param.is_single()) {
        (true, true) => {
            intersect_atomic_with_atomic(context, type_1_param.get_single(), type_2_param.get_single()).map(wrap_atomic)
        }
        (false, true) => intersect_union_with_atomic(context, type_1_param, type_2_param.get_single()),
        (true, false) => intersect_union_with_atomic(context, type_2_param, type_1_param.get_single()),
        (false, false) => {
            if type_1_param == type_2_param {
                Some(type_1_param.clone())
            } else {
                let new_types = type_2_param
                    .types
                    .iter()
                    .flat_map(|t| {
                        intersect_union_with_atomic(context, type_1_param, t).unwrap_or(get_never()).types.into_owned()
                    })
                    .collect::<Vec<_>>();

                let combined_union =
                    TUnion::from_vec(combiner::combine(new_types, context.codebase, CombinerOptions::default()));

                if combined_union.is_never() { None } else { Some(combined_union) }
            }
        }
    }
}

fn intersect_contained_atomic_with_another<A>(
    context: &mut Context<'_, '_, A>,
    super_atomic: &TAtomic,
    sub_atomic: &TAtomic,
    generic_coercion: bool,
) -> Option<TAtomic>
where
    A: Arena,
{
    let TAtomic::Object(TObject::Named(named_object)) = sub_atomic else {
        if let TAtomic::Object(TObject::Enum(TEnum { case: Some(_), .. })) = sub_atomic {
            return intersect_generic_constraint_with_object(context, super_atomic, sub_atomic)
                .unwrap_or_else(|| Some(sub_atomic.clone()));
        }

        return Some(sub_atomic.clone());
    };

    if let TAtomic::Object(TObject::Named(super_named_object)) = super_atomic
        && super_named_object.is_static
        && !named_object.is_static
    {
        let mut late_static = named_object.clone();
        late_static.is_static = true;
        late_static.is_this = super_named_object.is_this;

        return intersect_contained_atomic_with_another(
            context,
            super_atomic,
            &TAtomic::Object(TObject::Named(late_static)),
            generic_coercion,
        );
    }

    if let TAtomic::Iterable(iterable) = super_atomic
        && named_object.get_type_parameters().is_none()
        && (named_object.name.as_bytes().eq_ignore_ascii_case(b"Iterator")
            || named_object.name.as_bytes().eq_ignore_ascii_case(b"IteratorAggregate")
            || named_object.name.as_bytes().eq_ignore_ascii_case(b"Traversable"))
    {
        return Some(TAtomic::Object(TObject::Named(
            named_object
                .clone()
                .with_type_parameters(Some(vec![iterable.get_key_type().clone(), iterable.get_value_type().clone()])),
        )));
    }

    if named_object.get_type_parameters().is_none() && sub_atomic.is_traversable(context.codebase) {
        let iterable = match super_atomic {
            TAtomic::Iterable(iterable) => Some(Cow::Borrowed(iterable)),
            TAtomic::Object(TObject::Named(super_named_object))
                if matches!(
                    super_named_object.name.to_ascii_lowercase().as_bytes(),
                    b"traversable" | b"iterator" | b"iteratoraggregate"
                ) =>
            {
                match super_named_object.get_type_parameters() {
                    Some([key, value]) => {
                        Some(Cow::Owned(TIterable::new(Arc::new(key.clone()), Arc::new(value.clone()))))
                    }
                    _ => None,
                }
            }
            _ => None,
        };

        if let Some(iterable) = iterable {
            return intersect_traversable_with_iterable(context.codebase, named_object, &iterable);
        }
    }

    if let TAtomic::Object(TObject::Named(super_named_object)) = super_atomic
        && super_named_object.get_name() == named_object.get_name()
    {
        let object_intersection = match named_object.get_type_parameters() {
            None if super_named_object.get_type_parameters().is_some() => Some(super_named_object.clone()),
            _ => None,
        };

        if let Some(mut object_intersection) = object_intersection {
            let resulting_atomic = TAtomic::Object(TObject::Named(
                if let Some(intersection_types) = named_object.get_intersection_types() {
                    for intersection_type in intersection_types.iter().cloned() {
                        object_intersection.add_intersection_type(intersection_type);
                    }

                    object_intersection
                } else {
                    object_intersection
                },
            ));

            return Some(resulting_atomic);
        }
    }

    if generic_coercion
        && named_object.get_type_parameters().is_none()
        && let TAtomic::Object(TObject::Named(super_named_object)) = super_atomic
        && let Some(super_type_parameters) = super_named_object.get_type_parameters()
    {
        return Some(TAtomic::Object(TObject::Named(
            TNamedObject::new(named_object.name).with_type_parameters(Some(super_type_parameters.to_vec())),
        )));
    }

    intersect_generic_constraint_with_object(context, super_atomic, sub_atomic)
        .unwrap_or_else(|| Some(sub_atomic.clone()))
}

fn intersect_generic_constraint_with_object<A>(
    context: &mut Context<'_, '_, A>,
    super_atomic: &TAtomic,
    sub_atomic: &TAtomic,
) -> Option<Option<TAtomic>>
where
    A: Arena,
{
    let TAtomic::GenericParameter(TGenericParameter { constraint, .. }) = super_atomic else {
        return None;
    };

    if !constraint.has_object_type() && !constraint.has_iterable() {
        return None;
    }

    let mut first_type_atomic = super_atomic.clone();
    if let TAtomic::GenericParameter(TGenericParameter { constraint: first_type_constraint, .. }) =
        &mut first_type_atomic
    {
        match intersect_union_with_atomic(context, constraint, sub_atomic) {
            Some(first_type_as) => *Arc::make_mut(first_type_constraint) = first_type_as,
            None => return Some(None),
        }
    }

    Some(Some(first_type_atomic))
}

fn get_missing_type(assertion: &Assertion, key: Option<&[u8]>, inside_loop: bool) -> TUnion {
    if matches!(assertion, Assertion::IsIsset | Assertion::IsEqualIsset) {
        return get_mixed_maybe_from_loop(inside_loop);
    }

    if matches!(assertion, Assertion::IsNotIsset | Assertion::ArrayKeyDoesNotExist) {
        if key.is_some_and(|key| key.contains(&b'[') || memchr::memmem::find(key, b"->").is_some()) {
            let mut mixed = get_mixed();
            mixed.set_possibly_undefined(true, None);

            return mixed;
        }

        return get_undefined_null();
    }

    if let Assertion::IsIdentical(atomic) | Assertion::IsType(atomic) = assertion {
        let mut atomic = atomic.clone();
        atomic.remove_placeholders();
        return wrap_atomic(atomic.clone());
    }

    get_mixed()
}

fn handle_literal_equality<A>(
    context: &mut Context<'_, '_, A>,
    assertion: &Assertion,
    assertion_type: &TAtomic,
    existing_var_type: &TUnion,
    key: Option<&[u8]>,
    old_var_type_atom: Word,
    span: Option<&Span>,
    negated: bool,
) -> TUnion
where
    A: Arena,
{
    match assertion_type {
        TAtomic::Scalar(TScalar::Integer(TInteger::Literal(i))) => handle_literal_equality_with_int(
            context,
            assertion,
            *i,
            existing_var_type,
            key,
            old_var_type_atom,
            span,
            negated,
        ),
        TAtomic::Scalar(TScalar::String(TString { literal: Some(TStringLiteral::Value(assertion_str)), .. })) => {
            handle_literal_equality_with_str(
                context,
                assertion,
                assertion_str.as_ref(),
                existing_var_type,
                key,
                old_var_type_atom,
                span,
                negated,
            )
        }
        TAtomic::Scalar(TScalar::Float(assertion_float))
            if let Some(assertion_float) = assertion_float.get_literal_value() =>
        {
            handle_literal_equality_with_float(
                context,
                assertion,
                assertion_float,
                existing_var_type,
                key,
                old_var_type_atom,
                span,
                negated,
            )
        }
        TAtomic::Scalar(TScalar::Bool(TBool { value: Some(assertion_bool) })) => handle_literal_equality_with_bool(
            context,
            assertion,
            *assertion_bool,
            existing_var_type,
            key,
            old_var_type_atom,
            span,
            negated,
        ),
        TAtomic::Scalar(TScalar::ClassLikeString(TClassLikeString::Literal { value })) => {
            handle_literal_equality_with_class_string(
                context,
                assertion,
                *value,
                existing_var_type,
                key,
                old_var_type_atom,
                span,
                negated,
            )
        }
        _ => {
            #[allow(clippy::unreachable)]
            {
                unreachable!("unexpected assertion type for literal equality: {:?}", assertion_type);
            }
        }
    }
}

fn handle_literal_equality_with_int<A>(
    context: &mut Context<'_, '_, A>,
    assertion: &Assertion,
    assertion_integer: i64,
    existing_var_type: &TUnion,
    key: Option<&[u8]>,
    old_var_type_atom: Word,
    span: Option<&Span>,
    negated: bool,
) -> TUnion
where
    A: Arena,
{
    let literal_asserted_type = TAtomic::Scalar(TScalar::Integer(TInteger::Literal(assertion_integer)));
    let is_loose_equality = matches!(assertion, Assertion::IsEqual(_));

    if existing_var_type.has_scalar()
        || existing_var_type.types.iter().any(|atomic| matches!(atomic, TAtomic::Scalar(TScalar::Numeric)))
        || existing_var_type.has_array_key()
        || existing_var_type.has_mixed()
    {
        return if is_loose_equality { existing_var_type.clone() } else { TUnion::from_atomic(literal_asserted_type) };
    }

    let mut acceptable_types = Vec::new();
    let mut did_remove_type = false;

    for existing_var_atomic_type in existing_var_type.types.as_ref() {
        match existing_var_atomic_type {
            TAtomic::Scalar(TScalar::Integer(TInteger::Literal(existing_int)))
                if *existing_int == assertion_integer =>
            {
                if existing_var_type.is_single()
                    && let Some(key) = &key
                    && let Some(span) = span
                {
                    trigger_issue_for_impossible(context, old_var_type_atom, key, assertion, true, negated, span);
                }

                acceptable_types.push(literal_asserted_type.clone());
            }
            TAtomic::Scalar(TScalar::Integer(integer)) if integer.contains(TInteger::Literal(assertion_integer)) => {
                acceptable_types.push(literal_asserted_type.clone());
            }
            TAtomic::Scalar(TScalar::Integer(_)) => {
                did_remove_type = true;
            }
            TAtomic::Scalar(TScalar::Float(TFloat::Literal(float_value)))
                if is_loose_equality && (*float_value == assertion_integer as f64) =>
            {
                acceptable_types.push(existing_var_atomic_type.clone());
            }
            TAtomic::Scalar(TScalar::Bool(TBool { value: Some(false) }))
                if is_loose_equality && assertion_integer == 0 =>
            {
                acceptable_types.push(existing_var_atomic_type.clone());
            }
            TAtomic::Scalar(TScalar::Bool(TBool { value: Some(true) }))
                if is_loose_equality && assertion_integer == 1 =>
            {
                acceptable_types.push(existing_var_atomic_type.clone());
            }
            TAtomic::Scalar(TScalar::String(TString {
                literal: Some(TStringLiteral::Value(string_value)), ..
            })) if is_loose_equality
                && (context.settings.version < PHPVersion::PHP80
                    || numeric_string_equals_int(string_value.as_bytes(), assertion_integer)) =>
            {
                acceptable_types.push(existing_var_atomic_type.clone());
            }
            TAtomic::Scalar(TScalar::Float(TFloat::Float | TFloat::Finite | TFloat::UnspecifiedLiteral))
                if is_loose_equality =>
            {
                // PHP compares the int as a float: the float is that value, or either zero for `0`.
                acceptable_types.push(if assertion_integer == 0 {
                    existing_var_atomic_type.clone()
                } else {
                    TAtomic::Scalar(TScalar::literal_float(assertion_integer as f64))
                });
            }
            TAtomic::Scalar(TScalar::String(string)) if is_loose_equality && !string.is_known_literal() => {
                acceptable_types.push(if context.settings.version < PHPVersion::PHP80 {
                    existing_var_atomic_type.clone()
                } else {
                    TAtomic::Scalar(TScalar::String(string.as_numeric(true)))
                });
            }
            TAtomic::Scalar(TScalar::Bool(TBool { value: None })) if is_loose_equality => {
                acceptable_types.push(existing_var_atomic_type.clone());
            }
            TAtomic::Null if is_loose_equality && assertion_integer == 0 => {
                acceptable_types.push(existing_var_atomic_type.clone());
            }
            TAtomic::Object(TObject::Enum(_)) => {
                did_remove_type = true;
            }
            TAtomic::Object(object)
                if is_loose_equality && (assertion_integer == 1 || compares_with_numbers(context.codebase, object)) =>
            {
                acceptable_types.push(existing_var_atomic_type.clone());
            }
            TAtomic::Resource(_) if is_loose_equality && assertion_integer >= 1 => {
                acceptable_types.push(existing_var_atomic_type.clone());
            }
            TAtomic::Callable(_) | TAtomic::Iterable(_) if is_loose_equality && assertion_integer == 1 => {
                acceptable_types.push(existing_var_atomic_type.clone());
            }
            TAtomic::GenericParameter(generic_parameter) => {
                did_remove_type = true;
                let get_int_literal = || TUnion::from_atomic(literal_asserted_type.clone());
                if let Some(atomic) = map_generic_constraint_or_else(generic_parameter, get_int_literal, |constraint| {
                    handle_literal_equality_with_int(
                        context,
                        assertion,
                        assertion_integer,
                        constraint,
                        None,
                        old_var_type_atom,
                        None,
                        negated,
                    )
                }) {
                    acceptable_types.push(atomic);
                }
            }
            _ => {
                did_remove_type = true;
            }
        }
    }

    if acceptable_types.is_empty()
        && let Some(key) = &key
        && let Some(span) = span
    {
        trigger_issue_for_impossible(context, old_var_type_atom, key, assertion, !did_remove_type, negated, span);
    }

    if !acceptable_types.is_empty() {
        return TUnion::from_vec(acceptable_types);
    }

    get_never()
}

/// Whether objects of this type compare with a number by value, rather than as `1` after a failed cast.
fn compares_with_numbers(codebase: &CodebaseMetadata, object: &TObject) -> bool {
    object.get_name().is_some_and(|name| {
        let name = name.as_bytes();

        [b"GMP".as_slice(), b"BcMath\\Number"]
            .iter()
            .any(|class| name.eq_ignore_ascii_case(class))
            || codebase.is_instance_of(name, b"SimpleXMLElement")
    })
}

fn handle_literal_equality_with_str<A>(
    context: &mut Context<'_, '_, A>,
    assertion: &Assertion,
    assertion_str_val: &[u8],
    existing_var_type: &TUnion,
    key: Option<&[u8]>,
    old_var_type_atom: Word,
    span: Option<&Span>,
    negated: bool,
) -> TUnion
where
    A: Arena,
{
    let literal_asserted_type = TAtomic::Scalar(TScalar::literal_string(word(assertion_str_val)));
    let is_loose_equality = matches!(assertion, Assertion::IsEqual(_));

    if existing_var_type.has_scalar() || existing_var_type.has_array_key() || existing_var_type.has_mixed() {
        return if is_loose_equality { existing_var_type.clone() } else { TUnion::from_atomic(literal_asserted_type) };
    }

    let mut acceptable_types = Vec::new();
    let mut did_remove_type = false;
    for existing_var_atomic_type in existing_var_type.types.as_ref() {
        match existing_var_atomic_type {
            TAtomic::Scalar(TScalar::String(TString { literal: None | Some(TStringLiteral::Unspecified), .. })) => {
                acceptable_types.push(if is_loose_equality && literal_asserted_type.is_numeric() {
                    existing_var_atomic_type.clone()
                } else {
                    literal_asserted_type.clone()
                });
            }
            TAtomic::Scalar(TScalar::String(TString {
                literal: Some(TStringLiteral::Value(existing_str)), ..
            })) if existing_str.as_bytes() == assertion_str_val => {
                if existing_var_type.is_single()
                    && let Some(key) = &key
                    && let Some(span) = span
                {
                    trigger_issue_for_impossible(context, old_var_type_atom, key, assertion, true, negated, span);
                }

                acceptable_types.push(literal_asserted_type.clone());
            }
            TAtomic::Scalar(_)
                if is_loose_equality
                    && scalars_can_be_identical_with_coercion(existing_var_atomic_type, &literal_asserted_type) =>
            {
                acceptable_types.push(existing_var_atomic_type.clone());
            }
            TAtomic::Null if is_loose_equality && assertion_str_val.is_empty() => {
                acceptable_types.push(existing_var_atomic_type.clone());
            }
            TAtomic::Scalar(TScalar::ClassLikeString(TClassLikeString::Literal { value })) => {
                if value.as_bytes() == assertion_str_val {
                    acceptable_types.push(existing_var_atomic_type.clone());
                } else {
                    did_remove_type = true;
                }
            }
            TAtomic::Scalar(TScalar::ClassLikeString(_)) => {
                if !is_valid_class_name(assertion_str_val) {
                    did_remove_type = true;
                    continue;
                }

                if !context.codebase.class_like_exists(assertion_str_val) {
                    acceptable_types.push(literal_asserted_type.clone());
                    continue;
                }

                let narrowed = handle_literal_equality_with_class_string(
                    context,
                    assertion,
                    word(assertion_str_val),
                    &TUnion::from_atomic(existing_var_atomic_type.clone()),
                    None,
                    old_var_type_atom,
                    None,
                    negated,
                );

                if narrowed.is_never() {
                    did_remove_type = true;
                } else {
                    acceptable_types.extend(narrowed.types.iter().cloned());
                }
            }
            TAtomic::GenericParameter(generic_parameter) => {
                did_remove_type = true;
                let get_string_literal = || TUnion::from_atomic(literal_asserted_type.clone());
                if let Some(atomic) =
                    map_generic_constraint_or_else(generic_parameter, get_string_literal, |constraint| {
                        handle_literal_equality_with_str(
                            context,
                            assertion,
                            assertion_str_val,
                            constraint,
                            None,
                            old_var_type_atom,
                            None,
                            negated,
                        )
                    })
                {
                    acceptable_types.push(atomic);
                }
            }
            // An object with `__toString()` can be loosely equal to a string.
            TAtomic::Object(TObject::Any) if is_loose_equality => {
                acceptable_types.push(existing_var_atomic_type.clone());
            }
            TAtomic::Object(TObject::Named(named_object))
                if is_loose_equality && context.codebase.method_exists(named_object.name.as_bytes(), b"__toString") =>
            {
                acceptable_types.push(existing_var_atomic_type.clone());
            }
            _ => {
                did_remove_type = true;
            }
        }
    }

    if acceptable_types.is_empty()
        && let Some(key) = &key
        && let Some(span) = span
    {
        trigger_issue_for_impossible(context, old_var_type_atom, key, assertion, !did_remove_type, negated, span);
    }

    if !acceptable_types.is_empty() {
        return TUnion::from_vec(acceptable_types);
    }

    get_never()
}

fn handle_literal_equality_with_class_string<A>(
    context: &mut Context<'_, '_, A>,
    assertion: &Assertion,
    assertion_class_string_val: Word,
    existing_var_type: &TUnion,
    key: Option<&[u8]>,
    old_var_type_atom: Word,
    span: Option<&Span>,
    negated: bool,
) -> TUnion
where
    A: Arena,
{
    let asserted_atomic =
        TAtomic::Scalar(TScalar::ClassLikeString(TClassLikeString::literal(assertion_class_string_val)));

    if existing_var_type.has_scalar() || existing_var_type.has_array_key() || existing_var_type.has_mixed() {
        return TUnion::from_atomic(asserted_atomic);
    }

    for existing_var_atomic_type in existing_var_type.types.as_ref() {
        match existing_var_atomic_type {
            TAtomic::Scalar(TScalar::String(TString { literal: None | Some(TStringLiteral::Unspecified), .. })) => {
                return TUnion::from_atomic(asserted_atomic);
            }
            TAtomic::Scalar(TScalar::ClassLikeString(class_like_string)) => {
                let constraint = match class_like_string {
                    TClassLikeString::Any { .. } | TClassLikeString::LiteralAny => {
                        return TUnion::from_atomic(asserted_atomic);
                    }
                    TClassLikeString::Literal { value } => {
                        if value == &assertion_class_string_val {
                            if existing_var_type.is_single()
                                && let Some(key) = &key
                                && let Some(span) = span
                            {
                                trigger_issue_for_impossible(
                                    context,
                                    old_var_type_atom,
                                    key,
                                    assertion,
                                    true,
                                    negated,
                                    span,
                                );
                            }

                            return TUnion::from_atomic(asserted_atomic);
                        }

                        continue;
                    }
                    TClassLikeString::Generic { constraint, .. } => constraint.as_ref(),
                    TClassLikeString::OfType { constraint, .. } => constraint.as_ref(),
                };

                let erased_constraint;
                let constraint = match constraint {
                    TAtomic::Object(TObject::Named(named)) if named.type_parameters.is_some() => {
                        erased_constraint = TAtomic::Object(TObject::Named(named.clone().with_type_parameters(None)));
                        &erased_constraint
                    }
                    _ => constraint,
                };

                if is_contained_by(
                    context.codebase,
                    &TClassLikeString::literal(assertion_class_string_val).get_object_type(context.codebase),
                    constraint,
                    true,
                    &mut ComparisonResult::new(),
                ) {
                    if existing_var_type.is_single()
                        && let Some(key) = &key
                        && let Some(span) = span
                    {
                        trigger_issue_for_impossible(context, old_var_type_atom, key, assertion, true, negated, span);
                    }

                    return if matches!(class_like_string, TClassLikeString::Generic { .. }) {
                        existing_var_type.clone()
                    } else {
                        TUnion::from_atomic(asserted_atomic)
                    };
                }
            }
            TAtomic::Scalar(TScalar::String(TString {
                literal: Some(TStringLiteral::Value(existing_str)), ..
            })) if existing_str.eq(&assertion_class_string_val) => {
                if existing_var_type.is_single()
                    && let Some(key) = &key
                    && let Some(span) = span
                {
                    trigger_issue_for_impossible(context, old_var_type_atom, key, assertion, true, negated, span);
                }

                return TUnion::from_atomic(asserted_atomic);
            }
            TAtomic::GenericParameter(generic_parameter) => {
                let get_literal = || TUnion::from_atomic(asserted_atomic.clone());
                if let Some(atomic) = map_generic_constraint_or_else(generic_parameter, get_literal, |constraint| {
                    handle_literal_equality_with_class_string(
                        context,
                        assertion,
                        assertion_class_string_val,
                        constraint,
                        None,
                        old_var_type_atom,
                        None,
                        negated,
                    )
                }) {
                    return TUnion::from_atomic(atomic);
                }
            }
            _ => {}
        }
    }

    if let Some(key) = &key
        && let Some(span) = span
    {
        trigger_issue_for_impossible(context, old_var_type_atom, key, assertion, false, negated, span);
    }

    get_never()
}

fn handle_literal_equality_with_float<A>(
    context: &mut Context<'_, '_, A>,
    assertion: &Assertion,
    assertion_float_val: f64,
    existing_var_type: &TUnion,
    key: Option<&[u8]>,
    old_var_type_atom: Word,
    span: Option<&Span>,
    negated: bool,
) -> TUnion
where
    A: Arena,
{
    let is_loose_equality = matches!(assertion, Assertion::IsEqual(_));
    if assertion_float_val.is_nan() && assertion.has_equality() {
        // `NAN` is identical to nothing, and loosely equal only to `true`.
        if is_loose_equality
            && existing_var_type.types.iter().any(|atomic| {
                matches!(atomic, TAtomic::Mixed(_) | TAtomic::Scalar(TScalar::Generic))
                    || matches!(atomic, TAtomic::Scalar(TScalar::Bool(boolean)) if !boolean.is_false())
            })
        {
            return get_true();
        }

        if let (Some(key), Some(span)) = (key, span) {
            trigger_issue_for_impossible(context, old_var_type_atom, key, assertion, false, negated, span);
        }

        return get_never();
    }

    let literal_asserted_type = TAtomic::Scalar(TScalar::literal_float(assertion_float_val));
    let asserted_float = TFloat::literal(assertion_float_val);

    let mut acceptable_types = Vec::new();
    let mut did_remove_type = false;

    for existing_var_atomic_type in existing_var_type.types.as_ref() {
        match existing_var_atomic_type {
            TAtomic::Mixed(_) | TAtomic::Scalar(TScalar::Generic | TScalar::Numeric) => {
                acceptable_types.push(if is_loose_equality {
                    existing_var_atomic_type.clone()
                } else {
                    literal_asserted_type.clone()
                });
            }
            TAtomic::Scalar(TScalar::Float(existing_float))
                if existing_float.get_literal_value() == Some(assertion_float_val) =>
            {
                if existing_var_type.is_single()
                    && let Some(k_str) = &key
                    && let Some(s_ref) = span
                {
                    trigger_issue_for_impossible(context, old_var_type_atom, k_str, assertion, true, negated, s_ref);
                }
                acceptable_types.push(literal_asserted_type.clone());
            }
            TAtomic::Scalar(TScalar::Float(existing_float)) if existing_float.contains(asserted_float) => {
                acceptable_types.push(literal_asserted_type.clone());
            }
            // PHP compares the int as a float; below 2^53 one int matches an integral float.
            TAtomic::Scalar(TScalar::Integer(existing_int)) if is_loose_equality => {
                match existing_int.get_literal_value() {
                    Some(value) if value as f64 == assertion_float_val => {
                        acceptable_types.push(existing_var_atomic_type.clone());
                    }
                    Some(_) => did_remove_type = true,
                    None if assertion_float_val.fract() == 0.0 && assertion_float_val.abs() <= 2f64.powi(53) => {
                        let value = assertion_float_val as i64;
                        if existing_int.contains(TInteger::Literal(value)) {
                            acceptable_types.push(TAtomic::Scalar(TScalar::literal_int(value)));
                        } else {
                            did_remove_type = true;
                        }
                    }
                    None if assertion_float_val.is_finite() && assertion_float_val.fract() == 0.0 => {
                        acceptable_types.push(existing_var_atomic_type.clone());
                    }
                    None => did_remove_type = true,
                }
            }
            // A numeric string compares as a number, any other as the text of the float, so `'INF' == INF`.
            TAtomic::Scalar(TScalar::String(TString {
                literal: Some(TStringLiteral::Value(string_value)), ..
            })) if is_loose_equality
                && if str_is_numeric_bytes(string_value.as_bytes()) {
                    string_to_float(string_value.as_bytes()) == Some(assertion_float_val)
                } else {
                    string_value.as_bytes() == php_float_string(assertion_float_val).as_bytes()
                } =>
            {
                acceptable_types.push(existing_var_atomic_type.clone());
            }
            TAtomic::Scalar(TScalar::Bool(TBool { value: Some(b_val) })) if is_loose_equality => {
                let bool_as_f64 = if *b_val { 1.0 } else { 0.0 };
                if (bool_as_f64 - assertion_float_val).abs() < f64::EPSILON {
                    acceptable_types.push(existing_var_atomic_type.clone());
                } else {
                    did_remove_type = true;
                }
            }
            TAtomic::Null if is_loose_equality && (0.0 - assertion_float_val).abs() < f64::EPSILON => {
                acceptable_types.push(existing_var_atomic_type.clone());
            }
            TAtomic::Scalar(TScalar::String(string)) if is_loose_equality && !string.is_known_literal() => {
                acceptable_types.push(
                    if context.settings.version < PHPVersion::PHP80 || assertion_float_val.is_infinite() {
                        existing_var_atomic_type.clone()
                    } else {
                        TAtomic::Scalar(TScalar::String(string.as_numeric(true)))
                    },
                );
            }
            TAtomic::Scalar(TScalar::Bool(TBool { value: None })) if is_loose_equality => {
                acceptable_types.push(existing_var_atomic_type.clone());
            }
            // Pun: PHPStan keeps `(int|string)` compared loosely with a float, where Mago narrows it.
            TAtomic::Scalar(TScalar::ArrayKey) if is_loose_equality => {
                acceptable_types.push(existing_var_atomic_type.clone());
            }
            TAtomic::Object(TObject::Enum(_)) => {
                did_remove_type = true;
            }
            TAtomic::Object(object)
                if is_loose_equality
                    && (assertion_float_val == 1.0 || compares_with_numbers(context.codebase, object)) =>
            {
                acceptable_types.push(existing_var_atomic_type.clone());
            }
            TAtomic::Resource(_)
                if is_loose_equality && assertion_float_val >= 1.0 && assertion_float_val.fract() == 0.0 =>
            {
                acceptable_types.push(existing_var_atomic_type.clone());
            }
            TAtomic::Callable(_) | TAtomic::Iterable(_) if is_loose_equality && assertion_float_val == 1.0 => {
                acceptable_types.push(existing_var_atomic_type.clone());
            }
            TAtomic::GenericParameter(generic_parameter) => {
                did_remove_type = true;
                let get_float_literal = || TUnion::from_atomic(literal_asserted_type.clone());
                if let Some(atomic) =
                    map_generic_constraint_or_else(generic_parameter, get_float_literal, |constraint| {
                        handle_literal_equality_with_float(
                            context,
                            assertion,
                            assertion_float_val,
                            constraint,
                            None,
                            old_var_type_atom,
                            None,
                            negated,
                        )
                    })
                {
                    acceptable_types.push(atomic);
                }
            }
            _ => {
                did_remove_type = true;
            }
        }
    }

    if acceptable_types.is_empty()
        && let Some(k_str) = &key
        && let Some(s_ref) = span
    {
        trigger_issue_for_impossible(context, old_var_type_atom, k_str, assertion, !did_remove_type, negated, s_ref);
    }

    if !acceptable_types.is_empty() {
        return TUnion::from_vec(acceptable_types);
    }

    get_never()
}

fn handle_literal_equality_with_bool<A>(
    context: &mut Context<'_, '_, A>,
    assertion: &Assertion,
    assertion_bool_val: bool,
    existing_var_type: &TUnion,
    key: Option<&[u8]>,
    old_var_type_atom: Word,
    span: Option<&Span>,
    negated: bool,
) -> TUnion
where
    A: Arena,
{
    let literal_asserted_type = TAtomic::Scalar(TScalar::Bool(TBool { value: Some(assertion_bool_val) }));
    let is_loose_equality = matches!(assertion, Assertion::IsEqual(_));

    if existing_var_type.has_scalar() || existing_var_type.has_mixed() {
        return if is_loose_equality { existing_var_type.clone() } else { TUnion::from_atomic(literal_asserted_type) };
    }

    let mut acceptable_types = Vec::new();
    let mut did_remove_type = false;

    for existing_var_atomic_type in existing_var_type.types.as_ref() {
        match existing_var_atomic_type {
            TAtomic::Scalar(TScalar::Bool(TBool { value: None })) => {
                acceptable_types.push(literal_asserted_type.clone());
            }
            TAtomic::Scalar(TScalar::Bool(TBool { value: Some(existing_bool_val) }))
                if *existing_bool_val == assertion_bool_val =>
            {
                if existing_var_type.is_single()
                    && let Some(k_str) = &key
                    && let Some(s_ref) = span
                {
                    trigger_issue_for_impossible(context, old_var_type_atom, k_str, assertion, true, negated, s_ref);
                }

                acceptable_types.push(literal_asserted_type.clone());
            }
            TAtomic::Scalar(TScalar::Integer(TInteger::Literal(existing_int))) if is_loose_equality => {
                let int_as_bool = *existing_int != 0;

                if int_as_bool == assertion_bool_val {
                    acceptable_types.push(existing_var_atomic_type.clone());
                } else {
                    did_remove_type = true;
                }
            }
            TAtomic::Scalar(TScalar::Float(TFloat::Literal(existing_float))) if is_loose_equality => {
                let float_as_bool = (existing_float.0).abs() > f64::EPSILON;
                if float_as_bool == assertion_bool_val {
                    acceptable_types.push(existing_var_atomic_type.clone());
                } else {
                    did_remove_type = true;
                }
            }
            TAtomic::Scalar(TScalar::String(TString {
                literal: Some(TStringLiteral::Value(string_value)), ..
            })) if is_loose_equality => {
                let string_as_bool = !string_value.is_empty() && string_value.as_bytes() != b"0";

                if string_as_bool == assertion_bool_val {
                    acceptable_types.push(existing_var_atomic_type.clone());
                } else {
                    did_remove_type = true;
                }
            }
            TAtomic::Null if is_loose_equality => {
                if assertion_bool_val {
                    did_remove_type = true;
                } else {
                    acceptable_types.push(existing_var_atomic_type.clone());
                }
            }
            TAtomic::Scalar(TScalar::Integer(TInteger::Unspecified)) if is_loose_equality => {
                acceptable_types.push(existing_var_atomic_type.clone());
            }
            TAtomic::Scalar(TScalar::Float(TFloat::Float)) if is_loose_equality => {
                acceptable_types.push(existing_var_atomic_type.clone());
            }
            TAtomic::Scalar(TScalar::String(TString { literal: None, .. })) if is_loose_equality => {
                acceptable_types.push(existing_var_atomic_type.clone());
            }
            TAtomic::GenericParameter(generic_parameter) => {
                did_remove_type = true;
                let get_bool_literal = || TUnion::from_atomic(literal_asserted_type.clone());
                if let Some(atomic) =
                    map_generic_constraint_or_else(generic_parameter, get_bool_literal, |constraint| {
                        handle_literal_equality_with_bool(
                            context,
                            assertion,
                            assertion_bool_val,
                            constraint,
                            None,
                            old_var_type_atom,
                            None,
                            negated,
                        )
                    })
                {
                    acceptable_types.push(atomic);
                }
            }
            _ => {
                did_remove_type = true;
            }
        }
    }

    if acceptable_types.is_empty()
        && let Some(k_str) = &key
        && let Some(s_ref) = span
    {
        trigger_issue_for_impossible(context, old_var_type_atom, k_str, assertion, !did_remove_type, negated, s_ref);
    }

    if !acceptable_types.is_empty() {
        return TUnion::from_vec(acceptable_types);
    }

    get_never()
}
