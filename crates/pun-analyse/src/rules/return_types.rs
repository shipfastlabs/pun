use std::sync::{Arc, LazyLock, Mutex};

use foldhash::HashSet;
use mago_analyzer::plugin::HookResult;
use mago_analyzer::plugin::PluginRegistry;
use mago_analyzer::plugin::context::{HookContext, InvocationInfo, ProviderContext};
use mago_analyzer::plugin::hook::{ExpressionHookResult, FunctionCallHook};
use mago_analyzer::plugin::libraries::stdlib::array::ArrayMapProvider;
use mago_analyzer::plugin::provider::Provider;
use mago_analyzer::plugin::provider::ProviderMeta;
use mago_analyzer::plugin::provider::function::{
    CallbackInvocation, FunctionReturnTypeProvider, FunctionTarget,
};
use mago_analyzer::plugin::provider::method::{MethodReturnTypeProvider, MethodTarget};
use mago_codex::identifier::function_like::FunctionLikeIdentifier;
use mago_codex::metadata::CodebaseMetadata;
use mago_codex::ttype::atomic::TAtomic;
use mago_codex::ttype::atomic::array::TArray;
use mago_codex::ttype::atomic::array::key::ArrayKey;
use mago_codex::ttype::atomic::array::keyed::KnownItems;
use mago_codex::ttype::atomic::array::keyed::TKeyedArray;
use mago_codex::ttype::atomic::array::list::TList;
use mago_codex::ttype::atomic::callable::TCallable;
use mago_codex::ttype::atomic::scalar::TScalar;
use mago_codex::ttype::atomic::scalar::string::{TString, TStringCasing};
use mago_codex::ttype::cast::cast_atomic_to_callable;
use mago_codex::ttype::combiner::CombinerOptions;
use mago_codex::ttype::comparator::{ComparisonResult, union_comparator};
use mago_codex::ttype::expander::get_parameter_dependent_signature_of_function_like_identifier;
use mago_codex::ttype::union::TUnion;
use mago_codex::ttype::{
    combine_union_types, get_array_parameters, get_bool, get_false, get_int, get_int_or_string,
    get_int_range, get_iterable_parameters, get_keyed_array, get_literal_int, get_mixed, get_never,
    get_non_negative_int, get_null, get_truthy_string, intersect_union_types,
};
use mago_span::{HasSpan, Span};
use mago_syntax::cst::{
    CompositeString, Expression, FunctionCall, Literal, PartialApplication, StringPart, Variable,
};
use pun_phpstan::types::Tri;

pub(super) fn registry(
    contents: &[u8],
    names: &mago_names::ResolvedNames<'_>,
    extensions: &[&dyn crate::AnalyseExtension],
) -> PluginRegistry {
    let mut registry = PluginRegistry::new();
    for extension in extensions {
        extension.register(&mut registry, contents, names);
    }
    registry.register_function_provider(Benevolent);
    registry.register_function_provider(ConstantSprintf);
    registry.register_function_provider(ReplaceOfMixed);
    registry.register_function_provider(StrtotimeOfMixed);
    registry.register_function_provider(Hrtime);
    registry.register_function_provider(GetClass);
    registry.register_function_provider(ClassRelations);
    // IteratorToArrayFunctionReturnTypeExtension: the iterable value type, which reads an intersection's members
    registry.register_function_provider(
        mago_analyzer::plugin::libraries::stdlib::spl::IteratorToArrayProvider,
    );
    registry.register_function_provider(
        mago_analyzer::plugin::libraries::stdlib::array::ArrayIsListProvider,
    );
    registry.register_function_provider(ConstantArrayMap);
    registry.register_function_provider(
        mago_analyzer::plugin::libraries::stdlib::json::JsonEncodeProvider,
    );
    registry.register_function_provider(super::array_column::ArrayColumn);
    registry.register_function_provider(ParseUrl);
    registry.register_function_provider(MinMax);
    registry.register_function_provider(Pow);
    registry.register_function_provider(MbConvertEncoding);
    registry.register_function_provider(
        mago_analyzer::plugin::libraries::stdlib::constant::ConstantProvider,
    );
    let builtins = BuiltinFunctions::default();
    registry.register_function_call_hook(builtins.clone());
    registry.register_function_provider(builtins);
    registry.register_method_provider(ClosureMethods(contents.to_vec()));
    registry.register_function_provider(super::array_fill::ArrayFill);
    registry.register_function_provider(super::proc_open::ProcOpen);
    registry.register_function_provider(super::compact::Compact);
    registry.register_function_provider(super::array_sum::ArraySum);
    registry.register_function_provider(super::range::Range);
    registry.register_function_provider(super::array_merge::ArrayMerge);
    registry.register_function_provider(super::argument_based::ArgumentBased);
    registry.register_function_assertion_provider(super::in_array::InArray);
    registry.register_function_provider(super::date_format::DateFormat);
    registry.register_function_provider(super::date_format::Date);
    registry.register_method_provider(super::date_format::DateFormat);
    registry.register_method_provider(super::randomizer::Randomizer);
    registry.register_method_provider(super::enum_methods::EnumMethods);
    registry.register_method_provider(super::exception_codes::ExceptionCodes);
    registry.register_function_provider(super::flip_intersect::FlipIntersect);
    registry.register_function_assertion_provider(super::str_containing::StrContaining);
    registry
}

struct MinMax;

impl Provider for MinMax {
    fn meta() -> &'static ProviderMeta {
        &META
    }
}

impl FunctionReturnTypeProvider for MinMax {
    fn targets() -> FunctionTarget {
        FunctionTarget::ExactMultiple(&[b"min", b"max"])
    }

    fn get_return_type(
        &self,
        context: &ProviderContext<'_, '_, '_>,
        invocation: &InvocationInfo<'_, '_, '_>,
    ) -> Option<TUnion> {
        use mago_analyzer::plugin::libraries::stdlib::math::{MaxProvider, MinProvider};
        let count = invocation.argument_count();
        if count >= 3 {
            for index in 0..count {
                let argument = invocation.get_argument(index, &[])?;
                context
                    .get_expression_type(argument)?
                    .get_single_literal_int_value()?;
            }
        }
        if invocation.function_name().eq_ignore_ascii_case("max") {
            MaxProvider.get_return_type(context, invocation)
        } else {
            MinProvider.get_return_type(context, invocation)
        }
    }
}

struct ConstantArrayMap;

impl ConstantArrayMap {
    fn applies(
        context: &ProviderContext<'_, '_, '_>,
        invocation: &InvocationInfo<'_, '_, '_>,
    ) -> bool {
        let Some(callback) = invocation
            .get_argument(0, &[b"callback"])
            .and_then(|callback| context.get_expression_type(callback))
        else {
            return false;
        };
        // ArrayMapFunctionReturnTypeExtension prices the callback with the array's values: Pun does so for constant
        // arrays and for a callback whose return names its own templates (`$basket->get(...)`)
        let templated = matches!(callback.types.as_ref(), [TAtomic::Callable(callable)]
            if callable.get_signature().and_then(|s| s.get_return_type()).is_some_and(|t| t.has_template_types()));
        invocation.argument_count() == 2
            && (callback.is_null()
                || templated
                || invocation
                    .get_argument(1, &[b"array"])
                    .and_then(|array| context.get_expression_type(array))
                    .and_then(TUnion::get_single_array)
                    .is_some_and(|array| match array {
                        TArray::Keyed(keyed) => {
                            keyed.known_items.is_some() != keyed.parameters.is_some()
                        }
                        TArray::List(list) => {
                            list.known_elements.is_some() && list.element_type.is_never()
                        }
                    }))
    }

    /// The arrays of a call with two or more of them, each a plain positional argument.
    fn arrays<'ast, 'arena>(
        invocation: &InvocationInfo<'_, 'ast, 'arena>,
    ) -> Option<Vec<&'ast Expression<'arena>>> {
        let arguments = invocation.arguments();
        if arguments.len() < 3
            || arguments
                .iter()
                .any(|argument| argument.is_unpacked() || !argument.is_positional())
        {
            return None;
        }
        arguments[1..]
            .iter()
            .map(|argument| argument.value())
            .collect()
    }

    /// Each array's iterable value type.
    fn values(
        context: &ProviderContext<'_, '_, '_>,
        arrays: &[&Expression<'_>],
    ) -> Option<Vec<TUnion>> {
        let codebase = context.codebase();
        arrays
            .iter()
            .map(|array| {
                let array = context.get_expression_type(*array)?;
                let values = array.types.iter().map(|atomic| match atomic {
                    TAtomic::Array(array) => get_array_parameters(array, codebase).1,
                    _ => get_iterable_parameters(atomic, codebase)
                        .map_or_else(get_mixed, |(_, value)| value),
                });
                values.reduce(|a, b| {
                    combine_union_types(&a, &b, codebase, CombinerOptions::default())
                })
            })
            .collect()
    }

    /// `getArraySize()->getConstantScalarValues()` when it is a single size.
    fn size(array: &TUnion) -> Option<usize> {
        let sizes = array.types.iter().map(|atomic| match atomic {
            TAtomic::Array(TArray::List(list)) if list.element_type.is_never() => list.known_count,
            TAtomic::Array(TArray::Keyed(keyed)) if keyed.parameters.is_none() => keyed
                .known_items
                .as_ref()
                .filter(|items| items.values().all(|(optional, _)| !optional))
                .map(|items| items.len()),
            _ => None,
        });
        let sizes: Option<Vec<usize>> = sizes.collect();
        let sizes = sizes?;
        let first = *sizes.first()?;
        sizes.iter().all(|size| *size == first).then_some(first)
    }

    /// ArrayMapFunctionReturnTypeExtension with two or more arrays: a list whose values are the callback's return
    /// for the arrays' values, or with a `null` callback a tuple of those values, each nullable unless the arrays
    /// have one equal size or are the same variable.
    fn multiple(
        context: &ProviderContext<'_, '_, '_>,
        invocation: &InvocationInfo<'_, '_, '_>,
    ) -> Option<TUnion> {
        let arrays = Self::arrays(invocation)?;
        let callback = invocation.get_argument(0, &[b"callback"])?;
        let values = Self::values(context, &arrays)?;
        let value = if context.get_expression_type(callback)?.is_null() {
            let types = (arrays.iter())
                .map(|array| context.get_expression_type(*array))
                .collect::<Option<Vec<_>>>()?;
            let expected = Self::size(types[0]);
            let same_size = (expected.is_some() && types.iter().all(|t| Self::size(t) == expected))
                || arrays.iter().all(|array| match (array, arrays[0]) {
                    (
                        Expression::Variable(Variable::Direct(a)),
                        Expression::Variable(Variable::Direct(b)),
                    ) => a.name == b.name,
                    _ => false,
                });
            let tuple = values
                .into_iter()
                .map(|v| if same_size { v } else { v.as_nullable() })
                .enumerate()
                .map(|(index, v)| (index, (false, v)))
                .collect();
            TUnion::from_atomic(TAtomic::Array(TArray::List(TList::from_known_elements(
                tuple,
            ))))
        } else {
            context
                .get_callback_return_type(callback, &values)
                .cloned()
                .unwrap_or_else(get_mixed)
        };
        let mut list = TList::new(Arc::new(value));
        list.non_empty = context
            .get_expression_type(arrays[0])?
            .types
            .iter()
            .all(|atomic| matches!(atomic, TAtomic::Array(array) if array.is_non_empty()));
        Some(TUnion::from_atomic(TAtomic::Array(TArray::List(list))))
    }
}

impl Provider for ConstantArrayMap {
    fn meta() -> &'static ProviderMeta {
        &META
    }
}

