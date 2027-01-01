use mago_allocator::Arena;
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;

use mago_bytes::BytesDisplay;
use mago_codex::assertion::Assertion;
use mago_codex::ttype::TType;
use mago_codex::ttype::atomic::TAtomic;
use mago_codex::ttype::atomic::array::TArray;
use mago_codex::ttype::atomic::array::key::ArrayKey;
use mago_codex::ttype::atomic::array::keyed::KnownItems;
use mago_codex::ttype::atomic::array::keyed::TKeyedArray;
use mago_codex::ttype::atomic::array::list::TList;
use mago_codex::ttype::atomic::mixed::TMixed;
use mago_codex::ttype::atomic::mixed::truthiness::TMixedTruthiness;
use mago_codex::ttype::atomic::object::TObject;
use mago_codex::ttype::atomic::scalar::TScalar;
use mago_codex::ttype::combine_union_types;
use mago_codex::ttype::combine_union_types_preserving_array_shapes;
use mago_codex::ttype::combiner;
use mago_codex::ttype::comparator::ComparisonResult;
use mago_codex::ttype::comparator::union_comparator::{can_expression_types_be_identical, is_contained_by};
use mago_codex::ttype::flags::UnionFlags;
use mago_codex::ttype::get_error;
use mago_codex::ttype::get_int;
use mago_codex::ttype::get_non_negative_int;
use mago_codex::ttype::union::TUnion;
use mago_reporting::Annotation;
use mago_reporting::Issue;
use mago_span::HasSpan;
use mago_span::Span;
use mago_syntax::cst::Access;
use mago_syntax::cst::Call;
use mago_syntax::cst::ClassLikeMemberSelector;
use mago_syntax::cst::Expression;
use mago_syntax::cst::Unset;
use mago_syntax::cst::Variable;

use crate::analyzable::Analyzable;
use crate::artifacts::AnalysisArtifacts;
use crate::code::IssueCode;
use crate::context::Context;
use crate::context::block::BlockContext;
use crate::context::scope::{var_has_root, var_references_dynamic};
use crate::error::AnalysisError;
use crate::expression::assignment::array_assignment::update_type_with_key_values;
use crate::expression::assignment::forget_stable_method_results;
use crate::reconciler::negated_assertion_reconciler;
use crate::readonly::DOCUMENTED_READONLY_NOTE;
use crate::readonly::may_write_documented_property;
use crate::utils::expression::get_block_expression_id;
use crate::utils::expression::get_root_expression_id;
use crate::utils::misc::unwrap_expression;
use crate::visibility::ProtectedMember;
use crate::visibility::effective_write_visibility;
use crate::visibility::is_member_visible_from_scope;
use mago_word::concat_word;
use mago_word::word;