impl FunctionReturnTypeProvider for ConstantArrayMap {
    fn targets() -> FunctionTarget {
        FunctionTarget::Exact(b"array_map")
    }

    fn callback_invocations<'ast, 'arena>(
        &self,
        context: &ProviderContext<'_, '_, '_>,
        invocation: &InvocationInfo<'_, 'ast, 'arena>,
    ) -> Vec<CallbackInvocation<'ast, 'arena>> {
        if let Some(arrays) = Self::arrays(invocation) {
            let Some(callback) = invocation.get_argument(0, &[b"callback"]) else {
                return Vec::new();
            };
            if context
                .get_expression_type(callback)
                .is_none_or(TUnion::is_null)
            {
                return Vec::new();
            }
            return Self::values(context, &arrays)
                .map(|arguments| CallbackInvocation {
                    callback,
                    arguments,
                })
                .into_iter()
                .collect();
        }
        if !Self::applies(context, invocation) {
            return Vec::new();
        }
        ArrayMapProvider.callback_invocations(context, invocation)
    }

    fn get_return_type(
        &self,
        context: &ProviderContext<'_, '_, '_>,
        invocation: &InvocationInfo<'_, '_, '_>,
    ) -> Option<TUnion> {
        if Self::arrays(invocation).is_some() {
            return Self::multiple(context, invocation);
        }
        if !Self::applies(context, invocation) {
            return None;
        }
        let array = invocation
            .get_argument(1, &[b"array"])
            .and_then(|array| context.get_expression_type(array))
            .and_then(TUnion::get_single_array);
        // ArrayMapFunctionReturnTypeExtension: one array that is not a shape keeps its keys and its non-emptiness,
        // its values are the callback's return type; with a null callback the array is returned as it is
        let callback = invocation.get_argument(0, &[b"callback"])?;
        if let Some(TArray::Keyed(keyed)) = array
            && keyed.known_items.is_none()
            && let Some((key, value)) = keyed.parameters.as_ref()
            && !context
                .get_expression_type(callback)
                .is_some_and(TUnion::is_null)
        {
            let returned = context
                .get_callback_return_type(callback, std::slice::from_ref(&**value))?
                .clone();
            if returned.has_template_types() {
                return None;
            }
            let mapped = TKeyedArray::new_with_parameters(Arc::clone(key), Arc::new(returned))
                .with_non_empty(keyed.is_non_empty());
            return Some(TUnion::from_atomic(TAtomic::Array(TArray::Keyed(mapped))));
        }
        ArrayMapProvider.get_return_type(context, invocation)
    }
}

pub(super) fn benevolent(mut t: TUnion) -> TUnion {
    t.set_ignore_nullable_issues(true);
    t.set_ignore_falsable_issues(true);
    t
}

pub(super) fn is_benevolent(t: &TUnion) -> bool {
    t.ignore_nullable_issues() && t.ignore_falsable_issues()
}

static META: ProviderMeta = ProviderMeta::new("pun", "pun", "PHPStan's dynamic return types");

static DIGITS: LazyLock<pcre2::bytes::Regex> =
    LazyLock::new(|| pcre2::bytes::Regex::new("^[0-9]+$").unwrap());

#[derive(Clone, Default)]
struct BuiltinFunctions(Arc<Mutex<HashSet<Span>>>);

impl Provider for BuiltinFunctions {
    fn meta() -> &'static ProviderMeta {
        &META
    }
}

impl FunctionReturnTypeProvider for BuiltinFunctions {
    fn targets() -> FunctionTarget {
        FunctionTarget::ExactMultiple(&[
            b"array_rand",
            b"array_slice",
            b"rand",
            b"mt_rand",
            b"random_int",
            b"strlen",
            b"str_repeat",
            b"filter_input",
            b"filter_var",
            b"count",
            b"sizeof",
            b"array_replace",
        ])
    }

    fn get_return_type(
        &self,
        context: &ProviderContext<'_, '_, '_>,
        invocation: &InvocationInfo<'_, '_, '_>,
    ) -> Option<TUnion> {
        if invocation.function_name().eq_ignore_ascii_case("count")
            || invocation.function_name().eq_ignore_ascii_case("sizeof")
        {
            let array = context.get_expression_type(invocation.get_argument(0, &[b"value"])?)?;
            let arrays = array
                .types
                .iter()
                .map(|atomic| {
                    if let TAtomic::Array(array) = atomic {
                        Some(array)
                    } else {
                        None
                    }
                })
                .collect::<Option<Vec<_>>>()?;
            if invocation.get_argument(1, &[b"mode"]).is_some_and(|mode| {
                context
                    .get_expression_type(mode)
                    .and_then(TUnion::get_single_literal_int_value)
                    != Some(0)
            }) && arrays.iter().any(|array| {
                let (_, values) = get_array_parameters(array, context.codebase());
                values
                    .types
                    .iter()
                    .any(|value| value.is_array() || value.is_mixed())
            }) {
                return arrays
                    .iter()
                    .all(|array| array.is_non_empty())
                    .then(|| get_int_range(Some(1), None));
            }
            return Some(TArray::get_union_size(&arrays, context.codebase()));
        }
        if invocation
            .function_name()
            .eq_ignore_ascii_case("str_repeat")
        {
            if !self.0.lock().unwrap().contains(&invocation.span()) {
                return Some(mago_codex::ttype::get_string());
            }
            let (Some(input), Some(count)) = (
                invocation.get_argument(0, &[b"string"]),
                invocation.get_argument(1, &[b"times"]),
            ) else {
                return Some(mago_codex::ttype::get_string());
            };
            return Some(StrRepeat::return_type(
                context.get_expression_type(input)?,
                context.get_expression_type(count)?,
            ));
        }
        if invocation
            .function_name()
            .eq_ignore_ascii_case("filter_input")
            || invocation
                .function_name()
                .eq_ignore_ascii_case("filter_var")
        {
            if !self.0.lock().unwrap().contains(&invocation.span()) {
                return None;
            }
            return FilterFunctions::return_type(context, invocation);
        }
        if invocation.function_name().eq_ignore_ascii_case("strlen") {
            if !self.0.lock().unwrap().contains(&invocation.span()) {
                return None;
            }
            let input = context.get_expression_type(invocation.get_argument(0, &[b"string"])?)?;
            return Strlen::return_type(input);
        }
        if invocation.function_name().eq_ignore_ascii_case("rand")
            || invocation.function_name().eq_ignore_ascii_case("mt_rand")
            || invocation
                .function_name()
                .eq_ignore_ascii_case("random_int")
        {
            return RandomInt::get_return_type(context, invocation);
        }
        if invocation
            .function_name()
            .eq_ignore_ascii_case("array_replace")
        {
            return Self::array_replace(context, invocation);
        }
        let array = context.get_expression_type(invocation.get_argument(0, &[b"array"])?)?;
        if invocation
            .function_name()
            .eq_ignore_ascii_case("array_rand")
        {
            let (keys, empty) = Self::iterable_keys(array, context.codebase());
            let keys = if empty {
                get_int_or_string()
            } else {
                intersect_union_types(&keys, &get_int_or_string(), context.codebase())
                    .unwrap_or_else(get_never)
            };
            let Some(num) = invocation.get_argument(1, &[b"num"]) else {
                return Some(keys);
            };
            let num = context.get_expression_type(num)?;
            if Self::count_in_range(num, 1, Some(1)) {
                return Some(keys);
            }
            let list = TUnion::from_atomic(TAtomic::Array(TArray::List(TList::new_non_empty(
                Arc::new(keys.clone()),
            ))));
            return Some(if Self::count_in_range(num, 2, None) {
                list
            } else {
                combine_union_types(&keys, &list, context.codebase(), CombinerOptions::default())
            });
        }
        let offset = context.get_expression_type(invocation.get_argument(1, &[b"offset"])?)?;
        let length = match invocation.get_argument(2, &[b"length"]) {
            Some(e) => context.get_expression_type(e)?.clone(),
            None => get_null(),
        };
        let preserve = match invocation.get_argument(3, &[b"preserve_keys"]) {
            Some(e) => context.get_expression_type(e)?.clone(),
            None => get_false(),
        };
        if array.is_mixed() {
            return Some(get_keyed_array(get_mixed(), get_mixed()));
        }
        if array.types.iter().any(|a| {
            matches!(
                a,
                TAtomic::GenericParameter(_) | TAtomic::Iterable(_) | TAtomic::Reference(_)
            )
        }) {
            return None;
        }
        let [TAtomic::Array(array)] = array.types.as_ref() else {
            return if array.types.iter().any(|a| matches!(a, TAtomic::Array(_))) {
                None
            } else {
                Some(get_never())
            };
        };
        let preserve = if preserve.is_true() {
            Some(true)
        } else if preserve.types.iter().all(|a| match a {
            TAtomic::Scalar(TScalar::Bool(b)) => b.is_false(),
            TAtomic::Mixed(_) | TAtomic::GenericParameter(_) | TAtomic::Reference(_) => false,
            _ => true,
        }) {
            Some(false)
        } else {
            None
        };
        Some(TUnion::from_atomic(Self::slice(
            context.codebase(),
            array,
            offset,
            &length,
            preserve,
        )?))
    }
}

impl FunctionCallHook for BuiltinFunctions {
    fn before_function_call(
        &self,
        call: &FunctionCall<'_>,
        _: &mut HookContext<'_, '_>,
    ) -> HookResult<ExpressionHookResult> {
        let eligible = match super::types::flow::unparen(call.function) {
            Expression::Identifier(_) | Expression::Literal(Literal::String(_)) => true,
            Expression::CompositeString(CompositeString::Document(document)) => document
                .parts
                .iter()
                .all(|part| matches!(part, StringPart::Literal(_))),
            Expression::PartialApplication(PartialApplication::Function(function)) => {
                matches!(function.function, Expression::Identifier(_))
                    && function.argument_list.is_first_class_callable()
            }
            _ => false,
        };
        if eligible {
            self.0.lock().unwrap().insert(call.span());
        }
        Ok(ExpressionHookResult::Continue)
    }
}

struct FilterFunctions;

impl FilterFunctions {
    const REQUIRE_ARRAY: i64 = 16777216;
    const FORCE_ARRAY: i64 = 67108864;
    const NULL_ON_FAILURE: i64 = 134217728;

    fn return_type(
        context: &ProviderContext<'_, '_, '_>,
        invocation: &InvocationInfo<'_, '_, '_>,
    ) -> Option<TUnion> {
        let input_function = invocation
            .function_name()
            .eq_ignore_ascii_case("filter_input");
        let position = usize::from(input_function);
        let input = context
            .get_expression_type(invocation.get_argument(position, &[b"value", b"var_name"])?)?;
        if input_function {
            let source = context.get_expression_type(invocation.get_argument(0, &[b"type"])?)?;
            if !source.is_int()
                || ![0, 1, 2, 4, 5].iter().any(|value| {
                    source.types.iter().any(|a| {
                        a.get_minimum_int_value().is_none_or(|min| min <= *value)
                            && a.get_maximum_int_value().is_none_or(|max| max >= *value)
                    })
                })
            {
                return Some(get_never());
            }
        }
        let filter =
            context.get_expression_type(invocation.get_argument(position + 1, &[b"filter"])?)?;
        let filter = filter.get_single_literal_int_value();
        if filter.is_none() && !input_function {
            return Some(get_mixed());
        }
        if let Some(filter) = filter
            && matches!(filter, 259 | 272..=274 | 276 | 277 | 513..=520 | 523)
        {
            return None;
        }
        let flags = match invocation.get_argument(position + 2, &[b"options"]) {
            Some(flags) => context.get_expression_type(flags)?.clone(),
            None => get_literal_int(0),
        };
        if Self::has_flag(&flags, 268435456, context.codebase()).yes() {
            return None;
        }
        if !input_function {
            return Some(filter.map_or_else(get_mixed, |filter| {
                Self::filter(input, filter, &flags, context.codebase())
            }));
        }
        let missing = match Self::has_flag(&flags, Self::NULL_ON_FAILURE, context.codebase()) {
            Tri::Yes => get_false(),
            Tri::No => get_null(),
            Tri::Maybe => Self::union(&get_false(), &get_null(), context.codebase()),
        };
        if Self::query(input, TAtomic::is_any_string).no() {
            return Some(missing);
        }
        Some(Self::union(
            &filter.map_or_else(get_mixed, |filter| {
                Self::filter(&get_mixed(), filter, &flags, context.codebase())
            }),
            &missing,
            context.codebase(),
        ))
    }

    fn union(a: &TUnion, b: &TUnion, codebase: &CodebaseMetadata) -> TUnion {
        combine_union_types(a, b, codebase, CombinerOptions::default())
    }

    fn query(input: &TUnion, predicate: fn(&TAtomic) -> bool) -> Tri {
        let mut result = None;
        for atomic in input.types.iter() {
            let part = match atomic {
                TAtomic::Mixed(_) => Tri::Maybe,
                TAtomic::GenericParameter(template) => Self::query(&template.constraint, predicate),
                _ => Tri::from(predicate(atomic)),
            };
            result = Some(match result {
                Some(previous) if previous != part => Tri::Maybe,
                _ => part,
            });
        }
        result.unwrap_or(Tri::Yes)
    }

    fn offset(input: &TUnion, name: &[u8], codebase: &CodebaseMetadata) -> (Tri, TUnion) {
        let mut presence = None;
        let mut value = get_never();
        for atomic in input.types.iter() {
            let (part, ty) = match atomic {
                TAtomic::Array(TArray::Keyed(array)) => {
                    match array.known_items.as_ref().and_then(|items| {
                        items
                            .iter()
                            .find(|(key, _)| key.get_string() == Some(name))
                            .map(|(_, item)| item)
                    }) {
                        Some((optional, ty)) => {
                            (if *optional { Tri::Maybe } else { Tri::Yes }, ty.clone())
                        }
                        None => (Tri::No, get_never()),
                    }
                }
                TAtomic::Array(TArray::List(_)) => (Tri::No, get_never()),
                _ => (Tri::Maybe, get_mixed()),
            };
            presence = Some(match presence {
                Some(previous) if previous != part => Tri::Maybe,
                _ => part,
            });
            value = Self::union(&value, &ty, codebase);
        }
        (presence.unwrap_or(Tri::No), value)
    }

    fn constant_array(input: &TUnion) -> bool {
        input
            .types
            .iter()
            .all(|a| matches!(a, TAtomic::Array(array) if array.is_sealed()))
    }

    fn scalar_ints(input: &TUnion) -> Option<Vec<i64>> {
        let mut values = Vec::new();
        for atomic in input.types.iter() {
            match atomic {
                TAtomic::Null => values.push(0),
                TAtomic::Scalar(TScalar::Integer(int)) => values.push(int.get_literal_value()?),
                TAtomic::Scalar(TScalar::Float(float)) => {
                    let value = float.get_literal_value()?;
                    let magnitude = (value.trunc() % 18446744073709551616.0).abs() as u64;
                    values.push(if value.is_sign_negative() {
                        magnitude.wrapping_neg()
                    } else {
                        magnitude
                    } as i64);
                }
                TAtomic::Scalar(TScalar::Bool(boolean)) if boolean.is_general() => {
                    values.extend([0, 1]);
                }
                TAtomic::Scalar(TScalar::Bool(boolean)) => {
                    values.push(i64::from(boolean.is_true()));
                }
                TAtomic::Scalar(TScalar::String(string)) => {
                    let regex = pcre2::bytes::Regex::new(r"\A[ \t\n\r\x0b\x0c]*([+-]?(?:[0-9]+(?:\.[0-9]*)?|\.[0-9]+)(?:[eE][+-]?[0-9]+)?)").unwrap();
                    let captures = regex.captures(string.get_known_literal_value()?).unwrap();
                    values.push(captures.map_or(0, |captures| {
                        let number =
                            std::str::from_utf8(captures.get(1).unwrap().as_bytes()).unwrap();
                        number
                            .parse()
                            .unwrap_or_else(|_| pun_tokens::php_compat::intval(number))
                    }));
                }
                _ => return None,
            }
        }
        Some(values)
    }

    fn has_flag(input: &TUnion, flag: i64, codebase: &CodebaseMetadata) -> Tri {
        let flags = if Self::constant_array(input) {
            let (present, flags) = Self::offset(input, b"flags", codebase);
            match present {
                Tri::No => get_literal_int(0),
                Tri::Yes => flags,
                Tri::Maybe => Self::union(&flags, &get_literal_int(0), codebase),
            }
        } else {
            input.clone()
        };
        let Some(values) = Self::scalar_ints(&flags).filter(|values| !values.is_empty()) else {
            return Tri::Maybe;
        };
        let first = values[0] & flag == flag;
        if values.iter().all(|value| (*value & flag == flag) == first) {
            Tri::from(first)
        } else {
            Tri::Maybe
        }
    }

    fn array_parameters(input: &TUnion, codebase: &CodebaseMetadata) -> (TUnion, TUnion) {
        input
            .types
            .iter()
            .filter_map(|atomic| {
                if let TAtomic::Array(array) = atomic {
                    let (_, value) = get_array_parameters(array, codebase);
                    let key = BuiltinFunctions::iterable_keys(
                        &TUnion::from_atomic(atomic.clone()),
                        codebase,
                    )
                    .0;
                    Some((key, value))
                } else {
                    atomic.map_generic_parameter_constraint(|constraint| {
                        Self::array_parameters(constraint, codebase)
                    })
                }
            })
            .fold(
                (get_never(), get_never()),
                |(keys, values), (key, value)| {
                    (
                        Self::union(&keys, &key, codebase),
                        Self::union(&values, &value, codebase),
                    )
                },
            )
    }