impl<'ast, 'arena> Analyzable<'ast, 'arena> for Unset<'arena> {
    fn analyze<'ctx, A>(
        &'ast self,
        context: &mut Context<'ctx, 'arena, A>,
        block_context: &mut BlockContext<'ctx>,
        artifacts: &mut AnalysisArtifacts,
    ) -> Result<(), AnalysisError>
    where
        A: Arena,
    {
        let was_inside_unset = block_context.flags.inside_unset();
        block_context.flags.set_inside_unset(true);

        for value in &self.values {
            let was_inside_general_use = block_context.flags.inside_general_use();
            block_context.flags.set_inside_general_use(true);
            value.analyze(context, block_context, artifacts)?;
            block_context.flags.set_inside_general_use(was_inside_general_use);

            native_unset(context, block_context, artifacts, value);

            let value_id = get_block_expression_id(value, context, block_context);

            if let Some(value_id) = &value_id {
                artifacts.record_loop_assignment_target(*value_id);

                block_context.remove_variable(value_id.as_bytes(), true, context);
                block_context.remove_possible_reference(value_id.as_bytes());
                block_context.possibly_assigned_variable_ids.insert(*value_id);
                block_context.references_possibly_from_confusing_scope.remove(value_id);
                if matches!(value, Expression::Variable(_)) {
                    // MutatingScope::unsetExpression invalidates the holder. No holder falls
                    // back to Maybe at global scope or after extract(), and No elsewhere.
                    block_context.invalidate_variable_certainty(*value_id);
                    block_context.variables_possibly_in_scope.remove(value_id);
                }
            }

            if !matches!(value, Expression::Variable(_)) {
                forget_stable_method_results(block_context, value);
            }

            check_property_unset(context, block_context, artifacts, self.unset.span, value);
            forget_shape_property(context, block_context, value);

            'array_access: {
                let Expression::ArrayAccess(array_access) = value else {
                    break 'array_access;
                };

                // Unsetting an offset writes the array that holds it, and the variable at its root.
                let array_id = get_block_expression_id(array_access.array, context, block_context);
                for written_id in [array_id, get_root_expression_id(array_access.array)].into_iter().flatten() {
                    artifacts.record_loop_assignment_target(written_id);
                    block_context.possibly_assigned_variable_ids.insert(written_id);
                }

                let Some(key_type) = artifacts.get_expression_type(array_access.index) else {
                    break 'array_access;
                };

                let Some(array_variable) = artifacts.get_rc_expression_type(array_access.array).cloned() else {
                    break 'array_access;
                };

                let mut array_variable = Rc::unwrap_or_clone(array_variable);
                let mut atomics = vec![];

                let array_key = key_type.get_single_array_key();
                for mut atomic in array_variable.types.iter().cloned() {
                    if let TAtomic::Mixed(mixed) = &mut atomic {
                        *mixed = mixed.unset_offset(context.codebase);
                    }
                    if let TAtomic::Scalar(scalar) = &atomic {
                        let scalar_str = scalar.get_id();

                        context.collector.report_with_code(
                            IssueCode::InvalidUnset,
                            Issue::error(format!(
                                "Cannot apply `unset` to an offset of non-array type `{scalar_str}`."
                            ))
                            .with_annotation(
                                Annotation::primary(array_access.array.span())
                                    .with_message(format!("This has type `{scalar_str}`, not an array."))
                            )
                            .with_annotation(
                                Annotation::secondary(self.unset.span)
                                    .with_message("`unset` used here on a non-array type.")
                            )
                            .with_note(
                                "`unset` on an array offset requires the base variable to be an array or an object that implements `ArrayAccess`."
                            )
                            .with_note(
                                format!("Using `unset` on an offset of type `{scalar_str}` will cause a runtime error.")
                            )
                            .with_help(
                                "Ensure the variable is an array before attempting to unset an element."
                            ),
                        );

                        atomics.extend(get_error().types.into_owned());
                        continue;
                    }

                    if matches!(atomic, TAtomic::GenericParameter(_) | TAtomic::Object(_)) {
                        atomics.extend(unset_member(context, atomic, key_type).0);
                        continue;
                    }

                    let TAtomic::Array(array) = atomic else {
                        atomics.push(match atomic {
                            TAtomic::Mixed(mixed) if mixed.is_truthy() => {
                                TAtomic::Mixed(mixed.with_truthiness(TMixedTruthiness::Undetermined))
                            }
                            atomic => atomic,
                        });

                        continue;
                    };

                    match array {
                        TArray::List(array) => {
                            let TList { callable, element_type, known_elements, known_count, non_empty } = array;

                            let Some(known_elements) = known_elements else {
                                atomics.push(TAtomic::Array(TArray::Keyed(TKeyedArray {
                                    callable,
                                    known_items: None,
                                    parameters: Some((Arc::new(get_int()), element_type)),
                                    non_empty: if let Some(known_count) = known_count {
                                        known_count > 1 // we removed 1, so we are non-empty if we had more than 1
                                    } else {
                                        false
                                    },
                                    known_non_list: true,
                                })));

                                continue;
                            };

                            let mut known_elements = Arc::unwrap_or_clone(known_elements);

                            let Some(ArrayKey::Integer(target_index)) = &array_key else {
                                if array_key.is_none() {
                                    let required_count =
                                        known_elements.values().filter(|(optional, _)| !optional).count();
                                    atomics.push(TAtomic::Array(TArray::List(TList {
                                        callable,
                                        known_elements: Some(
                                            // We don't know the key value, so we can't unset it.
                                            // Mark all items as potentially undefined.
                                            known_elements
                                                .into_iter()
                                                .map(|(index, mut element)| {
                                                    // Mark the item as potentially undefined.
                                                    element.0 = true;

                                                    (index, element)
                                                })
                                                .collect::<BTreeMap<_, _>>()
                                                .into(),
                                        ),
                                        element_type,
                                        known_count,
                                        non_empty: non_empty && required_count >= 2,
                                    })));
                                } else {
                                    // Keep everything as is, attempting to remove a string key from a list
                                    // makes no sense.
                                    // An error will be emitted when we are analyzing the expression above, so ignore it here.
                                    atomics.push(TAtomic::Array(TArray::List(TList {
                                        callable,
                                        known_elements: Some(known_elements.into()),
                                        element_type,
                                        known_count,
                                        non_empty,
                                    })));
                                }

                                continue;
                            };

                            let is_fixed_list = element_type.is_never();
                            let maintain_list = is_fixed_list && {
                                let elements_count = known_elements.len();
                                let last_index = elements_count - 1;

                                *target_index == (last_index as i64)
                            };

                            let mut element_removed = false;
                            known_elements.retain(|index, _| {
                                if *target_index < 0 {
                                    // this is a negative index, which means we can't remove it
                                    // from the list
                                    true
                                } else {
                                    let index = *index as i64;

                                    if index == *target_index {
                                        element_removed = true;

                                        false
                                    } else {
                                        true
                                    }
                                }
                            });

                            if !element_removed {
                                atomics.push(TAtomic::Array(TArray::List(TList {
                                    callable,
                                    known_elements: Some(known_elements.into()),
                                    element_type,
                                    known_count,
                                    non_empty,
                                })));

                                continue;
                            }

                            let non_empty = !known_elements.is_empty();
                            let known_count = Some(known_elements.len());
                            let known_elements = if known_elements.is_empty() {
                                // Completely empty now.
                                None
                            } else {
                                Some(known_elements)
                            };

                            if maintain_list {
                                atomics.push(TAtomic::Array(TArray::List(TList {
                                    callable,
                                    known_count,
                                    non_empty,
                                    known_elements: known_elements.map(Into::into),
                                    element_type,
                                })));
                            } else {
                                // we removed an integer index from a list such as:
                                // `list{1, 2, 3, ...<int>}`, which means the keys are no longer sequential.
                                // this makes the list no longer a list array, but rather a keyed array.
                                // we need to convert the list into a keyed array.
                                atomics.push(TAtomic::Array(TArray::Keyed(TKeyedArray {
                                    callable,
                                    known_items: known_elements.map(|known_elements| {
                                        known_elements
                                            .into_iter()
                                            .map(|(index, element)| (ArrayKey::Integer(index as i64), element))
                                            .collect::<KnownItems>()
                                            .into()
                                    }),
                                    parameters: if element_type.is_never() {
                                        None
                                    } else {
                                        Some((Arc::new(get_int()), element_type))
                                    },
                                    non_empty,
                                    known_non_list: true,
                                })));
                            }
                        }
                        TArray::Keyed(array) => {
                            atomics.push(TAtomic::Array(TArray::Keyed(unset_keyed(context, array, key_type).0)));
                        }
                    }
                }

                array_variable.types = Cow::Owned(combiner::combine_preserving_array_shapes(
                    atomics,
                    context.codebase,
                    context.settings.combiner_options(),
                ));
                write_back(context, block_context, artifacts, array_access.array, array_variable);
            };
        }

        block_context.flags.set_inside_unset(was_inside_unset);

        Ok(())
    }
}