    fn filter(input: &TUnion, filter: i64, flags: &TUnion, codebase: &CodebaseMetadata) -> TUnion {
        let (options_present, options) = Self::offset(flags, b"options", codebase);
        let has_options = Self::query(flags, TAtomic::is_array).and(options_present);
        let option = |name| {
            (has_options.yes() && Self::constant_array(&options))
                .then(|| Self::offset(&options, name, codebase))
                .filter(|(present, _)| present.yes())
                .map(|(_, ty)| ty)
        };
        let default = option(b"default").unwrap_or_else(|| {
            match Self::has_flag(flags, Self::NULL_ON_FAILURE, codebase) {
                Tri::Yes => get_null(),
                Tri::No => get_false(),
                Tri::Maybe => Self::union(&get_false(), &get_null(), codebase),
            }
        });
        let require = Self::has_flag(flags, Self::REQUIRE_ARRAY, codebase);
        if require.maybe() {
            return get_mixed();
        }
        let array = Self::query(input, TAtomic::is_array);
        if array.no() && require.yes() {
            return default;
        }
        let force = Self::has_flag(flags, Self::FORCE_ARRAY, codebase);
        if require.no() && force.maybe() {
            return get_mixed();
        }
        let (keys, input) = if array.yes() && (require.yes() || force.yes()) {
            Self::array_parameters(input, codebase)
        } else {
            (get_mixed(), input.clone())
        };
        let exact = if Self::query(&input, |a| matches!(a, TAtomic::Scalar(_))).no()
            && Self::query(&input, TAtomic::is_null).no()
        {
            Some(default.clone())
        } else if filter == 257 {
            Self::exact_integer(&input, &default, flags, codebase)
        } else if filter == 258 {
            Self::exact_boolean(&input, &default)
        } else {
            None
        };
        let mut ty = exact.clone().unwrap_or_else(|| {
            if filter == 257 {
                get_int()
            } else if filter == 258 {
                get_bool()
            } else if filter == 275 {
                get_truthy_string()
            } else {
                get_mixed()
            }
        });
        if filter == 257 {
            ty = Self::apply_range(
                ty,
                option(b"min_range"),
                option(b"max_range"),
                &default,
                codebase,
            );
        }
        if (exact.is_none()
            || has_options.maybe()
            || (input != ty && Self::contains(&input, &ty, codebase)))
            && !Self::contains(&default, &ty, codebase)
        {
            ty = Self::union(&ty, &default, codebase);
        }
        if require.yes() || force.yes() {
            ty = get_keyed_array(keys, ty);
            if require.yes() && !array.yes() {
                ty = Self::union(&ty, &default, codebase);
            }
        }
        ty
    }

    fn contains(container: &TUnion, input: &TUnion, codebase: &CodebaseMetadata) -> bool {
        union_comparator::is_contained_by(
            codebase,
            input,
            container,
            false,
            false,
            false,
            &mut ComparisonResult::default(),
        )
    }

    // FilterFunctionReturnTypeHelper::determineExactType
    fn exact_boolean(input: &TUnion, default: &TUnion) -> Option<TUnion> {
        if input.is_bool() {
            return Some(input.clone());
        }
        if input.is_null() {
            return Some(default.clone());
        }
        None
    }

    fn exact_integer(
        input: &TUnion,
        default: &TUnion,
        flags: &TUnion,
        codebase: &CodebaseMetadata,
    ) -> Option<TUnion> {
        if input.is_int() {
            return Some(input.clone());
        }
        if input.is_true() {
            return Some(get_literal_int(1));
        }
        if input.is_false() || input.is_null() {
            return Some(default.clone());
        }
        if let Some(value) = input.get_single_literal_float_value() {
            let integer = value as i64;
            return Some(
                if value < -(i64::MIN as f64) && value - integer as f64 == 0.0 {
                    get_literal_int(integer)
                } else {
                    default.clone()
                },
            );
        }
        let value = input.get_single_literal_string_value()?;
        let octal = Self::has_flag(flags, 1, codebase);
        let hex = Self::has_flag(flags, 2, codebase);
        if octal.maybe() || hex.maybe() {
            return None;
        }
        for (enabled, pattern, radix) in [
            (octal.yes(), r"\A0[oO][0-7]+\z", 8),
            (hex.yes(), r"\A0[xX][0-9A-Fa-f]+\z", 16),
            (true, r"\A[+-]?(?:0|[1-9][0-9]*)\z", 10),
        ] {
            if enabled
                && pcre2::bytes::Regex::new(pattern)
                    .unwrap()
                    .is_match(value)
                    .unwrap()
            {
                let text = std::str::from_utf8(value).unwrap();
                let integer = if radix == 10 {
                    Some(text.parse().unwrap_or(if text.starts_with('-') {
                        i64::MIN
                    } else {
                        i64::MAX
                    }))
                } else {
                    i64::from_str_radix(&text[2..], radix).ok()
                };
                return Some(integer.map_or_else(|| default.clone(), get_literal_int));
            }
        }
        Some(default.clone())
    }

    fn apply_range(
        ty: TUnion,
        min: Option<TUnion>,
        max: Option<TUnion>,
        default: &TUnion,
        codebase: &CodebaseMetadata,
    ) -> TUnion {
        if !ty.is_int() || (min.is_none() && max.is_none()) {
            return ty;
        }
        let bound = |value: &Option<TUnion>, minimum| {
            value.as_ref().and_then(|value| {
                if let Some(values) = Self::scalar_ints(value).filter(|values| values.len() == 1) {
                    Some(values[0])
                } else {
                    value.get_single_int()?;
                    if minimum {
                        value.get_minimum_int_value()
                    } else {
                        value.get_maximum_int_value()
                    }
                }
            })
        };
        let min = bound(&min, true);
        let max = bound(&max, false);
        if min.zip(max).is_some_and(|(min, max)| min > max) {
            return default.clone();
        }
        let range = if let Some(value) = min
            && min == max
        {
            get_literal_int(value)
        } else {
            get_int_range(min, max)
        };
        if intersect_union_types(&range, &ty, codebase).is_none_or(|ty| ty.is_never()) {
            return default.clone();
        }
        if range != ty && Self::contains(&range, &ty, codebase) {
            return ty;
        }
        if min.is_none() || max.is_none() {
            Self::union(&range, default, codebase)
        } else {
            range
        }
    }
}

struct StrRepeat;

impl StrRepeat {
    fn return_type(input: &TUnion, count: &TUnion) -> TUnion {
        if BuiltinFunctions::count_in_range(count, 0, Some(0)) {
            return mago_codex::ttype::get_literal_string(mago_word::word(b""));
        }
        if BuiltinFunctions::count_in_range(count, i64::MIN, Some(0)) {
            return get_never();
        }
        let strings = Self::strings(input, 0);
        let multiplier = count.get_single_literal_int_value().or_else(|| {
            if let [TAtomic::GenericParameter(template)] = count.types.as_ref() {
                template.constraint.get_single_literal_int_value()
            } else {
                None
            }
        });
        if let (Some(multiplier), Some(strings)) = (multiplier, &strings) {
            let length: u128 = strings
                .iter()
                .map(|string| string.as_bytes().len() as u128 * multiplier as u128)
                .sum();
            if length < 100 {
                let mut values: Vec<_> = strings
                    .iter()
                    .map(|string| {
                        TString::known_literal(mago_word::word(
                            string.as_bytes().repeat(multiplier as usize),
                        ))
                    })
                    .collect();
                values.sort_unstable();
                values.dedup();
                return TUnion::from_vec(
                    values
                        .into_iter()
                        .map(|string| TAtomic::Scalar(TScalar::String(string)))
                        .collect(),
                );
            }
        }
        let positive = BuiltinFunctions::count_in_range(count, 1, None);
        let nonempty = positive && Self::property(input, 0, TString::is_non_empty);
        let truthy = nonempty && Self::property(input, 0, TString::is_truthy);
        let literal = Self::property(input, 0, TString::is_literal_origin);
        let numeric = literal
            && positive
            && Self::property(input, 0, |string| string.is_numeric)
            && strings.as_ref().is_none_or(|strings| {
                strings
                    .iter()
                    .all(|string| DIGITS.is_match(string.as_bytes()).unwrap())
            });
        let lower = Self::property(input, 0, TString::is_lowercase);
        let upper = Self::property(input, 0, TString::is_uppercase);
        let casing = match (lower, upper) {
            (true, true) => TStringCasing::Both,
            (true, false) => TStringCasing::Lowercase,
            (false, true) => TStringCasing::Uppercase,
            (false, false) => TStringCasing::Unspecified,
        };
        TUnion::from_atomic(TAtomic::Scalar(TScalar::String(if literal {
            TString::unspecified_literal_with_props(numeric, truthy, nonempty, false, casing)
        } else {
            TString::general_with_props(numeric, truthy, nonempty, false, casing)
        })))
    }

    fn strings(input: &TUnion, depth: usize) -> Option<Vec<mago_word::Word>> {
        let depth = if input.types.len() > 1 { 0 } else { depth };
        let mut values = Vec::new();
        for atomic in input.types.iter() {
            match atomic {
                TAtomic::GenericParameter(template) => {
                    values.extend(Self::strings(&template.constraint, depth + 1)?);
                }
                TAtomic::Scalar(TScalar::String(string)) if depth <= 1 => {
                    values.push(string.get_known_literal_atom()?);
                }
                TAtomic::Scalar(TScalar::ClassLikeString(string)) if depth <= 1 => {
                    values.push(string.literal_value()?);
                }
                _ if is_benevolent(input) && !atomic.is_any_string() => {}
                _ => return None,
            }
        }
        (!values.is_empty()).then_some(values)
    }

    fn property(input: &TUnion, depth: usize, query: fn(&TString) -> bool) -> bool {
        let depth = if input.types.len() > 1 { 0 } else { depth };
        input.types.iter().all(|atomic| match atomic {
            TAtomic::GenericParameter(template) => {
                Self::property(&template.constraint, depth + 1, query)
            }
            TAtomic::Scalar(TScalar::String(string)) => {
                if depth > 1 && string.is_known_literal() {
                    false
                } else {
                    query(string)
                }
            }
            TAtomic::Scalar(TScalar::ClassLikeString(string))
                if depth == 0 || (depth == 1 && string.is_literal()) =>
            {
                query(
                    &string
                        .literal_value()
                        .map_or_else(TString::truthy, TString::known_literal),
                )
            }
            _ => false,
        })
    }
}