/// VirtualExprResultHelper dispatches unsetOffset on the full value, including each union member.
/// The flag tracks replacement, not value inequality: UnionType::unionTypes preserves a template
/// only when every member returns itself. ArrayType may replace itself with an equal-looking value.
fn unset_member<A: Arena>(
    context: &mut Context<'_, '_, A>,
    mut atomic: TAtomic,
    offset: &TUnion,
) -> (Vec<TAtomic>, bool) {
    if let TAtomic::GenericParameter(parameter) = &mut atomic {
        let mut replaced = false;
        if let [TAtomic::Array(TArray::Keyed(array))] = parameter.constraint.types.as_ref() {
            // TemplateConstantArrayType::recreate keeps its template, unlike ArrayType::unsetOffset.
            if array.is_constant_shape() {
                let (mut updated, recreated) = unset_keyed(context, array.clone(), offset);
                if recreated {
                    updated.parameters = None;
                }
                parameter.constraint = Arc::new(TUnion::from_atomic(TAtomic::Array(TArray::Keyed(updated))));
                replaced = recreated;
            } else if parameter.intersection_types.is_none()
                && let Some((keys, _)) = &array.parameters
                && let Some(key) = offset.get_single_array_key()
                && can_expression_types_be_identical(context.codebase, keys, &key.to_union(), true, false)
            {
                let (array, _) = unset_keyed(context, array.clone(), offset);
                return (vec![TAtomic::Array(TArray::Keyed(array))], true);
            }
        } else if parameter.intersection_types.is_none() {
            let mut members = Vec::new();
            for member in parameter.constraint.types.iter().cloned() {
                let (updated, changed) = unset_member(context, member, offset);
                members.extend(updated);
                replaced |= changed;
            }
            if replaced {
                return (
                    combiner::combine_preserving_array_shapes(
                        members,
                        context.codebase,
                        context.settings.combiner_options(),
                    ),
                    true,
                );
            }
        }
        for intersection in parameter.intersection_types.iter_mut().flatten() {
            if let TAtomic::Array(TArray::Keyed(array)) = intersection {
                let (updated, changed) = unset_keyed(context, array.clone(), offset);
                replaced |= changed || updated != *array;
                *array = updated;
            }
        }
        return (vec![atomic], replaced);
    }

    if let TAtomic::Array(array) = &atomic {
        let keyed = match array {
            TArray::Keyed(array) => array.clone(),
            TArray::List(array) => constant_array(&atomic).unwrap_or_else(|| {
                let mut keys = get_non_negative_int();
                // A list shape's unsealed tail belongs to ConstantArrayType, not ArrayType.
                if array.known_elements.is_some() {
                    keys.flags.insert(UnionFlags::CONSTANT_ARRAY_KEY);
                }
                TKeyedArray {
                    callable: array.callable.clone(),
                    known_items: array.known_elements.as_ref().map(|items| {
                        Arc::new(
                            items
                                .iter()
                                .map(|(key, value)| (ArrayKey::Integer(*key as i64), value.clone()))
                                .collect(),
                        )
                    }),
                    parameters: Some((Arc::new(keys), Arc::clone(&array.element_type))),
                    non_empty: array.non_empty,
                    known_non_list: false,
                }
            }),
        };
        let literal_replacement = !keyed.is_constant_shape()
            && keyed
                .parameters
                .as_ref()
                .zip(offset.get_single_array_key())
                .is_some_and(|((keys, _), key)| {
                    can_expression_types_be_identical(context.codebase, keys, &key.to_union(), true, false)
                });
        let (updated, recreated) = unset_keyed(context, keyed.clone(), offset);
        let replaced = literal_replacement || recreated || updated != keyed;
        return if replaced {
            (vec![TAtomic::Array(TArray::Keyed(updated))], true)
        } else {
            // IntersectionType rebuilds ArrayType & AccessoryArrayListType even for an absent key.
            let rebuilt = matches!(array, TArray::List(list) if list.known_elements.is_none());
            (vec![atomic], rebuilt)
        };
    }

    if let TAtomic::Mixed(mixed) = &atomic {
        // MixedType recreates an exclusion even when removing the empty array changes no values.
        return (
            vec![TAtomic::Mixed(mixed.unset_offset(context.codebase))],
            mixed.get_subtracted_type().is_some(),
        );
    }
    if let TAtomic::Object(object) = &atomic {
        // ObjectType::isOffsetAccessible is No only for a reflected final class outside both
        // ArrayAccess and the canonical EXTRA_OFFSET_CLASSES. Open/unknown classes stay possible.
        let inaccessible = object
            .get_name()
            .and_then(|name| context.codebase.get_class_like(name.as_bytes()))
            .is_some_and(|class| class.flags.is_final())
            && !atomic.extends_or_implements(context.codebase, b"ArrayAccess")
            && ![
                b"DOMNamedNodeMap".as_slice(),
                b"Dom\\NamedNodeMap",
                b"DOMNodeList",
                b"Dom\\NodeList",
                b"Dom\\HTMLCollection",
                b"Dom\\DtdNamedNodeMap",
                b"PDORow",
                b"ResourceBundle",
                b"FFI\\CData",
                b"SimpleXMLElement",
                b"Threaded",
            ]
            .iter()
            .any(|name| atomic.extends_or_implements(context.codebase, name));
        return if inaccessible {
            (get_error().types.into_owned(), true)
        } else {
            (vec![atomic], false)
        };
    }
    if matches!(atomic, TAtomic::Scalar(_) | TAtomic::Resource(_) | TAtomic::Void)
        || matches!(&atomic, TAtomic::Callable(callable) if callable.is_closure())
    {
        // StringType and NonOffsetAccessibleTypeTrait return ErrorType. NullType, NeverType,
        // IterableType/CallableType's MaybeOffsetAccessibleTypeTrait retain their value.
        return (get_error().types.into_owned(), true);
    }
    (vec![atomic], false)
}

/// ArrayType::unsetOffset() on every member, for a plugin's by-reference out type.
pub(crate) fn without_offset<A: Arena>(context: &mut Context<'_, '_, A>, array: &TUnion, offset: &TUnion) -> TUnion {
    let mut members = Vec::new();
    for atomic in array.types.iter().cloned() {
        // AccessoryArrayListType::unsetOffset(): removing an integer key the list may hold takes its list-ness
        let loses_list = matches!(&atomic, TAtomic::Array(TArray::List(list)) if list.known_elements.is_none())
            && offset.types.iter().any(TAtomic::is_int);
        members.extend(unset_member(context, atomic, offset).0.into_iter().map(|member| match member {
            TAtomic::Array(TArray::List(list)) if loses_list => TAtomic::Array(TArray::Keyed(TKeyedArray {
                callable: list.callable,
                known_items: None,
                parameters: Some((Arc::new(get_non_negative_int()), list.element_type)),
                non_empty: false,
                known_non_list: false,
            })),
            member => member,
        }));
    }
    TUnion::from_vec(combiner::combine_preserving_array_shapes(
        members,
        context.codebase,
        context.settings.combiner_options(),
    ))
}

/// UnsetHandler's native virtual assignment, separate from its selected/PHPDoc writer.
/// Each operand has already run, including key/argument writes. Bound this transfer to
/// ordinary locals and one-level array offsets with normalized literal or integer keys.
/// Missing native inputs, nested targets, and other effects invalidate rather than recover.
fn native_unset<A: Arena>(
    context: &mut Context<'_, '_, A>,
    block: &mut BlockContext<'_>,
    artifacts: &AnalysisArtifacts,
    target: &Expression<'_>,
) {
    block.native_locals = block.native_locals.take().and_then(|mut locals| {
        let (variable, access) = match target {
            Expression::Variable(Variable::Direct(variable)) => (variable, None),
            Expression::ArrayAccess(access) => {
                let Expression::Variable(Variable::Direct(variable)) = access.array else { return None };
                (variable, Some(access))
            }
            _ => return None,
        };
        let root = word(variable.name);
        if variable.name == b"$this" || variable.name == b"$GLOBALS" || variable.name.starts_with(b"$_")
            || block.references_in_scope.contains_key(&root)
            || block.referenced_counts.contains_key(&root)
            || block.references_to_external_scope.contains(&root)
        {
            return None;
        }
        let written = if let Some(access) = access {
            let holder = artifacts.get_native_expression_type(access.array)?;
            let index = artifacts.get_native_expression_type(access.index)?;
            // General strings need PHP's string-to-integer-key union conversion. Other
            // scalar keys need toArrayKey conversion too; neither is supplied by a full type.
            if !index.is_int() && !index.types.iter().all(|atomic| atomic.to_array_key().is_some()) {
                return None;
            }
            let mut atomics = Vec::new();
            for atomic in holder.types.iter() {
                let array = match atomic {
                    TAtomic::Array(TArray::Keyed(array)) => array.clone(),
                    TAtomic::Array(TArray::List(_)) => constant_array(atomic)?,
                    _ => return None,
                };
                atomics.push(TAtomic::Array(TArray::Keyed(unset_keyed(context, array, index).0)));
            }
            let mut written = holder.clone();
            written.types = Cow::Owned(combiner::combine_preserving_array_shapes(
                atomics, context.codebase, context.settings.combiner_options(),
            ));
            Some(written)
        } else {
            None
        };
        // invalidateExpression also drops specified descendants and dynamic-key dependents.
        // Invalidation is not an explicit absence holder, especially at global/extract scope.
        locals.retain(|name, _| !var_has_root(*name, root) && !var_references_dynamic(*name, root));
        if let Some(written) = written {
            locals.insert(root, Rc::new(written));
        }
        Some(locals)
    });
}