struct Strlen;

impl Strlen {
    fn return_type(input: &TUnion) -> Option<TUnion> {
        if let Some(mut lengths) = Self::lengths(input, 0) {
            lengths.sort_unstable();
            lengths.dedup();
            let min = lengths[0];
            let max = *lengths.last().unwrap();
            return Some(if min == max {
                get_literal_int(min)
            } else if max - min == lengths.len() as i64 - 1 {
                get_int_range(Some(min), Some(max))
            } else {
                TUnion::from_vec(
                    lengths
                        .into_iter()
                        .map(|n| get_literal_int(n).get_single().clone())
                        .collect(),
                )
            });
        }
        Self::positive(input, 0).then(|| get_int_range(Some(1), None))
    }

    fn lengths(input: &TUnion, template_depth: usize) -> Option<Vec<i64>> {
        let depth = if input.types.len() > 1 {
            0
        } else {
            template_depth
        };
        let mut lengths = Vec::new();
        for atomic in input.types.iter() {
            let length = match atomic {
                TAtomic::GenericParameter(parameter) => {
                    lengths.extend(Self::lengths(&parameter.constraint, depth + 1)?);
                    continue;
                }
                TAtomic::Scalar(TScalar::Bool(boolean)) => {
                    if depth > 0 || boolean.is_general() {
                        lengths.extend([0, 1]);
                        continue;
                    }
                    i64::from(boolean.is_true())
                }
                TAtomic::Null => 0,
                TAtomic::Scalar(TScalar::Integer(integer)) if depth <= 1 => {
                    integer.get_literal_value()?.to_string().len() as i64
                }
                TAtomic::Scalar(TScalar::Float(float)) if depth == 0 => {
                    pun_tokens::php_compat::float_to_string(float.get_literal_value()?).len() as i64
                }
                TAtomic::Scalar(TScalar::String(string)) if depth <= 1 => {
                    string.get_known_literal_value()?.len() as i64
                }
                TAtomic::Scalar(TScalar::ClassLikeString(string)) if depth <= 1 => {
                    string.literal_value()?.as_bytes().len() as i64
                }
                _ => return None,
            };
            lengths.push(length);
        }
        Some(lengths)
    }

    fn positive(input: &TUnion, template_depth: usize) -> bool {
        let depth = if input.types.len() > 1 {
            0
        } else {
            template_depth
        };
        input.types.iter().all(|atomic| match atomic {
            TAtomic::GenericParameter(parameter) => {
                Self::positive(&parameter.constraint, depth + 1)
            }
            TAtomic::Scalar(TScalar::Integer(_) | TScalar::Numeric) => true,
            TAtomic::Scalar(TScalar::Float(float)) => depth == 0 || float.is_general(),
            TAtomic::Scalar(TScalar::String(string)) => {
                string.is_non_empty() && (depth <= 1 || !string.is_known_literal())
            }
            TAtomic::Scalar(TScalar::ClassLikeString(string)) => {
                depth == 0 || (depth == 1 && string.is_literal())
            }
            TAtomic::Never => depth == 0,
            _ => false,
        })
    }
}

impl BuiltinFunctions {
    fn array_replace(
        context: &ProviderContext<'_, '_, '_>,
        invocation: &InvocationInfo<'_, '_, '_>,
    ) -> Option<TUnion> {
        let codebase = context.codebase();
        let combine = |a: Option<TUnion>, b: &TUnion| match a {
            Some(a) => combine_union_types(&a, b, codebase, CombinerOptions::default()),
            None => b.clone(),
        };
        let mut items = KnownItems::default();
        let (mut keys, mut values, mut general, mut non_empty) = (None, None, false, false);
        for argument in invocation.arguments() {
            if argument.is_unpacked() {
                return None;
            }
            let ty = context.get_expression_type(argument.value()?)?;
            if let [TAtomic::Array(TArray::Keyed(k))] = ty.types.as_ref()
                && k.parameters.is_none()
            {
                for (key, item) in k.known_items.iter().flat_map(|items| items.iter()) {
                    items.insert(*key, item.clone());
                }
                continue;
            }
            general = true;
            let (key, value) = if ty.types.iter().any(TAtomic::is_mixed) {
                (mago_codex::ttype::get_arraykey(), get_mixed())
            } else {
                let [atomic @ TAtomic::Array(array)] = ty.types.as_ref() else {
                    return None;
                };
                non_empty |= array.is_non_empty();
                get_iterable_parameters(atomic, codebase)?
            };
            for (_, value_type) in items.values_mut() {
                *value_type = combine(Some(value_type.clone()), &value);
            }
            keys = Some(combine(keys, &key));
            values = Some(combine(values, &value));
        }
        if !general {
            return Self::constant_array_replace(context, invocation);
        }
        let mut array = TKeyedArray::new();
        array.non_empty = non_empty || items.values().any(|(optional, _)| !optional);
        array.known_items = (!items.is_empty()).then(|| items.into());
        array.parameters = Some((Arc::new(keys?), Arc::new(values?)));
        Some(TUnion::from_atomic(TAtomic::Array(TArray::Keyed(array))))
    }

    /// `ArrayReplaceFunctionReturnTypeExtension` when every argument is an array shape: each offset of a later
    /// shape replaces the one before it, and an optional one adds its value to the one before it.
    fn constant_array_replace(
        context: &ProviderContext<'_, '_, '_>,
        invocation: &InvocationInfo<'_, '_, '_>,
    ) -> Option<TUnion> {
        let mut items = KnownItems::default();
        for argument in invocation.arguments() {
            let ty = context.get_expression_type(argument.value()?)?;
            let [TAtomic::Array(TArray::Keyed(array))] = ty.types.as_ref() else {
                return None;
            };
            for (key, (optional, value)) in array.known_items.iter().flat_map(|items| items.iter())
            {
                match items.get_mut(key) {
                    Some((_, existing)) if *optional => {
                        *existing = combine_union_types(
                            value,
                            existing,
                            context.codebase(),
                            CombinerOptions::default(),
                        );
                    }
                    Some(existing) => *existing = (false, value.clone()),
                    None => {
                        items.insert(*key, (*optional, value.clone()));
                    }
                }
            }
        }
        let mut array = TKeyedArray::new();
        array.non_empty = items.values().any(|(optional, _)| !optional);
        array.known_items = (!items.is_empty()).then(|| items.into());
        Some(TUnion::from_atomic(TAtomic::Array(TArray::Keyed(array))))
    }

    fn iterable_keys(array: &TUnion, codebase: &CodebaseMetadata) -> (TUnion, bool) {
        let mut keys = get_never();
        let mut empty = true;
        for atomic in array.types.iter() {
            let (part, part_empty) = match atomic {
                TAtomic::GenericParameter(template) => {
                    Self::iterable_keys(&template.constraint, codebase)
                }
                TAtomic::Array(TArray::List(list)) => {
                    if let Some(items) = &list.known_elements
                        && list.element_type.is_never()
                    {
                        let keys = items.keys().fold(get_never(), |keys, key| {
                            combine_union_types(
                                &keys,
                                &get_literal_int(*key as i64),
                                codebase,
                                Default::default(),
                            )
                        });
                        (keys, items.is_empty() && !list.non_empty)
                    } else {
                        (get_non_negative_int(), false)
                    }
                }
                TAtomic::Array(array) => {
                    (get_array_parameters(array, codebase).0, array.is_empty())
                }
                TAtomic::Mixed(_) => (get_int_or_string(), false),
                _ => get_iterable_parameters(atomic, codebase)
                    .map_or_else(|| (get_never(), true), |(keys, _)| (keys, false)),
            };
            keys = combine_union_types(&keys, &part, codebase, CombinerOptions::default());
            empty &= part_empty;
        }
        (keys, empty)
    }

    fn count_in_range(count: &TUnion, min: i64, max: Option<i64>) -> bool {
        count.types.iter().all(|atomic| match atomic {
            TAtomic::Never => true,
            TAtomic::GenericParameter(template) => {
                if template.constraint.types.len() > 1 {
                    Self::count_in_range(&template.constraint, min, max)
                } else {
                    template
                        .constraint
                        .get_single_literal_int_value()
                        .is_some_and(|n| n >= min && max.is_none_or(|max| n <= max))
                }
            }
            _ => {
                (atomic.get_minimum_int_value().is_some_and(|n| n >= min)
                    || (min == i64::MIN && matches!(atomic, TAtomic::Scalar(TScalar::Integer(_)))))
                    && max
                        .is_none_or(|max| atomic.get_maximum_int_value().is_some_and(|n| n <= max))
            }
        })
    }

    fn slice(
        codebase: &CodebaseMetadata,
        array: &TArray,
        offset: &TUnion,
        length: &TUnion,
        preserve: Option<bool>,
    ) -> Option<TAtomic> {
        let empty = || TAtomic::Array(TArray::Keyed(TKeyedArray::default()));
        if array.is_empty() || length.get_single_literal_int_value() == Some(0) {
            return Some(empty());
        }
        if array.is_sealed() {
            let literal_length = if length.is_null() {
                Some(i64::MAX)
            } else {
                length.get_single_literal_int_value()
            };
            if let (Some(offset), Some(length)) =
                (offset.get_single_literal_int_value(), literal_length)
            {
                let items: Vec<_> = match array {
                    TArray::List(list) => list
                        .known_elements
                        .iter()
                        .flat_map(|m| m.iter())
                        .map(|(key, value)| (ArrayKey::Integer(*key as i64), value.clone()))
                        .collect(),
                    TArray::Keyed(keyed) => {
                        if keyed.known_items.as_ref().is_some_and(|m| m.len() > 1) {
                            return None;
                        }
                        keyed
                            .known_items
                            .iter()
                            .flat_map(|m| m.iter())
                            .map(|(k, v)| (*k, v.clone()))
                            .collect()
                    }
                };
                if items.iter().any(|(_, (optional, _))| *optional) {
                    return None;
                }
                let items = Self::slice_known(&items, offset, length, preserve)?;
                return Some(TAtomic::Array(TArray::Keyed(TKeyedArray {
                    non_empty: !items.is_empty(),
                    known_items: Some(Arc::new(items.into_iter().collect())),
                    ..TKeyedArray::default()
                })));
            }
        }
        let (keys, values) = get_array_parameters(array, codebase);
        let from_start = offset.get_single_literal_int_value() == Some(0);
        let non_empty = array.is_non_empty()
            && from_start
            && (length.is_null()
                || (array.is_list()
                    && length.types.iter().all(
                        |a| matches!(a, TAtomic::Scalar(TScalar::Integer(i)) if i.is_positive()),
                    )));
        if (preserve == Some(false) && keys.is_int()) || (array.is_list() && from_start) {
            return Some(TAtomic::Array(TArray::List(TList {
                non_empty,
                ..TList::new(Arc::new(values))
            })));
        }
        Some(TAtomic::Array(TArray::Keyed(TKeyedArray {
            parameters: Some((
                Arc::new(if array.is_list() {
                    get_non_negative_int()
                } else {
                    keys
                }),
                Arc::new(values),
            )),
            non_empty,
            ..TKeyedArray::default()
        })))
    }

    fn slice_known(
        items: &[(ArrayKey, (bool, TUnion))],
        offset: i64,
        length: i64,
        preserve: Option<bool>,
    ) -> Option<Vec<(ArrayKey, (bool, TUnion))>> {
        let count = items.len() as i64;
        let length = if count.saturating_add(length) <= 0 {
            0
        } else {
            length
        };
        let normalized_offset = if count.saturating_add(offset) <= 0 {
            0
        } else {
            offset
        };
        if normalized_offset < 0 && length < 0 && normalized_offset >= length {
            return Some(Vec::new());
        }
        if length < 0 {
            return Self::slice_known(
                &items[..(count + length) as usize],
                offset,
                i64::MAX,
                preserve,
            );
        }
        let offset = normalized_offset;
        let start = if offset < 0 {
            count + offset
        } else {
            offset.min(count)
        };
        let end = start.saturating_add(length).min(count);
        if offset < 0 && preserve != Some(true) && end - start > 1 {
            return None;
        }
        let mut next = 0;
        Some(
            items[start as usize..end as usize]
                .iter()
                .map(|(key, value)| {
                    let key = if preserve != Some(true) && key.is_integer() {
                        let key = ArrayKey::Integer(next);
                        next += 1;
                        key
                    } else {
                        *key
                    };
                    (key, value.clone())
                })
                .collect(),
        )
    }
}

struct RandomInt;

impl RandomInt {
    fn get_return_type(
        context: &ProviderContext<'_, '_, '_>,
        invocation: &InvocationInfo<'_, '_, '_>,
    ) -> Option<TUnion> {
        let min = invocation.get_argument(0, &[b"min"]);
        let max = invocation.get_argument(1, &[b"max"]);
        if invocation.has_no_arguments()
            && !invocation
                .function_name()
                .eq_ignore_ascii_case("random_int")
        {
            return Some(get_non_negative_int());
        }
        let min = Self::to_integer(context.get_expression_type(min?)?);
        let max = Self::to_integer(context.get_expression_type(max?)?);
        let (min, max) = if invocation.function_name().eq_ignore_ascii_case("rand") {
            let both = combine_union_types(&min, &max, context.codebase(), Default::default());
            Self::bounds(&both)
        } else {
            (Self::bounds(&min).0, Self::bounds(&max).1)
        };
        Some(match (min, max) {
            (Some(min), Some(max)) if min > max => get_never(),
            (Some(min), Some(max)) if min == max => get_literal_int(min),
            (None, Some(i64::MIN)) => get_literal_int(i64::MIN),
            (Some(i64::MAX), None) => get_literal_int(i64::MAX),
            _ => get_int_range(min, max),
        })
    }
    fn bounds(ty: &TUnion) -> (Option<i64>, Option<i64>) {
        let ty = if let [TAtomic::GenericParameter(template)] = ty.types.as_ref()
            && template.constraint.types.len() > 1
        {
            &template.constraint
        } else {
            ty
        };
        (ty.get_minimum_int_value(), ty.get_maximum_int_value())
    }

    fn to_integer(ty: &TUnion) -> TUnion {
        TUnion::from_vec(
            ty.types
                .iter()
                .flat_map(|atomic| {
                    let converted = match atomic {
                        TAtomic::Scalar(TScalar::Integer(_)) => TUnion::from_atomic(atomic.clone()),
                        TAtomic::GenericParameter(template) => {
                            if template.constraint.is_int()
                                && template.constraint.get_single_literal_int_value().is_none()
                            {
                                TUnion::from_atomic(atomic.clone())
                            } else if template.constraint.is_bool() {
                                get_int_range(Some(0), Some(1))
                            } else {
                                Self::to_integer(&template.constraint)
                            }
                        }
                        TAtomic::Null => get_literal_int(0),
                        TAtomic::Scalar(TScalar::Bool(value)) => value.value.map_or_else(
                            || get_int_range(Some(0), Some(1)),
                            |value| get_literal_int(i64::from(value)),
                        ),
                        TAtomic::Scalar(TScalar::String(value)) => value
                            .get_known_literal_value()
                            .map_or_else(get_int, |value| {
                                get_literal_int(pun_tokens::php_compat::intval(
                                    &String::from_utf8_lossy(value),
                                ))
                            }),
                        TAtomic::Scalar(TScalar::Float(value)) => {
                            value.get_literal_value().map_or_else(get_int, |value| {
                                let value = value.trunc() % 18446744073709551616.0;
                                let value = if value >= 9223372036854775808.0 {
                                    value - 18446744073709551616.0
                                } else if value < -9223372036854775808.0 {
                                    value + 18446744073709551616.0
                                } else {
                                    value
                                };
                                get_literal_int(value as i64)
                            })
                        }
                        TAtomic::Array(array) => {
                            let constant_empty = match array {
                                TArray::List(list) => {
                                    list.known_elements.is_some() && array.is_empty()
                                }
                                _ => array.is_empty(),
                            };
                            if constant_empty {
                                get_literal_int(0)
                            } else if array.is_non_empty() {
                                get_literal_int(1)
                            } else {
                                get_int_range(Some(0), Some(1))
                            }
                        }
                        _ => get_int(),
                    };
                    converted.types.into_owned()
                })
                .collect(),
        )
    }
}

struct ParseUrl;

impl ParseUrl {
    fn components_array(lowercase: bool) -> TAtomic {
        let string = Self::string(lowercase);
        let items = [
            ("scheme", string.clone()),
            ("host", string.clone()),
            ("port", Self::port()),
            ("user", string.clone()),
            ("pass", string.clone()),
            ("path", string.clone()),
            ("query", string.clone()),
            ("fragment", string),
        ]
        .into_iter()
        .map(|(key, value)| {
            (
                ArrayKey::String(mago_word::word(key.as_bytes())),
                (true, value),
            )
        })
        .collect();
        TAtomic::Array(TArray::Keyed(TKeyedArray::new().with_known_items(items)))
    }

    fn port() -> TUnion {
        get_int_range(Some(0), Some(65535))
    }

    fn string(lowercase: bool) -> TUnion {
        if lowercase {
            TUnion::from_atomic(TAtomic::Scalar(TScalar::String(TString::lowercase())))
        } else {
            mago_codex::ttype::get_string()
        }
    }
}

impl Provider for ParseUrl {
    fn meta() -> &'static ProviderMeta {
        &META
    }
}

impl FunctionReturnTypeProvider for ParseUrl {
    fn targets() -> FunctionTarget {
        FunctionTarget::Exact(b"parse_url")
    }

    fn get_return_type(
        &self,
        context: &ProviderContext<'_, '_, '_>,
        invocation: &InvocationInfo<'_, '_, '_>,
    ) -> Option<TUnion> {
        let url = context.get_expression_type(invocation.get_argument(0, &[b"url"])?)?;
        if !url.types.is_empty()
            && url.types.iter().all(|t| {
                matches!(t, TAtomic::Scalar(TScalar::String(s)) if s.get_known_literal_value().is_some())
            })
        {
            return None;
        }
        let lowercase = !url.types.is_empty()
            && url
                .types
                .iter()
                .all(|t| matches!(t, TAtomic::Scalar(TScalar::String(s)) if s.is_lowercase()));
        let component = match invocation.get_argument(1, &[b"component"]) {
            None => -1,
            Some(arg) => {
                match context
                    .get_expression_type(arg)
                    .and_then(|t| match t.types.as_ref() {
                        [TAtomic::Scalar(TScalar::Integer(i))] => i.get_literal_value(),
                        [TAtomic::Scalar(TScalar::Bool(b))] if b.is_true() => Some(1),
                        [TAtomic::Scalar(TScalar::Bool(b))] if b.is_false() => Some(0),
                        [TAtomic::Null] => Some(0),
                        _ => None,
                    }) {
                    Some(component) => component,
                    None => {
                        return Some(TUnion::from_vec(
                            [
                                &get_false(),
                                &get_null(),
                                &Self::port(),
                                &Self::string(lowercase),
                            ]
                            .into_iter()
                            .flat_map(|t| t.types.iter().cloned())
                            .chain([Self::components_array(lowercase)])
                            .collect(),
                        ));
                    }
                }
            }
        };
        let or_false_or_null = |t: TUnion| {
            TUnion::from_vec(
                [&t, &get_false(), &get_null()]
                    .into_iter()
                    .flat_map(|t| t.types.iter().cloned())
                    .collect(),
            )
        };
        Some(match component {
            -1 => TUnion::from_vec(
                [Self::components_array(lowercase)]
                    .into_iter()
                    .chain(get_false().types.iter().cloned())
                    .collect(),
            ),
            2 => or_false_or_null(Self::port()),
            0 | 1 | 3..=7 => or_false_or_null(Self::string(lowercase)),
            _ => get_false(),
        })
    }
}