/// UnsetHandler's ExistingArrayDimFetch virtual assignment: consume only stored input results,
/// replace each containing value from the inside out, and leave those input observations intact.
fn write_back<'ctx, 'arena, A: Arena>(
    context: &mut Context<'ctx, 'arena, A>,
    block_context: &mut BlockContext<'ctx>,
    artifacts: &mut AnalysisArtifacts,
    mut receiver: &Expression<'arena>,
    mut value: TUnion,
) {
    receiver = unwrap_expression(receiver);
    // Upstream 1.62 (c99fec3): an array whose items changed, and every array holding it, forgets what a true
    // `in_array()` proved about it.
    if let Some(id) = get_block_expression_id(receiver, context, block_context) {
        block_context.forget_in_array_facts(id);
    }
    while let Expression::ArrayAccess(access) = receiver
        && let Some(parent) = artifacts.get_expression_type(access.array)
        && let Some(index) = artifacts.get_rc_expression_type(access.index)
    {
        value = set_existing(context, parent, index, &value);
        receiver = unwrap_expression(access.array);
        if let Some(id) = get_block_expression_id(receiver, context, block_context) {
            block_context.forget_in_array_facts(id);
        }
    }
    // UnsetHandler's PropertyAssignNode of `unset($this->p[...])`: the property's new value
    if matches!(receiver, Expression::Access(Access::Property(_) | Access::StaticProperty(_))) {
        artifacts.property_offset_writes.insert(receiver.span(), value.clone());
    }
    // A missing stored link cannot be re-evaluated as part of a virtual assignment, and AssignHandler writes nothing
    // to a function call, whose remembered value an unset leaves alone.
    if !matches!(receiver, Expression::ArrayAccess(_) | Expression::Call(Call::Function(_)))
        && let Some(root) = get_block_expression_id(receiver, context, block_context)
    {
        // AssignHandler's virtual assignment updates intertwined variables too. Copies are not
        // aliases: use the actual reference graph, never shared Rc/type identity.
        let mut roots = vec![root];
        let mut index = 0;
        while let Some(root) = roots.get(index).copied() {
            for (&reference, &referenced) in &block_context.references_in_scope {
                if reference == root && !roots.contains(&referenced) {
                    roots.push(referenced);
                }
                if referenced == root && !roots.contains(&reference) {
                    roots.push(reference);
                }
            }
            index += 1;
        }
        let value = Rc::new(value);
        for root in roots {
            let previous = block_context.locals.get(&root).cloned();
            block_context.remove_descendants(context, root, previous.as_deref().unwrap_or(&value), Some(&value));
            block_context.invalidate_variable_certainty(root);
            block_context.locals.insert(root, Rc::clone(&value));
            block_context
                .assigned_variable_ids
                .insert(root, receiver.span().start.offset);
            block_context.possibly_assigned_variable_ids.insert(root);
        }
    }
}

/// ConstantArrayTypeBuilder's finite union offsets are weak writes: join the single-key alternatives
/// instead of assigning every possible offset. Reuse the full assignment analyzer's array updater.
fn set_existing<A: Arena>(
    context: &mut Context<'_, '_, A>,
    parent: &TUnion,
    index: &Rc<TUnion>,
    value: &TUnion,
) -> TUnion {
    let keys: Vec<_> = index.types.iter().filter_map(TAtomic::to_array_key).map(|key| key.to_atomic()).collect();
    let mut result = parent.clone();
    let mut atomics = Vec::new();
    for mut atomic in parent.types.iter().cloned() {
        if atomic.is_null() {
            atomics.push(atomic);
        } else if matches!(atomic, TAtomic::Scalar(_)) {
            atomics.extend(get_error().types.into_owned());
        } else if let TAtomic::Array(TArray::Keyed(array)) = &mut atomic
            && array.known_items.is_none()
            && let Some((_, items)) = &mut array.parameters
        {
            *items = Arc::new(set_existing_items(context, items, value));
            atomics.push(atomic);
        } else if let TAtomic::Array(TArray::List(array)) = &mut atomic
            && array.known_elements.is_none()
            && !array.element_type.is_never()
        {
            array.element_type = Arc::new(set_existing_items(context, &array.element_type, value));
            atomics.push(atomic);
        } else {
            let parent = TUnion::from_atomic(atomic);
            let written = if !keys.is_empty() && keys.len() == index.types.len() {
                keys.iter()
                    .map(|key| {
                        update_type_with_key_values(context, parent.clone(), value, &vec![key.clone()], Some(index), true)
                    })
                    .reduce(|left, right| {
                        combine_union_types(&left, &right, context.codebase, context.settings.combiner_options())
                    })
                    .unwrap()
            } else {
                update_type_with_key_values(context, parent, value, &vec![], Some(index), true)
            };
            atomics.extend(written.types.into_owned());
        }
    }
    result.types = Cow::Owned(combiner::combine_preserving_array_shapes(
        atomics,
        context.codebase,
        context.settings.combiner_options(),
    ));
    result
}

/// ArrayType::setExistingOffsetValueType updates values without asserting an offset exists.
/// Written shapes update their present keys in each original shape; they are not replacements.
fn set_existing_items<A: Arena>(context: &mut Context<'_, '_, A>, previous: &TUnion, value: &TUnion) -> TUnion {
    let previous_arrays: Option<Vec<_>> = previous.types.iter().map(constant_array).collect();
    let written_arrays: Option<Vec<_>> = value.types.iter().map(constant_array).collect();
    if let (Some(previous_arrays), Some(written_arrays)) = (previous_arrays, written_arrays) {
        let mut variants = Vec::new();
        let mut changed = false;
        for written in written_arrays {
            let entries = written.known_items.as_deref().cloned().unwrap_or_default();
            if entries.values().any(|(optional, _)| *optional) && previous_arrays.len() == 1 {
                let mut array = previous_arrays[0].clone();
                let items = Arc::make_mut(array.known_items.get_or_insert_default());
                for (key, (optional, value)) in entries {
                    if optional && let Some((_, old)) = items.get_mut(&key) {
                        *old = combine_union_types(old, &value, context.codebase, context.settings.combiner_options());
                    } else {
                        items.insert(key, (optional, value));
                    }
                }
                array.non_empty |= items.values().any(|(optional, _)| !optional);
                let mut updated = previous.clone();
                updated.types = Cow::Owned(vec![TAtomic::Array(TArray::Keyed(array))]);
                variants.push(updated);
                changed = true;
                continue;
            }
            let mut updated = previous.clone();
            let mut optional_keys = Vec::new();
            for (key, (optional, value)) in entries {
                let index = Rc::new(key.to_union());
                updated = set_existing(context, &updated, &index, &value);
                changed = true;
                if optional {
                    optional_keys.push(index);
                }
            }
            variants.push(updated.clone());
            if !optional_keys.is_empty() {
                for index in optional_keys {
                    updated.types = Cow::Owned(
                        updated
                            .types
                            .iter()
                            .map(|atomic| {
                                let array = constant_array(atomic).unwrap();
                                TAtomic::Array(TArray::Keyed(unset_keyed(context, array, &index).0))
                            })
                            .collect(),
                    );
                }
                variants.push(updated);
            }
        }
        if changed {
            return variants
                .into_iter()
                .reduce(|left, right| {
                    combine_union_types_preserving_array_shapes(
                        &left,
                        &right,
                        context.codebase,
                        context.settings.combiner_options(),
                    )
                })
                .unwrap();
        }
        return combine_union_types_preserving_array_shapes(
            previous,
            value,
            context.codebase,
            context.settings.combiner_options(),
        );
    }
    combine_union_types(previous, value, context.codebase, context.settings.combiner_options())
}

/// Constant-array extraction also recognizes TemplateConstantArrayType's bound.
fn constant_array(atomic: &TAtomic) -> Option<TKeyedArray> {
    match atomic {
        TAtomic::Array(TArray::Keyed(array)) if array.parameters.is_none() => Some(array.clone()),
        TAtomic::Array(TArray::List(array)) if array.element_type.is_never() => Some(TKeyedArray {
            callable: array.callable.clone(),
            known_items: array.known_elements.as_ref().map(|items| {
                Arc::new(items.iter().map(|(key, value)| (ArrayKey::Integer(*key as i64), value.clone())).collect())
            }),
            parameters: None,
            non_empty: array.non_empty,
            known_non_list: false,
        }),
        TAtomic::GenericParameter(parameter) if parameter.constraint.is_single() => {
            constant_array(parameter.constraint.get_single())
        }
        _ => None,
    }
}