struct GetClass;

impl Provider for GetClass {
    fn meta() -> &'static ProviderMeta {
        &META
    }
}

impl FunctionReturnTypeProvider for GetClass {
    fn targets() -> FunctionTarget {
        FunctionTarget::Exact(b"get_class")
    }

    fn get_return_type(
        &self,
        context: &ProviderContext<'_, '_, '_>,
        invocation: &InvocationInfo<'_, '_, '_>,
    ) -> Option<TUnion> {
        use mago_codex::reference::ReferenceOrigin;
        use mago_codex::ttype::atomic::object::TObject;
        let argument = context.get_expression_type(invocation.get_argument(0, &[b"object"])?)?;
        let in_trait = matches!(context.scope().get_reference_origin(), ReferenceOrigin::Symbol((class, _))
            if context.codebase().get_class_like(class.as_bytes()).is_some_and(|k| k.kind.is_trait()));
        if in_trait
            && argument
                .types
                .iter()
                .any(|a| matches!(a, TAtomic::Object(TObject::Named(n)) if n.is_this))
        {
            use mago_codex::ttype::atomic::scalar::class_like_string::{
                TClassLikeString, TClassLikeStringKind,
            };
            return Some(TUnion::from_atomic(TAtomic::Scalar(
                TScalar::ClassLikeString(TClassLikeString::any(TClassLikeStringKind::Class)),
            )));
        }
        if let [TAtomic::GenericParameter(t)] = argument.types.as_ref()
            && let [bound @ TAtomic::Object(_)] = t.constraint.types.as_ref()
        {
            use mago_codex::ttype::atomic::scalar::class_like_string::{
                TClassLikeString, TClassLikeStringKind,
            };
            let generic = TClassLikeString::generic(
                TClassLikeStringKind::Class,
                t.parameter_name,
                t.defining_entity,
                bound.clone(),
            );
            return Some(TUnion::from_atomic(TAtomic::Scalar(
                mago_codex::ttype::atomic::scalar::TScalar::ClassLikeString(generic),
            )));
        }
        mago_analyzer::plugin::libraries::stdlib::object::GetClassProvider
            .get_return_type(context, invocation)
    }
}

struct ClassRelations;

impl Provider for ClassRelations {
    fn meta() -> &'static ProviderMeta {
        &META
    }
}

impl FunctionReturnTypeProvider for ClassRelations {
    fn targets() -> FunctionTarget {
        FunctionTarget::ExactMultiple(&[b"class_implements", b"class_uses", b"class_parents"])
    }

    fn get_return_type(
        &self,
        context: &ProviderContext<'_, '_, '_>,
        invocation: &InvocationInfo<'_, '_, '_>,
    ) -> Option<TUnion> {
        use mago_codex::ttype::atomic::scalar::class_like_string::{
            TClassLikeString, TClassLikeStringKind,
        };
        let first =
            context.get_expression_type(invocation.get_argument(0, &[b"object_or_class"])?)?;
        let class_string = TUnion::from_atomic(TAtomic::Scalar(TScalar::ClassLikeString(
            TClassLikeString::any(TClassLikeStringKind::Class),
        )));
        let array = TAtomic::Array(TArray::Keyed(TKeyedArray::new_with_parameters(
            Arc::new(mago_codex::ttype::get_string()),
            Arc::new(class_string),
        )));
        if first.types.iter().all(|a| matches!(a, TAtomic::Object(_))) {
            return Some(TUnion::from_atomic(array));
        }
        let variant = TUnion::from_vec(vec![array, TAtomic::Scalar(TScalar::r#false())]);
        let autoload = invocation
            .get_argument(1, &[b"autoload"])
            .is_none_or(|a| context.get_expression_type(a).is_some_and(TUnion::is_true));
        if first.types.iter().all(|a| {
            matches!(
                a,
                TAtomic::Object(_) | TAtomic::Scalar(TScalar::ClassLikeString(_))
            )
        }) {
            return Some(if autoload {
                benevolent(variant)
            } else {
                variant
            });
        }
        Some(variant)
    }
}

/// SprintfFunctionDynamicReturnTypeExtension::getConstantType(): `sprintf()` of a constant format and constant
/// arguments is the formatted constant string. Pun formats the plain `%s`, `%d` and `%%` conversions; any other
/// format keeps the general return type.
struct ConstantSprintf;

impl Provider for ConstantSprintf {
    fn meta() -> &'static ProviderMeta {
        &META
    }
}

impl FunctionReturnTypeProvider for ConstantSprintf {
    fn targets() -> FunctionTarget {
        FunctionTarget::Exact(b"sprintf")
    }

    fn get_return_type(
        &self,
        context: &ProviderContext<'_, '_, '_>,
        invocation: &InvocationInfo<'_, '_, '_>,
    ) -> Option<TUnion> {
        let arguments = invocation.arguments();
        let (format, values) = arguments.split_first()?;
        if arguments.iter().any(|a| a.is_unpacked()) {
            return None;
        }
        let format = context
            .get_expression_type(format.value()?)?
            .get_single_literal_string_value()?;
        let mut values = values.iter();
        let mut out = Vec::with_capacity(format.len());
        let mut bytes = format.iter();
        while let Some(&b) = bytes.next() {
            if b != b'%' {
                out.push(b);
                continue;
            }
            let string = match bytes.next()? {
                b'%' => {
                    out.push(b'%');
                    continue;
                }
                b's' => true,
                b'd' => false,
                _ => return None,
            };
            let ty = context.get_expression_type(values.next()?.value()?)?;
            match ty.get_single_literal_string_value() {
                Some(v) if string => out.extend_from_slice(v),
                _ => {
                    out.extend_from_slice(
                        ty.get_single_literal_int_value()?.to_string().as_bytes(),
                    );
                }
            }
        }
        // PHP's sprintf() ignores surplus arguments, but they are still evaluated: their types must be constant too
        for value in values {
            let ty = context.get_expression_type(value.value()?)?;
            ty.get_single_literal_string_value()
                .map(|_| ())
                .or_else(|| ty.get_single_literal_int_value().map(|_| ()))?;
        }
        Some(mago_codex::ttype::get_literal_string(mago_word::word(&out)))
    }
}

struct Benevolent;

impl Provider for Benevolent {
    fn meta() -> &'static ProviderMeta {
        &META
    }
}

impl FunctionReturnTypeProvider for Benevolent {
    fn targets() -> FunctionTarget {
        FunctionTarget::ExactMultiple(&[
            b"apcu_cache_info",
            b"apcu_sma_info",
            b"curl_init",
            b"get_include_path",
            b"getopt",
            b"imagecreate",
            b"imagecreatetruecolor",
            b"php_sapi_name",
            b"scandir",
            b"stream_get_contents",
            b"tempnam",
            b"tmpfile",
        ])
    }

    fn get_return_type(
        &self,
        context: &ProviderContext<'_, '_, '_>,
        invocation: &InvocationInfo<'_, '_, '_>,
    ) -> Option<TUnion> {
        let function = context
            .codebase()
            .get_function(invocation.function_name().as_bytes())?;
        Some(benevolent(
            function.return_type_metadata.as_ref()?.type_union.clone(),
        ))
    }
}

/// StrtotimeFunctionReturnTypeExtension: `strtotime()` of a `mixed` value is the benevolent `(int|false)`.
struct StrtotimeOfMixed;

impl Provider for StrtotimeOfMixed {
    fn meta() -> &'static ProviderMeta {
        &META
    }
}

impl FunctionReturnTypeProvider for StrtotimeOfMixed {
    fn targets() -> FunctionTarget {
        FunctionTarget::Exact(b"strtotime")
    }

    fn get_return_type(
        &self,
        context: &ProviderContext<'_, '_, '_>,
        invocation: &InvocationInfo<'_, '_, '_>,
    ) -> Option<TUnion> {
        let time = context.get_expression_type(invocation.get_argument(0, &[b"datetime"])?)?;
        if !time.is_mixed() {
            return None;
        }
        let function = context
            .codebase()
            .get_function(invocation.function_name().as_bytes())?;
        let ret = function
            .return_type_metadata
            .as_ref()
            .or(function.return_type_declaration_metadata.as_ref())?;
        Some(benevolent(ret.type_union.clone()))
    }
}

/// PowFunctionReturnTypeExtension: `pow()` is the `**` it computes rather than its stub's GMP overload. PHPStan's
/// getPowType folds constant operands, gives `float` when an operand is a float, and otherwise the benevolent
/// `(float|int)`, also for an exponent that Mago's `pow()` provider proves non-negative.
struct Pow;

impl Provider for Pow {
    fn meta() -> &'static ProviderMeta {
        &META
    }
}

impl FunctionReturnTypeProvider for Pow {
    fn targets() -> FunctionTarget {
        FunctionTarget::Exact(b"pow")
    }

    fn get_return_type(
        &self,
        context: &ProviderContext<'_, '_, '_>,
        invocation: &InvocationInfo<'_, '_, '_>,
    ) -> Option<TUnion> {
        let computed = mago_analyzer::plugin::libraries::stdlib::math::PowProvider
            .get_return_type(context, invocation)?;
        let folded = computed.types.iter().all(|atomic| match atomic {
            TAtomic::Scalar(TScalar::Integer(integer)) => integer.get_literal_value().is_some(),
            _ => true,
        });
        if folded {
            return Some(computed);
        }
        Some(benevolent(crate::larastan::config::type_from_text(
            b"float|int",
        )?))
    }
}

/// MbConvertEncodingFunctionReturnTypeExtension: on PHP 8, `mb_convert_encoding()` of a string is a `string`. It
/// returns `false` only when it has to detect the source encoding: a `from_encoding` that lists two or more
/// candidates (an array, or a string with a comma), `auto`, or one that is not known. Other subjects keep the stub.
struct MbConvertEncoding;

impl Provider for MbConvertEncoding {
    fn meta() -> &'static ProviderMeta {
        &META
    }
}

impl FunctionReturnTypeProvider for MbConvertEncoding {
    fn targets() -> FunctionTarget {
        FunctionTarget::Exact(b"mb_convert_encoding")
    }

    fn get_return_type(
        &self,
        context: &ProviderContext<'_, '_, '_>,
        invocation: &InvocationInfo<'_, '_, '_>,
    ) -> Option<TUnion> {
        let subject = context.get_expression_type(invocation.get_argument(0, &[b"string"])?)?;
        if !subject.is_any_string() {
            return None;
        }
        let may_detect = match invocation.get_argument(2, &[b"from_encoding"]) {
            None => false,
            Some(from) => context
                .get_expression_type(from)?
                .types
                .iter()
                .any(detects_encoding),
        };
        crate::larastan::config::type_from_text(if may_detect {
            b"string|false"
        } else {
            b"string"
        })
    }
}

/// Whether a `from_encoding` of this type makes `mb_convert_encoding()` detect the encoding, and so may fail:
/// PHPStan's check of a constant array with more than one value, a string with a comma or `auto`, or a type it
/// can't read.
fn detects_encoding(atomic: &TAtomic) -> bool {
    match atomic {
        TAtomic::Null => false,
        TAtomic::Scalar(TScalar::String(string)) => {
            string.get_known_literal_value().is_none_or(|value| {
                value.contains(&b',') || value.trim_ascii().eq_ignore_ascii_case(b"auto")
            })
        }
        TAtomic::Array(TArray::Keyed(keyed)) => {
            keyed.parameters.is_some()
                || keyed
                    .known_items
                    .as_ref()
                    .is_some_and(|items| items.len() > 1)
        }
        TAtomic::Array(TArray::List(list)) => {
            !list.element_type.is_never()
                || list
                    .known_elements
                    .as_ref()
                    .is_some_and(|elements| elements.len() > 1)
        }
        _ => true,
    }
}

/// HrtimeFunctionReturnTypeExtension: `hrtime(true)` is the benevolent `(float|int<1, max>)`, `hrtime()` and
/// `hrtime(false)` the `[seconds, nanoseconds]` list, neither `false`.
struct Hrtime;

impl Provider for Hrtime {
    fn meta() -> &'static ProviderMeta {
        &META
    }
}

impl FunctionReturnTypeProvider for Hrtime {
    fn targets() -> FunctionTarget {
        FunctionTarget::Exact(b"hrtime")
    }

    fn get_return_type(
        &self,
        context: &ProviderContext<'_, '_, '_>,
        invocation: &InvocationInfo<'_, '_, '_>,
    ) -> Option<TUnion> {
        let array =
            crate::larastan::config::type_from_text(b"array{int<1, max>, int<0, 999999999>}")?;
        let number = benevolent(crate::larastan::config::type_from_text(
            b"int<1, max>|float",
        )?);
        let Some(argument) = invocation.get_argument(0, &[b"as_number"]) else {
            return Some(array);
        };
        let argument = context.get_expression_type(argument)?;
        Some(if argument.is_true() {
            number
        } else if argument.is_false() {
            array
        } else {
            TUnion::from_vec(
                array
                    .types
                    .iter()
                    .chain(number.types.iter())
                    .cloned()
                    .collect(),
            )
        })
    }
}

struct ReplaceOfMixed;

impl Provider for ReplaceOfMixed {
    fn meta() -> &'static ProviderMeta {
        &META
    }
}

impl FunctionReturnTypeProvider for ReplaceOfMixed {
    fn targets() -> FunctionTarget {
        FunctionTarget::ExactMultiple(&[
            b"str_replace",
            b"str_ireplace",
            b"substr_replace",
            b"preg_replace",
            b"preg_replace_callback",
        ])
    }

    fn get_return_type(
        &self,
        context: &ProviderContext<'_, '_, '_>,
        invocation: &InvocationInfo<'_, '_, '_>,
    ) -> Option<TUnion> {
        let name = invocation.function_name().to_ascii_lowercase();
        let subject = if name == "substr_replace" {
            invocation.get_argument(0, &[b"string"])
        } else {
            invocation.get_argument(2, &[b"subject"])
        }?;
        let subject = context.get_expression_type(subject)?;
        if !subject.is_mixed() {
            let string = |t: &TAtomic| matches!(t, TAtomic::Scalar(s) if s.is_any_string());
            let no_array = name != "substr_replace"
                && subject
                    .types
                    .iter()
                    .all(|t| matches!(t, TAtomic::Scalar(_) | TAtomic::Null))
                && subject.types.iter().any(string);
            if !no_array || subject.types.iter().all(string) {
                return None;
            }
            // ReplaceFunctionsDynamicReturnTypeExtension: a subject of strings, other scalars and `null` gives a
            // string, and `preg_replace()`'s can still fail with `null` (canReturnNull())
            return Some(if name.starts_with("preg_") {
                TUnion::from_vec(vec![
                    mago_codex::ttype::get_string().types[0].clone(),
                    TAtomic::Null,
                ])
            } else {
                mago_codex::ttype::get_string()
            });
        }
        if name.starts_with("preg_") {
            return None;
        }
        let [variant] = super::reflection::builtins(80400)
            .functions
            .get(&name)?
            .variants
            .as_slice()
        else {
            return None;
        };
        Some(benevolent(crate::larastan::config::type_from_text(
            variant.ret.as_bytes(),
        )?))
    }
}

struct ClosureMethods(Vec<u8>);

impl Provider for ClosureMethods {
    fn meta() -> &'static ProviderMeta {
        &META
    }
}

impl MethodReturnTypeProvider for ClosureMethods {
    fn targets() -> &'static [MethodTarget] {
        static TARGETS: [MethodTarget; 3] = [
            MethodTarget::exact(b"closure", b"bind"),
            MethodTarget::exact(b"closure", b"bindto"),
            MethodTarget::exact(b"closure", b"fromcallable"),
        ];
        &TARGETS
    }

    fn get_return_type(
        &self,
        context: &ProviderContext<'_, '_, '_>,
        _: &[u8],
        method: &[u8],
        invocation: &InvocationInfo<'_, '_, '_>,
    ) -> Option<TUnion> {
        if method.eq_ignore_ascii_case(b"fromcallable") {
            return Self::from_callable(context, invocation);
        }
        let (closure, new_this) = if method.eq_ignore_ascii_case(b"bind") {
            let closure =
                context.get_expression_type(invocation.get_argument(0, &[b"closure"])?)?;
            (closure, invocation.get_argument(1, &[b"newThis"]))
        } else {
            let closure = context.get_expression_type(&self.receiver(invocation)?)?;
            (closure, invocation.get_argument(0, &[b"newThis"]))
        };
        let [atom @ TAtomic::Callable(TCallable::Signature(signature))] = closure.types.as_ref()
        else {
            return None;
        };
        if !signature.is_closure() {
            return None;
        }
        let source = signature.get_source();
        let maybe_null = || benevolent(TUnion::from_vec(vec![atom.clone(), TAtomic::Null]));
        if !self.is_static(context.codebase(), source) {
            return Some(maybe_null());
        }
        let Some(new_this) = new_this.and_then(|e| context.get_expression_type(e)) else {
            return Some(closure.clone());
        };
        Some(if new_this.is_null() {
            closure.clone()
        } else if !new_this.has_null() && !new_this.has_mixed() {
            TUnion::from_vec(vec![TAtomic::Null])
        } else {
            maybe_null()
        })
    }
}

impl ClosureMethods {
    fn from_callable(
        context: &ProviderContext<'_, '_, '_>,
        invocation: &InvocationInfo<'_, '_, '_>,
    ) -> Option<TUnion> {
        let callback = invocation.get_argument(0, &[b"callback"])?;
        let callback_type = context.get_expression_type(callback)?;
        let codebase = context.codebase();
        let mut closures = Vec::with_capacity(callback_type.types.len());
        for atomic in callback_type.types.as_ref() {
            let callable = cast_atomic_to_callable(atomic, codebase, None)?;
            let mut signature = match callable.as_ref() {
                TCallable::Signature(signature) => signature.clone(),
                TCallable::Alias(identifier) => {
                    get_parameter_dependent_signature_of_function_like_identifier(
                        identifier, codebase,
                    )?
                }
            };
            signature.is_closure = true;
            closures.push(TAtomic::Callable(TCallable::Signature(signature)));
        }
        Some(TUnion::from_vec(closures))
    }

    fn receiver(&self, invocation: &InvocationInfo<'_, '_, '_>) -> Option<Span> {
        let call = invocation.span();
        let arguments = invocation.inner().arguments_source.span();
        let before = self
            .0
            .get(call.start.offset as usize..arguments.start.offset as usize)?
            .trim_ascii_end();
        let before = before[..before.len() - b"bindTo".len()]
            .trim_ascii_end()
            .strip_suffix(b"->")?;
        let before = before.strip_suffix(b"?").unwrap_or(before).trim_ascii_end();
        Some(Span::new(
            call.file_id,
            call.start,
            call.start.forward(before.len() as u32),
        ))
    }

    fn is_static(
        &self,
        codebase: &CodebaseMetadata,
        source: Option<FunctionLikeIdentifier>,
    ) -> bool {
        source
            .and_then(|id| codebase.get_function_like(&id))
            .and_then(|f| self.0.get(f.span.start.offset as usize..))
            .is_some_and(|text| text.starts_with(b"static"))
    }
}