/// ArrayType/ConstantArrayType::unsetOffset() for already-normalized array keys. Generic arrays
/// subtract a single literal; finite unions and general offsets only weaken matching shape entries.
/// Non-key inputs retain Mago's fallback until shared PHP scalar-to-key conversion is available here.
/// The flag records ConstantArrayType::recreate(), even when matching keys were already optional.
fn unset_keyed<A: Arena>(
    context: &mut Context<'_, '_, A>,
    mut array: TKeyedArray,
    offset: &TUnion,
) -> (TKeyedArray, bool) {
    if !array.is_constant_shape() {
        // A generic array's known entries model HasOffsetValue, not ConstantArrayType. Its
        // ArrayType subtracts literal keys even when an unrelated asserted offset survives.
        if let Some(key) = offset.get_single_array_key()
            && let Some(items) = &mut array.known_items
        {
            Arc::make_mut(items).shift_remove(&key);
        }
        if let Some((keys, _)) = &mut array.parameters
            && let Some(key) = offset.get_single_array_key()
        {
            let remaining = subtract_key(context, keys, key);
            if remaining.is_never() {
                array.parameters = None;
            } else {
                *keys = Arc::new(remaining);
            }
        }
        // NonEmptyArrayType::unsetOffset is ErrorType; surviving HasOffsetValue accessories
        // re-establish non-emptiness. A union/general offset does not remove those accessories.
        array.non_empty = array.known_items.as_ref().is_some_and(|items| items.values().any(|(o, _)| !o));
        return (array, false);
    }
    let Some(items) = array.known_items.as_mut() else {
        return (array, false);
    };
    let literal_keys: Vec<_> = offset.types.iter().filter_map(TAtomic::to_array_key).collect();
    let mut recreated = false;
    if let Some(key) = offset.get_single_array_key() {
        recreated = Arc::make_mut(items).shift_remove(&key).is_some();
    } else {
        for (key, (optional, _)) in Arc::make_mut(items) {
            let matches = if offset.is_always_array_key(true) && !literal_keys.is_empty() {
                literal_keys.contains(key)
            } else {
                !offset.is_always_array_key(true)
                    || is_contained_by(
                        context.codebase,
                        &key.to_union(),
                        offset,
                        false,
                        false,
                        false,
                        &mut ComparisonResult::new(),
                    )
            };
            recreated |= matches;
            *optional |= matches;
        }
    }
    array.non_empty = items.values().any(|(optional, _)| !optional);
    if items.is_empty() && array.parameters.is_none() {
        array.known_items = None;
    }
    (array, recreated)
}

/// TypeCombinator::remove and TemplateTypeTrait::tryRemove: use the existing strict literal
/// reconciler for scalar subtraction, recursively preserving a template key's identity and flags.
fn subtract_key<A: Arena>(context: &mut Context<'_, '_, A>, keys: &TUnion, key: ArrayKey) -> TUnion {
    let mut remaining = Vec::new();
    for atomic in keys.types.as_ref() {
        if let TAtomic::GenericParameter(parameter) = atomic {
            let constraint = subtract_key(context, &parameter.constraint, key);
            if !constraint.is_never() {
                remaining.push(TAtomic::GenericParameter(parameter.with_constraint(constraint)));
            }
        } else if let TAtomic::Mixed(mixed) = atomic {
            remaining.extend(mixed.subtract(&key.to_union(), context.codebase).types.into_owned());
        } else if matches!(atomic, TAtomic::Scalar(TScalar::ArrayKey)) {
            // ArrayType::__construct normalizes the benevolent array-key alias to mixed,
            // unlike an explicit int|string union. Mago preserves that source distinction.
            remaining.extend(TMixed::new().subtract(&key.to_union(), context.codebase).types.into_owned());
        } else {
            let narrowed = negated_assertion_reconciler::reconcile(
                context,
                &Assertion::IsNotIdentical(key.to_atomic()),
                &TUnion::from_atomic(atomic.clone()),
                None,
                keys.get_id(),
                None,
                false,
            );
            remaining.extend(narrowed.types.into_owned().into_iter().filter(|atomic| !atomic.is_never()));
        }
    }
    let mut result = keys.clone();
    if remaining.is_empty() {
        remaining.push(TAtomic::Never);
    }
    result.types = Cow::Owned(remaining);
    result
}

fn forget_shape_property<A>(context: &Context<'_, '_, A>, block_context: &mut BlockContext<'_>, value: &Expression<'_>)
where
    A: Arena,
{
    let mut target = value;
    let mut member_type: Option<TUnion> = None;
    while let Expression::Access(Access::Property(property_access)) = target
        && let ClassLikeMemberSelector::Identifier(property_name) = &property_access.property
        && let Some(object_id) = get_block_expression_id(property_access.object, context, block_context)
        && let Some(object_type) = block_context.locals.get(&object_id)
    {
        let property_name = word(property_name.value);
        let mut object_type = (**object_type).clone();
        let mut changed = false;
        for atomic in object_type.types.to_mut() {
            let TAtomic::Object(TObject::WithProperties(shape)) = atomic else {
                continue;
            };

            match &member_type {
                None => changed |= shape.known_properties.remove(&property_name).is_some(),
                Some(member_type) => {
                    if let Some((_, property_type)) = shape.known_properties.get_mut(&property_name) {
                        *property_type = member_type.clone();
                        changed = true;
                    }
                }
            }
        }

        if !changed {
            break;
        }

        block_context.locals.insert(object_id, Rc::new(object_type.clone()));
        member_type = Some(object_type);
        target = property_access.object;
    }
}

fn check_property_unset<'ctx, 'arena, A>(
    context: &mut Context<'ctx, 'arena, A>,
    block_context: &BlockContext<'ctx>,
    artifacts: &AnalysisArtifacts,
    unset_keyword_span: Span,
    value: &Expression<'arena>,
) where
    A: Arena,
{
    let mut property = value;
    while let Expression::ArrayAccess(array_access) = property {
        property = array_access.array;
    }

    let unsets_item = !std::ptr::eq(property, value);
    let Expression::Access(Access::Property(property_access)) = property else {
        return;
    };

    let ClassLikeMemberSelector::Identifier(property_name) = &property_access.property else {
        return;
    };

    let object_type = match artifacts.get_expression_type(property_access.object) {
        Some(object_type) => object_type,
        None => match get_block_expression_id(property_access.object, context, block_context)
            .and_then(|object_id| block_context.locals.get(&object_id))
        {
            Some(object_type) => object_type.as_ref(),
            None => return,
        },
    };

    let objects = object_type.types.iter().flat_map(|atomic| match atomic {
        TAtomic::GenericParameter(parameter) => parameter.constraint.types.iter(),
        atomic => std::slice::from_ref(atomic).iter(),
    });

    for atomic in objects {
        let TAtomic::Object(object) = atomic else {
            continue;
        };

        let Some(class_name) = object.get_name() else {
            continue;
        };

        let qualified_property_name = concat_word!(b"$", property_name.value);
        let Some(property_metadata) =
            context.codebase.get_declaring_property(class_name.as_bytes(), qualified_property_name.as_bytes())
        else {
            continue;
        };

        let class_is_readonly =
            context.codebase.get_class_like(class_name.as_bytes()).is_some_and(|class| class.flags.is_readonly());
        let flags = context
            .codebase
            .get_property_flags(class_name.as_bytes(), qualified_property_name.as_bytes())
            .unwrap_or(property_metadata.flags);
        let is_documented = flags.is_docblock_readonly();
        let is_readonly = (flags.is_readonly() || class_is_readonly)
            && !(is_documented
                && context
                    .codebase
                    .get_declaring_property_class(class_name.as_bytes(), qualified_property_name.as_bytes())
                    .is_some_and(|declaring_class| {
                        is_member_visible_from_scope(
                            context.codebase,
                            effective_write_visibility(property_metadata, flags, context.settings.version),
                            declaring_class.as_bytes(),
                            ProtectedMember::Property(qualified_property_name),
                            block_context.scope.get_class_like_name(),
                        )
                    })
                && may_write_documented_property(
                    context,
                    block_context,
                    flags,
                    get_block_expression_id(property_access.object, context, block_context)
                        .as_ref()
                        .map(|id| id.as_bytes()),
                ));

        let qualified = format!("{}::${}", BytesDisplay(class_name.as_bytes()), BytesDisplay(property_name.value));

        if unsets_item {
            if is_readonly
                && artifacts
                    .get_expression_type(property)
                    .is_some_and(|property_type| property_type.types.iter().all(TAtomic::is_array))
            {
                context.collector.report_with_code(
                    IssueCode::InvalidUnset,
                    Issue::error(format!("Cannot unset an item of readonly property `{qualified}`."))
                        .with_annotation(
                            Annotation::primary(value.span()).with_message("This item belongs to a readonly property."),
                        )
                        .with_annotation(Annotation::secondary(unset_keyword_span).with_message("`unset` used here."))
                        .with_note(if is_documented {
                            DOCUMENTED_READONLY_NOTE
                        } else {
                            "Unsetting an item modifies the readonly property, which throws an `Error` at runtime."
                        })
                        .with_help("Build a new array without the item where the property is initialized."),
                );
            }

            return;
        }

        if !is_readonly
            && property_metadata.write_visibility != property_metadata.read_visibility
            && let Some(declaring_class) =
                context.codebase.get_declaring_property_class(class_name.as_bytes(), qualified_property_name.as_bytes())
            && !is_member_visible_from_scope(
                context.codebase,
                property_metadata.write_visibility,
                declaring_class.as_bytes(),
                ProtectedMember::Property(qualified_property_name),
                block_context.scope.get_class_like_name(),
            )
        {
            let visibility = property_metadata.write_visibility;
            context.collector.report_with_code(
                IssueCode::InvalidUnset,
                Issue::error(format!("Cannot unset {visibility}(set) property `{qualified}` from this scope."))
                    .with_annotation(
                        Annotation::primary(value.span())
                            .with_message(format!("This property can only be modified from {visibility} scope.")),
                    )
                    .with_annotation(Annotation::secondary(unset_keyword_span).with_message("`unset` used here."))
                    .with_note("Unsetting a property is a write, and its set visibility forbids writes here.")
                    .with_help("Remove this property from the `unset` statement, or unset it inside the class."),
            );

            return;
        }

        if is_readonly {
            context.collector.report_with_code(
                IssueCode::InvalidUnset,
                Issue::error(format!("Cannot unset readonly property `{qualified}`."))
                    .with_annotation(
                        Annotation::primary(value.span()).with_message("This readonly property cannot be unset."),
                    )
                    .with_annotation(Annotation::secondary(unset_keyword_span).with_message("`unset` used here."))
                    .with_note(if is_documented {
                        DOCUMENTED_READONLY_NOTE
                    } else {
                        "Unsetting a readonly property throws an `Error` at runtime."
                    })
                    .with_help("Remove this property from the `unset` statement."),
            );

            return;
        }

        if !property_metadata.hooks.is_empty() || property_metadata.flags.is_virtual_property() {
            context.collector.report_with_code(
                IssueCode::InvalidUnset,
                Issue::error(format!("Cannot unset hooked property `{qualified}`."))
                    .with_annotation(
                        Annotation::primary(value.span()).with_message("This hooked property cannot be unset."),
                    )
                    .with_annotation(Annotation::secondary(unset_keyword_span).with_message("`unset` used here."))
                    .with_note("Unsetting a property that declares hooks throws an `Error` at runtime.")
                    .with_help("Remove this property from the `unset` statement."),
            );

            return;
        }
    }
}
