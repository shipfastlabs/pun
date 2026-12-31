use std::sync::Arc;

use mago_analyzer::plugin::context::{InvocationInfo, ProviderContext};
use mago_analyzer::plugin::provider::function::{
    CallbackInvocation, FunctionReturnTypeProvider, FunctionTarget,
};
use mago_analyzer::plugin::provider::method::{MethodReturnTypeProvider, MethodTarget};
use mago_analyzer::plugin::provider::{Provider, ProviderMeta};
use mago_codex::metadata::CodebaseMetadata;
use mago_codex::misc::GenericParent;
use mago_codex::ttype::atomic::TAtomic;
use mago_codex::ttype::atomic::object::TObject;
use mago_codex::ttype::atomic::object::named::TNamedObject;
use mago_codex::ttype::comparator::{ComparisonResult, union_comparator};
use mago_codex::ttype::expander::{StaticClassType, TypeExpansionOptions, expand_union};
use mago_codex::ttype::get_specialized_template_type;
use mago_codex::ttype::template::TemplateResult;
use mago_codex::ttype::template::inferred_type_replacer;
use mago_codex::ttype::template::variance::Variance;
use mago_codex::ttype::union::TUnion;

const MODEL: &[u8] = b"Illuminate\\Database\\Eloquent\\Model";
const BUILDER: &[u8] = b"Illuminate\\Database\\Eloquent\\Builder";
const QUERY_BUILDER: &[u8] = b"Illuminate\\Database\\Query\\Builder";
const FACADE: &[u8] = b"Illuminate\\Support\\Facades\\Facade";
const PROXY: &[u8] = b"Illuminate\\Support\\HigherOrderCollectionProxy";
const RELATION: &[u8] = b"Illuminate\\Database\\Eloquent\\Relations\\Relation";
const TAP_PROXY: &[u8] = b"Illuminate\\Support\\HigherOrderTapProxy";
const SCOPE: &[u8] = b"Illuminate\\Database\\Eloquent\\Attributes\\Scope";
const SOFT_DELETES: &[u8] = b"Illuminate\\Database\\Eloquent\\SoftDeletes";

const PASSTHRU: &[&str] = &[
    "aggregate",
    "average",
    "avg",
    "count",
    "dd",
    "dump",
    "doesntexist",
    "doesntexistor",
    "exists",
    "existsor",
    "explain",
    "getbindings",
    "getconnection",
    "getgrammar",
    "getrawbindings",
    "implode",
    "insert",
    "insertgetid",
    "insertorignore",
    "insertorignoreusing",
    "insertusing",
    "max",
    "min",
    "numericaggregate",
    "raw",
    "rawvalue",
    "sum",
    "tosql",
    "torawsql",
    "dumprawsql",
    "ddrawsql",
];

/// BuilderHelper::VERSIONED_PASSTHRU: methods Laravel added to the Eloquent builder's `$passthru` later, with the first
/// Laravel version that has them.
const VERSIONED_PASSTHRU: &[(&str, &str)] = &[
    ("getcountforpagination", "12.15.0"),
    ("insertorignorereturning", "13.30.1"),
];

/// BuilderHelper::getPassthru(): the versioned methods join the list when the project's Laravel has them.
pub(crate) fn passthru(laravel: Option<&str>) -> Vec<&'static str> {
    let mut passthru = PASSTHRU.to_vec();
    if let Some(laravel) = laravel {
        passthru.extend(
            VERSIONED_PASSTHRU
                .iter()
                .filter(|(_, since)| crate::larastan::stubs::compare(laravel, since).is_ge())
                .map(|(method, _)| *method),
        );
    }
    passthru
}

static META: ProviderMeta =
    ProviderMeta::new("pun-larastan", "pun-larastan", "Larastan's call forwarding");

pub(crate) struct Tap;

impl Provider for Tap {
    fn meta() -> &'static ProviderMeta {
        &META
    }
}

impl FunctionReturnTypeProvider for Tap {
    fn targets() -> FunctionTarget {
        FunctionTarget::Exact(b"tap")
    }

    fn get_return_type(
        &self,
        context: &ProviderContext<'_, '_, '_>,
        invocation: &InvocationInfo<'_, '_, '_>,
    ) -> Option<TUnion> {
        let value = || {
            invocation
                .get_argument(0, &[b"value"])
                .and_then(|a| context.get_expression_type(a))
        };
        match invocation.argument_count() {
            1 => {
                let value = TUnion::from_vec(
                    value()?
                        .types
                        .iter()
                        .cloned()
                        .map(|t| match t {
                            TAtomic::Object(TObject::Named(n)) if n.is_this => {
                                TAtomic::Object(TObject::Named(
                                    TNamedObject {
                                        is_this: false,
                                        ..n
                                    }
                                    .with_is_static(true),
                                ))
                            }
                            t => t,
                        })
                        .collect(),
                );
                let proxy = context.codebase().get_class_like(TAP_PROXY)?.original_name;
                Some(TUnion::from_atomic(TAtomic::Object(TObject::Named(
                    TNamedObject::new_with_type_parameters(proxy, Some(vec![value])),
                ))))
            }
            2 => value().cloned(),
            _ => Some(mago_codex::ttype::get_never()),
        }
    }
}

/// The file's contents, the methods an Eloquent builder passes to the query builder, and the file's names, resolved, by
/// their offset.
pub(crate) struct ModelForwards(
    pub(crate) Vec<u8>,
    pub(crate) Arc<Vec<&'static str>>,
    pub(crate) std::collections::HashMap<u32, Vec<u8>>,
);

impl Provider for ModelForwards {
    fn meta() -> &'static ProviderMeta {
        &META
    }
}

impl MethodReturnTypeProvider for ModelForwards {
    fn targets() -> &'static [MethodTarget] {
        static TARGETS: [MethodTarget; 1] = [MethodTarget::any_class(b"*")];
        &TARGETS
    }

    fn callback_invocations<'ast, 'arena>(
        &self,
        context: &ProviderContext<'_, '_, '_>,
        class: &[u8],
        method: &[u8],
        invocation: &InvocationInfo<'_, 'ast, 'arena>,
    ) -> Vec<CallbackInvocation<'ast, 'arena>> {
        let codebase = context.codebase();
        if codebase.method_exists(class, method) {
            return Vec::new();
        }
        let (builder, this) = if codebase.is_instance_of(class, MODEL) {
            let Some(model) = codebase.get_class_like(class) else {
                return Vec::new();
            };
            let builder = builder_of(codebase, &TNamedObject::new(model.original_name));
            (builder.clone(), builder)
        } else if let Some(target) = invocation.inner().target.get_method_context()
            && let StaticClassType::Object(TObject::Named(receiver)) = &target.class_type
            && codebase.is_instance_of(receiver.name.as_bytes(), RELATION)
            && let Some(related) = relation_model(codebase, receiver)
        {
            // RelationForwardsCallsExtension reflects the builder's method: a callback's `static` is the builder
            let builder = builder_of(codebase, &related);
            (builder.clone(), builder)
        } else {
            return Vec::new();
        };
        let (Some(function), Some(mut templates)) = (
            codebase.get_declaring_method(builder.name.as_bytes(), method),
            object_templates(codebase, builder.name.as_bytes(), &builder, method),
        ) else {
            return Vec::new();
        };
        self.class_string_templates(context, function, invocation, &mut templates);
        callbacks(context, function, &templates, invocation, Some(&this))
    }

    fn get_return_type(
        &self,
        context: &ProviderContext<'_, '_, '_>,
        class: &[u8],
        method: &[u8],
        invocation: &InvocationInfo<'_, '_, '_>,
    ) -> Option<TUnion> {
        let codebase = context.codebase();
        if class.eq_ignore_ascii_case(SOFT_DELETES)
            && [&b"withtrashed"[..], b"onlytrashed", b"withouttrashed"]
                .iter()
                .any(|name| name.eq_ignore_ascii_case(method))
        {
            let model = match &invocation.inner().target.get_method_context()?.class_type {
                StaticClassType::Object(TObject::Named(receiver)) => receiver.name,
                StaticClassType::Exact(name) | StaticClassType::Name(name) => *name,
                _ => return None,
            };
            return model_forward(context, &self.1, model.as_bytes(), method, invocation);
        }
        if let Some(receiver) = with_method_class(codebase, class, method) {
            return Some(TUnion::from_atomic(TAtomic::Object(TObject::Named(
                TNamedObject::new(receiver),
            ))));
        }
        if class.eq_ignore_ascii_case(QUERY_BUILDER)
            || codebase.class_uses_trait(QUERY_BUILDER, class)
        {
            let target = invocation.inner().target.get_method_context()?;
            let receiver = match &target.class_type {
                StaticClassType::Object(TObject::Named(receiver))
                    if target.declaring_object_type.is_some()
                        && codebase.is_instance_of(receiver.name.as_bytes(), BUILDER) =>
                {
                    receiver
                }
                _ => return None,
            };
            if is_passthru(&self.1, method) {
                return method_type(
                    codebase,
                    QUERY_BUILDER,
                    receiver,
                    method,
                    Some((context, invocation)),
                );
            }
            return Some(builder_result(codebase, receiver));
        }
        let on_proxy = invocation.inner().target.get_method_context().is_some_and(|t| {
            matches!(&t.class_type, StaticClassType::Object(TObject::Named(n)) if n.name.as_bytes().eq_ignore_ascii_case(PROXY))
        });
        if class.eq_ignore_ascii_case(PROXY) || on_proxy {
            return higher_order_proxy(context, &self.1, method, invocation);
        }
        if let Some(target) = invocation.inner().target.get_method_context()
            && let StaticClassType::Object(TObject::Named(n)) = &target.class_type
            && n.name.as_bytes().eq_ignore_ascii_case(TAP_PROXY)
        {
            return match n.type_parameters.as_deref() {
                Some([tapped]) if !object_classes(tapped).is_empty() => Some(tapped.clone()),
                _ => Some(mago_codex::ttype::get_mixed()),
            };
        }
        if let Some(ty) = storage_method(context, class, method, invocation) {
            return Some(ty);
        }
        if let Some(ty) = dynamic_where(codebase, class, method, invocation) {
            return Some(ty);
        }
        if !codebase.method_exists(class, method)
            && let Some(ty) = forward_builder_or_relation(context, &self.1, method, invocation)
                .or_else(|| facade_mixin(context, class, method, invocation, 0))
        {
            return Some(ty);
        }
        if codebase.method_exists(class, method)
            && !hidden_scope(context, class, method)
            && let Some(ty) = self
                .new_query(context, class, method, invocation)
                .or_else(|| {
                    own_collection(
                        context,
                        method,
                        invocation,
                        self.static_class(invocation, method).is_some(),
                    )
                })
        {
            return Some(ty);
        }
        if !codebase.is_instance_of(class, MODEL)
            || codebase.method_exists(class, method) && !hidden_scope(context, class, method)
        {
            return None;
        }
        model_forward(context, &self.1, class, method, invocation)
    }
}

impl ModelForwards {
    /// GenericClassStringType::inferTemplateTypes() for the parameters of a forwarded method that take the
    /// `class-string<T>` of one of its templates, in an array or a type alias too (Larastan 3.15's
    /// `MorphTypes<TMorphModel, TType>`): `T` is the classes the argument names, or its bound for any other string.
    fn class_string_templates(
        &self,
        context: &ProviderContext<'_, '_, '_>,
        function: &mago_codex::metadata::function_like::FunctionLikeMetadata,
        invocation: &InvocationInfo<'_, '_, '_>,
        templates: &mut TemplateResult,
    ) {
        use mago_codex::ttype::atomic::scalar::TScalar;
        use mago_codex::ttype::atomic::scalar::class_like_string::TClassLikeString;
        use mago_codex::ttype::{TType, TypeRef};
        let codebase = context.codebase();
        for (i, parameter) in function.parameters.iter().enumerate() {
            let Some(declared) = parameter.get_type_metadata() else {
                continue;
            };
            let name = parameter.get_name().0;
            let name = name.as_bytes();
            let name = name.strip_prefix(b"$").unwrap_or(name);
            let Some(argument) = invocation.get_argument(i, &[name]) else {
                continue;
            };
            let mut declared = declared.type_union.clone();
            expand_union(codebase, &mut declared, &TypeExpansionOptions::default());
            for node in declared.get_all_child_nodes() {
                let TypeRef::Atomic(TAtomic::Scalar(TScalar::ClassLikeString(
                    TClassLikeString::Generic {
                        parameter_name,
                        defining_entity: entity @ GenericParent::FunctionLike(_),
                        constraint,
                        ..
                    },
                ))) = node
                else {
                    continue;
                };
                if templates.has_lower_bound(*parameter_name, entity) {
                    continue;
                }
                let mut classes = Vec::new();
                self.named_classes(context, argument, constraint, &mut classes);
                if classes.is_empty() {
                    classes.push(constraint.as_ref().clone());
                }
                templates.add_lower_bound(*parameter_name, *entity, TUnion::from_vec(classes));
            }
        }
    }

    /// The classes `argument` names, for [`Self::class_string_templates`]. A forwarded method's callbacks are asked for
    /// before its arguments are analysed: until then `X::class`, a literal string, an array of them and a variable
    /// are read off the code.
    fn named_classes(
        &self,
        context: &ProviderContext<'_, '_, '_>,
        argument: &mago_syntax::cst::Expression<'_>,
        bound: &TAtomic,
        classes: &mut Vec<TAtomic>,
    ) {
        use mago_span::HasSpan;
        use mago_syntax::cst::{
            Access, Array, ArrayElement, ClassLikeConstantSelector, Expression, LegacyArray,
            Literal, Variable,
        };
        let codebase = context.codebase();
        if let Some(ty) = context.get_expression_type(argument) {
            return class_string_objects(codebase, ty, bound, classes);
        }
        let mut add = |class: TAtomic| {
            if !classes.contains(&class) {
                classes.push(class);
            }
        };
        match argument.unparenthesized() {
            Expression::Array(Array { elements, .. })
            | Expression::LegacyArray(LegacyArray { elements, .. }) => {
                for element in elements {
                    let value = match element {
                        ArrayElement::KeyValue(e) => e.value,
                        ArrayElement::Value(e) => e.value,
                        ArrayElement::Variadic(e) => e.value,
                        ArrayElement::Missing(_) => continue,
                    };
                    self.named_classes(context, value, bound, classes);
                }
            }
            Expression::Access(Access::ClassConstant(access))
                if matches!(&access.constant, ClassLikeConstantSelector::Identifier(c) if c.value.eq_ignore_ascii_case(b"class"))
                    && let Expression::Identifier(id) = access.class
                    && let Some(name) = self.2.get(&id.span().start.offset)
                    && let Some(class) = codebase.get_class_like(name) =>
            {
                add(TAtomic::Object(TObject::Named(TNamedObject::new(
                    class.original_name,
                ))));
            }
            Expression::Literal(Literal::String(s)) if let Some(value) = s.value => {
                let ty = mago_codex::ttype::get_literal_string(mago_word::word(value));
                class_string_objects(codebase, &ty, bound, classes);
            }
            Expression::Variable(Variable::Direct(v))
                if let Some(ty) = context.get_variable_type(v.name) =>
            {
                class_string_objects(codebase, ty, bound, classes);
            }
            _ => add(bound.clone()),
        }
    }

    fn new_query(
        &self,
        context: &ProviderContext<'_, '_, '_>,
        class: &[u8],
        method: &[u8],
        invocation: &InvocationInfo<'_, '_, '_>,
    ) -> Option<TUnion> {
        let codebase = context.codebase();
        let target = invocation.inner().target.get_method_context()?;
        let name = String::from_utf8_lossy(method).to_ascii_lowercase();
        let new_query = matches!(
            name.as_str(),
            "newquery"
                | "newmodelquery"
                | "newquerywithoutrelationships"
                | "newquerywithoutscopes"
                | "newquerywithoutscope"
                | "newqueryforrestoration"
        );
        let mut objects: Vec<TNamedObject> = match &target.class_type {
            StaticClassType::Object(TObject::Named(n)) => std::iter::once(n.clone())
                .chain(
                    n.intersection_types
                        .iter()
                        .flat_map(|b| b.iter())
                        .filter_map(|t| match t {
                            TAtomic::Object(TObject::Named(i)) => Some(i.clone()),
                            _ => None,
                        }),
                )
                .map(|mut n| {
                    n.intersection_types = None;
                    n
                })
                .collect(),
            StaticClassType::Exact(n) | StaticClassType::Name(n) => vec![TNamedObject::new(*n)],
            _ => return None,
        };
        // A `@phpstan-require-extends Model` interface's expansion appends `model` and every interface Model implements,
        // once per expansion: each member is read once, and one that another member is or inherits is dropped, so
        // `Labelled&model&arrayable&model&...` is `Labelled&Model`
        let lower = |o: &TNamedObject| mago_word::ascii_lowercase_word(o.name.as_bytes());
        let mut seen = Vec::new();
        objects.retain(|o| {
            let name = lower(o);
            !seen.contains(&name) && {
                seen.push(name);
                true
            }
        });
        let implied: Vec<mago_word::Word> = (objects.iter().map(lower))
            .filter(|name| {
                objects.iter().any(|other| {
                    lower(other) != *name
                        && (codebase.get_class_like(other.name.as_bytes())).is_some_and(|k| {
                            k.all_parent_classes.contains(name)
                                || k.all_parent_interfaces.contains(name)
                        })
                })
            })
            .collect();
        objects.retain(|o| !implied.contains(&lower(o)));
        // The model is the class of the intersection; an interface counts only through `@phpstan-require-extends` when
        // no class does
        let is_model = |o: &TNamedObject| codebase.is_instance_of(o.name.as_bytes(), MODEL);
        let has_class = objects.iter().any(|o| {
            is_model(o)
                && codebase
                    .get_class_like(o.name.as_bytes())
                    .is_some_and(|k| k.kind.is_class())
        });
        let models = || {
            objects.iter().filter(move |o| {
                is_model(o)
                    && (!has_class
                        || codebase
                            .get_class_like(o.name.as_bytes())
                            .is_some_and(|k| k.kind.is_class()))
            })
        };
        // The builder's model keeps the rest of the receiver's intersection: `$model::query()` on `Model&Publishable`
        // is `Builder<Model&Publishable>`
        let intersected = |m: &TNamedObject, model: TNamedObject| {
            let rest: Vec<TAtomic> = (objects.iter())
                .filter(|o| o.name != m.name)
                .map(|o| TAtomic::Object(TObject::Named(o.clone())))
                .collect();
            if rest.is_empty() {
                model
            } else {
                TNamedObject {
                    intersection_types: Some(Box::new(rest)),
                    ..model
                }
            }
        };
        let static_class = self.static_class(invocation, method);
        if static_class.is_none() {
            if !new_query || !codebase.is_instance_of(class, MODEL) {
                return None;
            }
            let types: Vec<TAtomic> = models()
                .map(|m| {
                    let k = codebase.get_class_like(m.name.as_bytes());
                    let name = k.map_or(m.name, |k| k.original_name);
                    // The stub's `Builder<static>` keeps `$this` late-bound, unless the class is final
                    let late = m.is_static && !k.is_some_and(|k| k.flags.is_final());
                    TAtomic::Object(TObject::Named(builder_of(
                        codebase,
                        &intersected(m, TNamedObject::new(name).with_is_static(late)),
                    )))
                })
                .collect();
            return (!types.is_empty()).then(|| TUnion::from_vec(types));
        }
        if !codebase.is_instance_of(class, MODEL)
            || !codebase.method_exists(MODEL, method)
            || name.starts_with("find")
            || name == "__construct"
        {
            return None;
        }
        let returned = &codebase
            .get_declaring_method(MODEL, method)?
            .return_type_metadata
            .as_ref()?
            .type_union;
        // Model.stub's `builder-of<static>` resolves to a builder (`EloquentBuilder::isSuperTypeOf()` is yes); a class
        // name already reads it as its own builder, `self`, `parent` and an object do not
        let relative = static_class.is_some_and(|c| {
            c.starts_with(b"$")
                || c.eq_ignore_ascii_case(b"self")
                || c.eq_ignore_ascii_case(b"parent")
        });
        let declared = codebase
            .get_declaring_method(class, method)
            .and_then(|m| m.return_type_metadata.as_ref())
            .map(|t| &t.type_union);
        // The declaring class's method decides: an `@method` tag (`@method static Builder|Entry query()`, read as
        // `Builder<Entry>`) shadows Model's, so even a class name or `static` needs the called model's builder, when
        // every type the tag returns is an Eloquent builder
        let lower = mago_word::word(method.to_ascii_lowercase());
        let pseudo = codebase
            .get_declaring_method_class(class, method)
            .and_then(|declaring| codebase.get_class_like(declaring.as_bytes()))
            .is_some_and(|k| {
                k.pseudo_methods.contains(&lower) || k.static_pseudo_methods.contains(&lower)
            });
        if pseudo {
            let builder = declared.is_some_and(|t| {
                t.types.iter().all(|t| match t {
                    TAtomic::Object(TObject::Named(n)) => {
                        codebase.is_instance_of(n.name.as_bytes(), BUILDER)
                    }
                    _ => false,
                })
            });
            if !builder {
                return None;
            }
        } else if declared.is_some_and(TUnion::is_never)
            || !references(returned, BUILDER)
                && !(relative && references(returned, mago_codex::ttype::expander::BUILDER_OF))
        {
            return None;
        }
        let is_static = static_class.is_some_and(|c| c.eq_ignore_ascii_case(b"static"));
        // `resolveTypeByName()`: `parent` is the parent class, `self` and a class name the class itself
        let is_parent = static_class.is_some_and(|c| c.eq_ignore_ascii_case(b"parent"));
        let types: Vec<TAtomic> = models()
            .map(|m| {
                let k = codebase.get_class_like(m.name.as_bytes());
                let k = match k.and_then(|k| k.direct_parent_class) {
                    Some(parent) if is_parent => codebase.get_class_like(parent.as_bytes()),
                    _ => k,
                };
                let name = k.map_or(m.name, |k| k.original_name);
                let model = if is_static {
                    TNamedObject {
                        is_this: false,
                        ..m.clone()
                    }
                    .with_is_static(true)
                } else {
                    TNamedObject::new(name)
                };
                let model = if is_parent {
                    model
                } else {
                    intersected(m, model)
                };
                TAtomic::Object(TObject::Named(builder_of(codebase, &model)))
            })
            .collect();
        (!types.is_empty()).then(|| TUnion::from_vec(types))
    }

    fn static_class(
        &self,
        invocation: &InvocationInfo<'_, '_, '_>,
        method: &[u8],
    ) -> Option<&[u8]> {
        use mago_span::HasSpan;
        let call = invocation.span();
        let arguments = invocation.inner().arguments_source.span();
        let before = self
            .0
            .get(call.start.offset as usize..arguments.start.offset as usize)?
            .trim_ascii_end();
        let at = before
            .len()
            .checked_sub(method.len())
            .filter(|&at| before[at..].eq_ignore_ascii_case(method))?;
        Some(
            before[..at]
                .trim_ascii_end()
                .strip_suffix(b"::")?
                .trim_ascii(),
        )
    }
}

/// The objects a type's strings name, in its arrays too: a string that names no class is one of `bound`.
fn class_string_objects(
    codebase: &CodebaseMetadata,
    ty: &TUnion,
    bound: &TAtomic,
    classes: &mut Vec<TAtomic>,
) {
    use mago_codex::ttype::atomic::scalar::TScalar;
    use mago_codex::ttype::atomic::scalar::class_like_string::TClassLikeString;
    let named = |name: &[u8]| {
        let class = codebase.get_class_like(name)?.original_name;
        Some(TAtomic::Object(TObject::Named(TNamedObject::new(class))))
    };
    for t in ty.types.iter() {
        let class = match t {
            TAtomic::Array(array) => {
                let values = mago_codex::ttype::get_array_value_parameter(array, codebase);
                class_string_objects(codebase, &values, bound, classes);
                continue;
            }
            TAtomic::Scalar(TScalar::ClassLikeString(class)) => match class {
                TClassLikeString::Literal { value } => named(value.as_bytes()),
                TClassLikeString::OfType { constraint, .. } => Some(constraint.as_ref().clone()),
                _ => None,
            },
            TAtomic::Scalar(TScalar::String(s)) => s.get_known_literal_value().and_then(named),
            _ => continue,
        };
        let class = class.unwrap_or_else(|| bound.clone());
        if !classes.contains(&class) {
            classes.push(class);
        }
    }
}

fn is_passthru(passthru: &[&str], method: &[u8]) -> bool {
    passthru.contains(
        &String::from_utf8_lossy(method)
            .to_ascii_lowercase()
            .as_str(),
    )
}

fn references(ty: &TUnion, class: &[u8]) -> bool {
    ty.types.iter().any(|t| match t {
        TAtomic::Object(TObject::Named(n)) => {
            n.name.as_bytes().eq_ignore_ascii_case(class)
                || n.type_parameters
                    .iter()
                    .flatten()
                    .any(|p| references(p, class))
        }
        _ => false,
    })
}

fn hidden_scope(context: &ProviderContext<'_, '_, '_>, class: &[u8], method: &[u8]) -> bool {
    let codebase = context.codebase();
    let Some(m) = codebase.get_declaring_method(class, method) else {
        return false;
    };
    let hidden = m
        .method_metadata
        .as_ref()
        .is_some_and(|mm| !mm.visibility.is_public())
        && m.attributes
            .iter()
            .any(|a| a.name.as_bytes().eq_ignore_ascii_case(SCOPE));
    hidden
        && !context
            .current_class_name()
            .is_some_and(|current| codebase.is_instance_of(current.as_bytes(), class))
}

pub(crate) fn builder_name(codebase: &CodebaseMetadata, model: &[u8]) -> mago_word::Word {
    let original = |name: mago_word::Word| {
        codebase
            .get_class_like(name.as_bytes())
            .map_or(name, |k| k.original_name)
    };
    let builder = original(mago_word::word("Illuminate\\Database\\Eloquent\\Builder"));
    let Some(declaring) = codebase.get_declaring_method_class(model, b"newEloquentBuilder") else {
        return builder;
    };
    // like Model::newEloquentBuilder(), ignore a class that is not an Eloquent builder
    if declaring.as_bytes().eq_ignore_ascii_case(MODEL)
        && let Some(class) = crate::laravel::use_eloquent_builder(codebase, model)
        && (class.as_bytes().eq_ignore_ascii_case(BUILDER)
            || codebase.is_instance_of(class.as_bytes(), BUILDER))
    {
        return original(class);
    }
    let Some(returned) = codebase
        .get_declaring_method(model, b"newEloquentBuilder")
        .and_then(|f| f.return_type_metadata.as_ref())
        .map(|t| &t.type_union)
    else {
        return builder;
    };
    if references(returned, BUILDER) {
        return builder;
    }
    match returned.types.as_ref() {
        [TAtomic::Object(TObject::Named(n))] => original(n.name),
        _ => builder,
    }
}

fn builder_of(codebase: &CodebaseMetadata, model: &TNamedObject) -> TNamedObject {
    let name = builder_name(codebase, model.name.as_bytes());
    let model = TUnion::from_atomic(TAtomic::Object(TObject::Named(model.clone())));
    TNamedObject::new_with_type_parameters(name, Some(vec![model]))
}

fn builder_result(codebase: &CodebaseMetadata, builder: &TNamedObject) -> TUnion {
    let mut builder = builder.clone();
    if codebase
        .get_class_like(builder.name.as_bytes())
        .is_some_and(|k| k.template_types.is_empty())
    {
        builder.type_parameters = None;
    }
    TUnion::from_atomic(plain(TAtomic::Object(TObject::Named(builder))))
}

fn object_classes(ty: &TUnion) -> Vec<mago_word::Word> {
    let mut out = Vec::new();
    for t in ty.types.iter() {
        if let TAtomic::Object(TObject::Named(n)) = t {
            out.push(n.name);
            out.extend(
                n.intersection_types
                    .iter()
                    .flat_map(|b| b.iter())
                    .flat_map(|i| object_classes(&TUnion::from_atomic(i.clone()))),
            );
        }
    }
    out
}

fn model_forward(
    context: &ProviderContext<'_, '_, '_>,
    passthru: &[&str],
    class: &[u8],
    method: &[u8],
    invocation: &InvocationInfo<'_, '_, '_>,
) -> Option<TUnion> {
    let codebase = context.codebase();
    let model = TNamedObject::new(codebase.get_class_like(class)?.original_name);
    // ModelForwardsCallsExtension forwards to the builder of the receiver's type: a `class-string<TModel>` or `TModel`
    // receiver keeps its template as the builder's model, with the builder of the template's bound.
    let builder = match invocation
        .inner()
        .target
        .get_method_context()
        .map(|t| &t.class_type)
    {
        Some(StaticClassType::Generic(template)) => TNamedObject::new_with_type_parameters(
            builder_name(codebase, model.name.as_bytes()),
            Some(vec![TUnion::from_atomic(TAtomic::GenericParameter(
                template.clone(),
            ))]),
        ),
        _ => builder_of(codebase, &model),
    };
    let name = builder.name;
    if !codebase.method_exists(name.as_bytes(), method) {
        return builder_forward(context, passthru, &builder, method, invocation);
    }
    let ty = method_type(
        codebase,
        name.as_bytes(),
        &builder,
        method,
        Some((context, invocation)),
    )?;
    let ty = TUnion::from_vec(
        ty.types
            .iter()
            .flat_map(|t| match t {
                TAtomic::Object(TObject::Named(n))
                    if n.name.as_bytes().eq_ignore_ascii_case(BUILDER) =>
                {
                    vec![TAtomic::Object(TObject::Named(builder.clone()))]
                }
                // ResolvedFunctionVariantWithOriginal: a `collection-of` that holds the receiver's template resolves as
                // the call's return type, as Mago's invocation resolver does for a call no provider types.
                TAtomic::Object(TObject::Named(n))
                    if n.name.as_bytes() == mago_codex::ttype::expander::COLLECTION_OF =>
                {
                    mago_codex::ttype::expander::collection_of_unresolvable(codebase, n)
                        .map_or_else(|| vec![t.clone()], |resolved| resolved.types.into_owned())
                }
                t => vec![t.clone()],
            })
            .collect(),
    );
    Some(crate::laravel::replace_collections(codebase, &ty))
}

fn builder_forward(
    context: &ProviderContext<'_, '_, '_>,
    passthru: &[&str],
    builder: &TNamedObject,
    method: &[u8],
    invocation: &InvocationInfo<'_, '_, '_>,
) -> Option<TUnion> {
    let codebase = context.codebase();
    let k = codebase.get_class_like(builder.name.as_bytes())?;
    let model = [k.name, codebase.get_class_like(BUILDER)?.name]
        .into_iter()
        .find_map(|defining| {
            get_specialized_template_type(
                codebase,
                mago_word::word("TModel"),
                defining,
                k,
                builder.type_parameters.as_deref(),
            )
        })?;
    let model = TUnion::from_vec(
        model
            .types
            .iter()
            .flat_map(|t| match t {
                TAtomic::GenericParameter(g) => g.constraint.types.to_vec(),
                t => vec![t.clone()],
            })
            .collect(),
    );
    let classes = object_classes(&model);
    let name = String::from_utf8_lossy(method).to_ascii_lowercase();
    let found = classes
        .iter()
        .any(|c| super::is_scope(codebase, c.as_bytes(), method))
        || codebase.method_exists(QUERY_BUILDER, method)
        || name.starts_with("where");
    if found {
        if is_passthru(passthru, method) && codebase.method_exists(QUERY_BUILDER, method) {
            let query = TNamedObject::new(codebase.get_class_like(QUERY_BUILDER)?.original_name);
            return method_type(
                codebase,
                QUERY_BUILDER,
                &query,
                method,
                Some((context, invocation)),
            );
        }
        return Some(builder_result(codebase, builder));
    }
    let soft_deletes = classes.iter().any(|c| {
        codebase.get_class_like(c.as_bytes()).is_some_and(|m| {
            std::iter::once(m.name)
                .chain(m.all_parent_classes.iter().copied())
                .any(|p| {
                    codebase.get_class_like(p.as_bytes()).is_some_and(|p| {
                        p.used_traits
                            .iter()
                            .any(|t| t.as_bytes().eq_ignore_ascii_case(SOFT_DELETES))
                    })
                })
        })
    });
    if !soft_deletes {
        return None;
    }
    match name.as_str() {
        "restore" => Some(mago_codex::ttype::get_int()),
        "restoreorcreate" | "createorrestore" => Some(model),
        "withtrashed" | "onlytrashed" | "withouttrashed" => Some(builder_result(
            codebase,
            &TNamedObject::new_with_type_parameters(k.original_name, Some(vec![model])),
        )),
        _ => None,
    }
}

fn forward_builder_or_relation(
    context: &ProviderContext<'_, '_, '_>,
    passthru: &[&str],
    method: &[u8],
    invocation: &InvocationInfo<'_, '_, '_>,
) -> Option<TUnion> {
    let codebase = context.codebase();
    let target = invocation.inner().target.get_method_context()?;
    let StaticClassType::Object(TObject::Named(receiver)) = &target.class_type else {
        return None;
    };
    let is = |parent: &[u8]| {
        let r = receiver.name.as_bytes();
        r.eq_ignore_ascii_case(parent) || codebase.is_instance_of(r, parent)
    };
    if is(BUILDER) {
        return builder_forward(context, passthru, receiver, method, invocation);
    }
    if !is(RELATION) {
        return None;
    }
    let related = relation_model(codebase, receiver)?;
    let builder = builder_of(codebase, &related);
    let name = builder.name;
    let (ty, late) = if codebase.method_exists(name.as_bytes(), method) {
        let late = codebase
            .get_declaring_method(name.as_bytes(), method)
            .and_then(|f| f.return_type_metadata.as_ref())
            .is_some_and(|r| {
                r.type_union
                    .types
                    .iter()
                    .any(|t| t.is_conditional() || matches!(t, TAtomic::GenericParameter(_)))
            });
        (
            method_type(
                codebase,
                name.as_bytes(),
                &builder,
                method,
                Some((context, invocation)),
            )?,
            late,
        )
    } else {
        (
            builder_forward(context, passthru, &builder, method, invocation)?,
            false,
        )
    };
    let is_builder = !late
        && !ty.types.is_empty()
        && ty.types.iter().all(|t| {
            matches!(t, TAtomic::Object(TObject::Named(n))
                if n.name.as_bytes().eq_ignore_ascii_case(BUILDER) || codebase.is_instance_of(n.name.as_bytes(), BUILDER))
        });
    if is_builder || late && builder_of_related(codebase, name.as_bytes(), method, &ty, &related) {
        return Some(TUnion::from_atomic(TAtomic::Object(TObject::Named(
            receiver.clone(),
        ))));
    }
    Some(crate::laravel::replace_collections(codebase, &ty))
}

/// RelationCollectionExtension, for the methods Builder declares (`builder` is the relation's builder class):
/// Relation::__call() returns the relation when the call it forwarded resolves to a query builder of the relation's
/// model, as `when()` does with a callback that returns `$query`.
fn builder_of_related(
    codebase: &CodebaseMetadata,
    builder: &[u8],
    method: &[u8],
    ty: &TUnion,
    related: &TNamedObject,
) -> bool {
    // a trait method's declaring class is the class using the trait
    let declaring = |class: &[u8]| codebase.get_declaring_method_class(class, method);
    let related = TUnion::from_atomic(TAtomic::Object(TObject::Named(related.clone())));
    let of_related = |n: &TNamedObject| {
        let k = codebase.get_class_like(n.name.as_bytes())?;
        if !(k.name.as_bytes().eq_ignore_ascii_case(BUILDER)
            || codebase.is_instance_of(k.name.as_bytes(), BUILDER))
        {
            return None;
        }
        let definer = codebase.get_class_like(BUILDER)?.name;
        let model = get_specialized_template_type(
            codebase,
            mago_word::word("TModel"),
            definer,
            k,
            n.type_parameters.as_deref(),
        )?;
        Some(
            !model
                .types
                .iter()
                .any(|t| matches!(t, TAtomic::GenericParameter(_)))
                && union_comparator::is_contained_by(
                    codebase,
                    &model,
                    &related,
                    false,
                    false,
                    false,
                    &mut ComparisonResult::default(),
                ),
        )
    };
    declaring(builder).is_some_and(|d| {
        d.as_bytes().eq_ignore_ascii_case(BUILDER) || declaring(BUILDER).is_some_and(|b| b == d)
    }) && !ty.types.is_empty()
        && ty
            .types
            .iter()
            .all(|t| matches!(t, TAtomic::Object(TObject::Named(n)) if of_related(n) == Some(true)))
}

fn own_collection(
    context: &ProviderContext<'_, '_, '_>,
    method: &[u8],
    invocation: &InvocationInfo<'_, '_, '_>,
    static_call: bool,
) -> Option<TUnion> {
    let codebase = context.codebase();
    let target = invocation.inner().target.get_method_context()?;
    let receiver = &match &target.class_type {
        StaticClassType::Object(TObject::Named(receiver)) => receiver.clone(),
        StaticClassType::Exact(name) | StaticClassType::Name(name) => TNamedObject::new(*name),
        StaticClassType::Generic(g) if static_call => match g.constraint.types.as_ref() {
            [TAtomic::Object(TObject::Named(bound))] => bound.clone(),
            _ => return None,
        },
        _ => return None,
    };
    let name = String::from_utf8_lossy(method).to_ascii_lowercase();
    let receiver_class = receiver.name.as_bytes();
    let template = |defining: &[u8], template: &str| {
        let defining = codebase.get_class_like(defining)?.name;
        let metadata = codebase.get_class_like(receiver_class)?;
        get_specialized_template_type(
            codebase,
            mago_word::word(template),
            defining,
            metadata,
            receiver.type_parameters.as_deref(),
        )
    };
    let models = |ty: Option<TUnion>| -> Vec<mago_word::Word> {
        ty.iter()
            .flat_map(|t| t.types.iter())
            .filter_map(|t| match t {
                TAtomic::Object(TObject::Named(n)) => Some(n.name),
                _ => None,
            })
            .collect()
    };
    let returned = || {
        method_type(
            codebase,
            receiver_class,
            receiver,
            method,
            Some((context, invocation)),
        )
    };
    let is = |parent: &[u8]| {
        receiver_class.eq_ignore_ascii_case(parent)
            || codebase.is_instance_of(receiver_class, parent)
    };
    if is(BUILDER) && codebase.method_exists(BUILDER, method) {
        let model = template(BUILDER, "TModel");
        let models = models(model.clone());
        let ty = returned()?;
        if models.is_empty() || !crate::laravel::references_collection(&ty) {
            return None;
        }
        // EloquentBuilderExtension collects the builder's whole TModel: an intersection (`Builder<Model&Publishable>`)
        // and `static` (`static::query()`, `$this->newQuery()`)
        let intersected = model.filter(|m| {
            matches!(m.types.as_ref(), [TAtomic::Object(TObject::Named(n))] if n.intersection_types.is_some() || n.is_static)
        });
        let whole = |t: TAtomic| match (t, &intersected) {
            (TAtomic::Object(TObject::Named(mut c)), Some(model)) => {
                if let Some(value) = c.type_parameters.as_mut().and_then(|p| p.last_mut())
                    && matches!(value.types.as_ref(), [TAtomic::Object(TObject::Named(v))] if v.name.as_bytes().eq_ignore_ascii_case(models[0].as_bytes()))
                {
                    *value = model.clone();
                }
                TAtomic::Object(TObject::Named(c))
            }
            (t, _) => t,
        };
        if name.starts_with("find") {
            let ty = crate::laravel::replace_collections(codebase, &ty);
            return Some(TUnion::from_vec(
                ty.types.iter().cloned().map(whole).collect(),
            ));
        }
        let collection = crate::laravel::collection_class(codebase, models[0].as_bytes());
        return Some(TUnion::from_vec(
            collection.types.iter().cloned().map(whole).collect(),
        ));
    }
    if is(RELATION) {
        if models(template(RELATION, "TRelatedModel")).is_empty() {
            return None;
        }
        let ty = returned()?;
        return crate::laravel::references_collection(&ty)
            .then(|| crate::laravel::replace_collections(codebase, &ty));
    }
    if is(MODEL)
        && codebase.method_exists(MODEL, method)
        && !name.starts_with("find")
        && name != "__construct"
    {
        let ty = returned()?;
        if !crate::laravel::references_collection(&ty) {
            return None;
        }
        if ty.types.iter().any(|t| matches!(t, TAtomic::Object(TObject::Named(n)) if n.name.as_bytes().eq_ignore_ascii_case(BUILDER))) {
            return None;
        }
        let collection = crate::laravel::collection_class(codebase, receiver_class);
        // ModelDynamicStaticMethodReturnTypeExtension collects the receiver's object type intersected with the model:
        // `$class::all()` on `class-string<T>` collects `T` itself, on `class-string<Model&Publishable>` the intersection
        let whole = match &target.class_type {
            StaticClassType::Generic(template) => Some(TAtomic::GenericParameter(template.clone())),
            _ if receiver.intersection_types.is_some() => {
                Some(TAtomic::Object(TObject::Named(TNamedObject {
                    is_static: false,
                    is_this: false,
                    ..receiver.clone()
                })))
            }
            _ => None,
        };
        let collect = |collection: TAtomic| match (collection, &whole) {
            (TAtomic::Object(TObject::Named(mut c)), Some(whole)) => {
                if let Some(value) = c.type_parameters.as_mut().and_then(|p| p.last_mut()) {
                    *value = TUnion::from_atomic(whole.clone());
                }
                TAtomic::Object(TObject::Named(c))
            }
            (c, _) => c,
        };
        return Some(TUnion::from_vec(
            collection.types.iter().cloned().map(collect).collect(),
        ));
    }
    None
}

fn higher_order_proxy(
    context: &ProviderContext<'_, '_, '_>,
    passthru: &[&str],
    method: &[u8],
    invocation: &InvocationInfo<'_, '_, '_>,
) -> Option<TUnion> {
    use mago_codex::ttype::atomic::scalar::TScalar;
    let codebase = context.codebase();
    let target = invocation.inner().target.get_method_context()?;
    let StaticClassType::Object(TObject::Named(receiver)) = &target.class_type else {
        return None;
    };
    let [proxied, value, collection] = receiver.type_parameters.as_deref()? else {
        return None;
    };
    let [TAtomic::Scalar(TScalar::String(name))] = proxied.types.as_ref() else {
        return None;
    };
    let name = String::from_utf8_lossy(name.get_known_literal_value()?).into_owned();
    let on = |object: &TNamedObject| {
        let class = object.name.as_bytes();
        if codebase.method_exists(class, method) {
            let call = Some((context, invocation));
            // a method that declares no return type returns `mixed`
            return Some(
                method_type(codebase, class, object, method, call)
                    .unwrap_or_else(mago_codex::ttype::get_mixed),
            );
        }
        (codebase.is_instance_of(class, MODEL))
            .then(|| model_forward(context, passthru, class, method, invocation))
            .flatten()
    };
    let returned = crate::laravel::proxied_member(value, &|item| match item {
        TAtomic::Object(TObject::Named(object)) => (std::iter::once(item))
            .chain(
                object
                    .intersection_types
                    .iter()
                    .flat_map(|types| types.iter()),
            )
            .find_map(|t| match t {
                TAtomic::Object(TObject::Named(object)) => on(object),
                _ => None,
            }),
        TAtomic::Object(TObject::Enum(e)) => on(&TNamedObject::new(e.name)),
        _ => None,
    })?;
    crate::laravel::proxy_result(codebase, &name, value, returned, collection)
}

/// StorageMethodsClassReflectionExtension runs before the Storage facade's `@method` tags: a method of the filesystem
/// manager, then of the filesystem adapter, that a call from outside may use is the facade's method (`Storage::files()`
/// is the adapter's `array<string>`, not the tag's `array`).
fn storage_method(
    context: &ProviderContext<'_, '_, '_>,
    class: &[u8],
    method: &[u8],
    invocation: &InvocationInfo<'_, '_, '_>,
) -> Option<TUnion> {
    // StorageDynamicStaticMethodReturnTypeExtension types `disk()`, `drive()` and `cloud()` as the adapter
    // (`AppMethods`), over the manager's `Filesystem` contract
    if !class.eq_ignore_ascii_case(b"Illuminate\\Support\\Facades\\Storage")
        || [&b"disk"[..], b"drive", b"cloud"]
            .iter()
            .any(|name| method.eq_ignore_ascii_case(name))
    {
        return None;
    }
    let codebase = context.codebase();
    [
        &b"Illuminate\\Filesystem\\FilesystemManager"[..],
        b"Illuminate\\Filesystem\\FilesystemAdapter",
    ]
    .into_iter()
    .find_map(|root| {
        let found = codebase.get_declaring_method(root, method)?;
        if !found
            .method_metadata
            .as_ref()
            .is_some_and(|m| m.visibility.is_public())
        {
            return None;
        }
        let root = TNamedObject::new(codebase.get_class_like(root)?.original_name);
        method_type(
            codebase,
            root.name.as_bytes(),
            &root,
            method,
            Some((context, invocation)),
        )
    })
}

fn facade_mixin(
    context: &ProviderContext<'_, '_, '_>,
    class: &[u8],
    method: &[u8],
    invocation: &InvocationInfo<'_, '_, '_>,
    depth: usize,
) -> Option<TUnion> {
    let codebase = context.codebase();
    if depth == 0 && !codebase.is_instance_of(class, FACADE) || depth > 3 {
        return None;
    }
    let k = codebase.get_class_like(class)?;
    for mixin in &k.mixins {
        let root = depth == 0 && mixin.span == k.span;
        for t in mixin.type_union.types.iter() {
            let TAtomic::Object(TObject::Named(named)) = t else {
                continue;
            };
            let own = || {
                method_type(
                    codebase,
                    named.name.as_bytes(),
                    named,
                    method,
                    Some((context, invocation)),
                )
            };
            let deeper = || {
                if root {
                    return None;
                }
                facade_mixin(
                    context,
                    named.name.as_bytes(),
                    method,
                    invocation,
                    depth + 1,
                )
            };
            let found = match codebase.get_declaring_method(named.name.as_bytes(), method) {
                Some(m)
                    if m.method_metadata
                        .as_ref()
                        .is_some_and(|mm| !mm.visibility.is_public()) =>
                {
                    deeper().or_else(own)
                }
                Some(_) => own(),
                None if codebase.method_exists(named.name.as_bytes(), method) => own(),
                None => deeper(),
            };
            if found.is_some() {
                return found;
            }
        }
    }
    None
}

/// FacadesMethodsExtension finds a facade's static method on its root's native methods, so a call that neither the
/// facade's `@method` tags nor its root declare is undefined. A root Pun cannot resolve keeps the call unchecked.
pub(crate) fn facade_root_finds(
    c: &super::super::Checker,
    class: &mago_codex::metadata::class_like::ClassLikeMetadata,
    method: &[u8],
) -> bool {
    let Some(larastan) = c.larastan else {
        return false;
    };
    if !c.codebase.is_instance_of(class.name.as_bytes(), FACADE) {
        return false;
    }
    let facade = String::from_utf8_lossy(class.original_name.as_bytes());
    facade_root(class)
        .map(|root| String::from_utf8_lossy(root.as_bytes()).into_owned())
        .or_else(|| larastan.macros.facade_root(&larastan.app, &facade))
        .and_then(|root| c.codebase.get_class_like(root.as_bytes()))
        .is_none_or(|root| super::super::members::method(c, root, method).is_some())
}

/// The root that larastan/app.rs `facade_mixins()` found: a mixin with the facade's own span, for its native methods
/// only.
pub(crate) fn facade_root(
    facade: &mago_codex::metadata::class_like::ClassLikeMetadata,
) -> Option<mago_word::Word> {
    let mut own = facade.mixins.iter().filter(|m| m.span == facade.span);
    match own.next()?.type_union.types.as_ref() {
        [TAtomic::Object(TObject::Named(root))] => Some(root.name),
        _ => None,
    }
}

/// Larastan's dynamic `where`: on an Eloquent builder, a `where…` name that only an `@method` tag declares keeps the
/// builder it is called on, as an undeclared one does.
fn dynamic_where(
    codebase: &CodebaseMetadata,
    class: &[u8],
    method: &[u8],
    invocation: &InvocationInfo<'_, '_, '_>,
) -> Option<TUnion> {
    if !method
        .get(..5)
        .is_some_and(|start| start.eq_ignore_ascii_case(b"where"))
        || !codebase.is_instance_of(class, BUILDER)
        || codebase.method_exists(BUILDER, method)
        || codebase.method_exists(QUERY_BUILDER, method)
    {
        return None;
    }
    let lower = mago_word::word(method.to_ascii_lowercase());
    let declaring = codebase.get_declaring_method_class(class, method)?;
    if !codebase
        .get_class_like(declaring.as_bytes())?
        .pseudo_methods
        .contains(&lower)
    {
        return None;
    }
    match &invocation.inner().target.get_method_context()?.class_type {
        StaticClassType::Object(TObject::Named(receiver)) => {
            Some(builder_result(codebase, receiver))
        }
        _ => None,
    }
}

/// What a root's method that returns `static` returns on its facade: the facade, where a `@mixin` gives the root.
fn static_of_facade(codebase: &CodebaseMetadata, class: &[u8], method: &[u8]) -> Option<TUnion> {
    let facade = codebase.get_class_like(class)?;
    let root = facade_root(facade)?;
    let returned = codebase
        .get_declaring_method(root.as_bytes(), method)?
        .return_type_metadata
        .as_ref()?;
    let returns_static = returned
        .type_union
        .types
        .iter()
        .any(|t| matches!(t, TAtomic::Object(TObject::Named(n)) if n.is_this || n.is_static));
    let lower = mago_word::ascii_lowercase_word(method);
    let tagged = std::iter::once(&facade.name)
        .chain(&facade.all_parent_classes)
        .filter_map(|k| codebase.get_class_like(k.as_bytes()))
        .any(|k| k.static_pseudo_methods.contains(&lower) || k.pseudo_methods.contains(&lower));
    // the `@mixin` tags come before the root
    let mixed_in = facade.mixins.first().is_some_and(|m| m.span != facade.span);
    if !returns_static || tagged || mixed_in {
        return None;
    }
    let facade = TNamedObject::new(facade.original_name);
    method_type(codebase, root.as_bytes(), &facade, method, None)
}

pub(crate) fn facade_mixin_method<'a>(
    c: &super::super::Checker<'a, '_>,
    class: &'a mago_codex::metadata::class_like::ClassLikeMetadata,
    method: &[u8],
    depth: usize,
) -> Option<super::super::members::Method<'a>> {
    if depth == 0 && !c.codebase.is_instance_of(class.name.as_bytes(), FACADE) || depth > 3 {
        return None;
    }
    class
        .mixins
        .iter()
        .flat_map(|m| m.type_union.types.iter().map(move |t| (m, t)))
        .find_map(|(m, t)| {
            let TAtomic::Object(TObject::Named(named)) = t else {
                return None;
            };
            let k = c.codebase.get_class_like(named.name.as_bytes())?;
            let own = super::super::members::method(c, k, method);
            if depth == 0 && m.span == class.span {
                return own;
            }
            let deeper = || {
                super::super::members::annotation_method(c, k, method)
                    .or_else(|| facade_mixin_method(c, k, method, depth + 1))
            };
            match own {
                Some(m) if m.visibility() != mago_codex::visibility::Visibility::Public => {
                    deeper().or(Some(m))
                }
                Some(m) => Some(m),
                None => deeper(),
            }
        })
}

fn resolve_conditionals(
    codebase: &CodebaseMetadata,
    ty: &TUnion,
    function: &mago_codex::metadata::function_like::FunctionLikeMetadata,
    (context, invocation): (&ProviderContext<'_, '_, '_>, &InvocationInfo<'_, '_, '_>),
    options: &TypeExpansionOptions,
) -> TUnion {
    let mut types = Vec::new();
    for t in ty.types.iter() {
        let TAtomic::Conditional(conditional) = t else {
            types.push(t.clone());
            continue;
        };
        let argument = match conditional.subject.types.as_ref() {
            [TAtomic::Variable(name)] => {
                let name = name
                    .as_bytes()
                    .strip_prefix(b"$")
                    .unwrap_or(name.as_bytes());
                function
                    .parameters
                    .iter()
                    .position(|p| p.get_name().0.as_bytes().strip_prefix(b"$") == Some(name))
                    .and_then(|i| match invocation.get_argument(i, &[name]) {
                        Some(argument) => context.get_expression_type(argument).cloned(),
                        None => function.parameters[i]
                            .get_default_type()
                            .map(|d| d.type_union.clone()),
                    })
            }
            _ => Some((*conditional.subject).clone()),
        };
        let mut target = (*conditional.target).clone();
        expand_union(codebase, &mut target, options);
        let then = (*conditional.then).clone();
        let otherwise = (*conditional.otherwise).clone();
        let (yes, no) = if conditional.negated {
            (otherwise, then)
        } else {
            (then, otherwise)
        };
        let chosen = match argument {
            Some(subject) if !subject.is_never() => {
                if !union_comparator::can_expression_types_be_identical(
                    codebase, &subject, &target, false, false,
                ) {
                    vec![no]
                } else if union_comparator::is_contained_by(
                    codebase,
                    &subject,
                    &target,
                    false,
                    false,
                    true,
                    &mut ComparisonResult::new(),
                ) {
                    vec![yes]
                } else {
                    vec![yes, no]
                }
            }
            _ => vec![yes, no],
        };
        for branch in chosen {
            types.extend(
                resolve_conditionals(codebase, &branch, function, (context, invocation), options)
                    .types
                    .iter()
                    .cloned(),
            );
        }
    }
    TUnion::from_vec(types)
}

pub(crate) fn method_type(
    codebase: &CodebaseMetadata,
    class: &[u8],
    object: &TNamedObject,
    method: &[u8],
    call: Option<(&ProviderContext<'_, '_, '_>, &InvocationInfo<'_, '_, '_>)>,
) -> Option<TUnion> {
    let function = codebase.get_declaring_method(class, method)?;
    let mut ty = function.return_type_metadata.as_ref()?.type_union.clone();
    let metadata = codebase.get_class_like(class)?;
    let options = TypeExpansionOptions {
        self_class: Some(metadata.name),
        static_class_type: StaticClassType::Object(TObject::Named(object.clone())),
        // a facade that takes the `static` of its root
        allow_mixin_static_rebind: true,
        ..Default::default()
    };
    let mut templates = object_templates(codebase, class, object, method)?;
    if let Some(call) = call {
        infer_method_templates(codebase, function, call, &mut templates);
    }
    if ty.types.iter().any(TAtomic::is_conditional) {
        ty = inferred_type_replacer::replace(&ty, &templates, codebase);
        ty = resolve_conditionals(codebase, &ty, function, call?, &options);
    }
    expand_union(codebase, &mut ty, &options);
    let ty = inferred_type_replacer::replace(&ty, &templates, codebase);
    Some(TUnion::from_vec(
        ty.types.iter().cloned().map(plain).collect(),
    ))
}

fn object_templates(
    codebase: &CodebaseMetadata,
    class: &[u8],
    object: &TNamedObject,
    method: &[u8],
) -> Option<TemplateResult> {
    let declaring = codebase.get_declaring_method_class(class, method)?;
    let metadata = codebase.get_class_like(class)?;
    let mut templates = TemplateResult::default();
    let owner = codebase.get_class_like(declaring.as_bytes())?;
    for (name, template) in &owner.template_types {
        let parameters = object.type_parameters.as_deref();
        let bound = match (parameters, &template.default) {
            (None, Some(default)) if owner.name == metadata.name => Some(default.clone()),
            _ => get_specialized_template_type(codebase, *name, owner.name, metadata, parameters),
        };
        if let Some(bound) = bound {
            templates.add_lower_bound(*name, GenericParent::ClassLike(owner.name), bound);
        }
    }
    Some(templates)
}

fn callbacks<'ast, 'arena>(
    context: &ProviderContext<'_, '_, '_>,
    function: &mago_codex::metadata::function_like::FunctionLikeMetadata,
    templates: &TemplateResult,
    invocation: &InvocationInfo<'_, 'ast, 'arena>,
    this: Option<&TNamedObject>,
) -> Vec<CallbackInvocation<'ast, 'arena>> {
    use mago_codex::ttype::atomic::array::TArray;
    use mago_codex::ttype::atomic::array::keyed::TKeyedArray;
    use mago_codex::ttype::atomic::callable::{TCallable, TCallableSignature};
    use mago_codex::ttype::atomic::scalar::TScalar;
    use mago_syntax::cst::{
        Array as ArrayExpression, ArrayElement, Expression, LegacyArray, Literal,
    };
    let literal_string = |e: &Expression| match e.unparenthesized() {
        Expression::Literal(Literal::String(s)) => Some(TAtomic::Scalar(TScalar::literal_string(
            mago_word::word(s.value?),
        ))),
        _ => None,
    };
    let argument_of =
        |i: usize, parameter: &mago_codex::metadata::parameter::FunctionLikeParameterMetadata| {
            let name = parameter.get_name().0;
            let name = name
                .as_bytes()
                .strip_prefix(b"$")
                .unwrap_or(name.as_bytes());
            invocation.get_argument(i, &[name])
        };
    let codebase = context.codebase();
    let mut templates = templates.clone();
    for (i, parameter) in function.parameters.iter().enumerate() {
        if let Some(literal) = argument_of(i, parameter).and_then(literal_string)
            && let Some(TAtomic::GenericParameter(g)) = parameter
                .get_type_metadata()
                .and_then(|t| t.type_union.types.iter().find(|t| matches!(t, TAtomic::GenericParameter(g) if matches!(g.defining_entity, GenericParent::FunctionLike(_)))))
        {
            templates.add_lower_bound(g.parameter_name, g.defining_entity, TUnion::from_atomic(literal));
        }
    }
    let templates = &templates;
    let this = this.map(|object| TypeExpansionOptions {
        self_class: Some(object.name),
        static_class_type: StaticClassType::Object(TObject::Named(object.clone())),
        ..Default::default()
    });
    let mut out = Vec::new();
    for (i, parameter) in function.parameters.iter().enumerate() {
        let Some(argument) = argument_of(i, parameter) else {
            continue;
        };
        let Some(declared) = parameter.get_type_metadata().map(|t| &t.type_union) else {
            continue;
        };
        let typed = |signature: &TCallableSignature, templates: &TemplateResult| -> Vec<TUnion> {
            signature
                .parameters
                .iter()
                .map(|p| {
                    let mut declared = p
                        .get_type_signature()
                        .cloned()
                        .unwrap_or_else(mago_codex::ttype::get_mixed);
                    if let Some(resolved) =
                        parameter_conditional(context, function, invocation, &declared)
                    {
                        declared = resolved;
                    }
                    if let Some(options) = &this {
                        expand_union(codebase, &mut declared, options);
                    }
                    inferred_type_replacer::replace(&declared, templates, codebase)
                })
                .collect()
        };
        match argument.unparenthesized() {
            callback @ (Expression::Closure(_) | Expression::ArrowFunction(_)) => {
                let Some(TAtomic::Callable(TCallable::Signature(signature))) =
                    declared.types.iter().find(|t| t.is_callable())
                else {
                    continue;
                };
                out.push(CallbackInvocation {
                    callback,
                    arguments: typed(signature, templates),
                });
            }
            Expression::Array(ArrayExpression { elements, .. })
            | Expression::LegacyArray(LegacyArray { elements, .. }) => {
                let Some((key, value)) = declared.types.iter().find_map(|t| match t {
                    TAtomic::Array(TArray::Keyed(TKeyedArray {
                        parameters: Some((k, v)),
                        ..
                    })) => Some((k, v)),
                    _ => None,
                }) else {
                    continue;
                };
                let Some(TAtomic::Callable(TCallable::Signature(signature))) =
                    value.types.iter().find(|t| t.is_callable())
                else {
                    continue;
                };
                let mut templates = templates.clone();
                let keys: Vec<TAtomic> = elements
                    .iter()
                    .filter_map(|e| match e {
                        ArrayElement::KeyValue(kv) => literal_string(kv.key),
                        _ => None,
                    })
                    .collect();
                if let Some(TAtomic::GenericParameter(g)) = key
                    .types
                    .iter()
                    .find(|t| matches!(t, TAtomic::GenericParameter(_)))
                    && !keys.is_empty()
                {
                    templates.add_lower_bound(
                        g.parameter_name,
                        g.defining_entity,
                        TUnion::from_vec(keys),
                    );
                }
                let arguments = typed(signature, &templates);
                for element in elements {
                    let value = match element {
                        ArrayElement::KeyValue(kv) => kv.value,
                        ArrayElement::Value(v) => v.value,
                        _ => continue,
                    };
                    if let callback @ (Expression::Closure(_) | Expression::ArrowFunction(_)) =
                        value.unparenthesized()
                    {
                        out.push(CallbackInvocation {
                            callback,
                            arguments: arguments.clone(),
                        });
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// ConditionalTypeForParameter::resolve() on a callback parameter typed `($param is T ? A : B)`, with the type of the
/// call's argument for `$param`: `A` when `T` is its supertype, `B` when it is not, else (a maybe) `None`, which leaves
/// both branches.
fn parameter_conditional(
    context: &ProviderContext<'_, '_, '_>,
    function: &mago_codex::metadata::function_like::FunctionLikeMetadata,
    invocation: &InvocationInfo<'_, '_, '_>,
    declared: &TUnion,
) -> Option<TUnion> {
    let [TAtomic::Conditional(conditional)] = declared.types.as_ref() else {
        return None;
    };
    let [TAtomic::Variable(variable)] = conditional.subject.types.as_ref() else {
        return None;
    };
    let (i, parameter) =
        (function.parameters.iter().enumerate()).find(|(_, p)| p.get_name().0 == *variable)?;
    let name = variable.as_bytes();
    let argument = invocation.get_argument(i, &[name.strip_prefix(b"$").unwrap_or(name)]);
    // A forwarded method's callbacks are asked for before its arguments are analysed: a literal string is read off
    let argument = match argument {
        Some(a) => context.get_expression_type(a).cloned().or_else(|| {
            let mago_syntax::cst::Expression::Literal(mago_syntax::cst::Literal::String(s)) =
                a.unparenthesized()
            else {
                return None;
            };
            Some(mago_codex::ttype::get_literal_string(mago_word::word(
                s.value?,
            )))
        })?,
        None => parameter.get_default_type()?.type_union.clone(),
    };
    let codebase = context.codebase();
    let target = &conditional.target;
    let (then, otherwise) = if conditional.negated {
        (&conditional.otherwise, &conditional.then)
    } else {
        (&conditional.then, &conditional.otherwise)
    };
    let mut result = ComparisonResult::new();
    if union_comparator::is_contained_by(
        codebase,
        &argument,
        target,
        false,
        false,
        false,
        &mut result,
    ) {
        return Some((**then).clone());
    }
    let disjoint = argument.types.iter().all(|a| {
        !union_comparator::can_expression_types_be_identical(
            codebase,
            &TUnion::from_atomic(a.clone()),
            target,
            false,
            false,
        )
    });
    disjoint.then(|| (**otherwise).clone())
}

fn infer_method_templates(
    codebase: &CodebaseMetadata,
    function: &mago_codex::metadata::function_like::FunctionLikeMetadata,
    (context, invocation): (&ProviderContext<'_, '_, '_>, &InvocationInfo<'_, '_, '_>),
    templates: &mut TemplateResult,
) {
    use mago_codex::ttype::atomic::callable::TCallable;
    let own = |t: &TAtomic| match t {
        TAtomic::GenericParameter(g)
            if matches!(g.defining_entity, GenericParent::FunctionLike(_)) =>
        {
            Some(g.clone())
        }
        _ => None,
    };
    let single = |t: &TUnion| match t.types.as_ref() {
        [one] => own(one),
        _ => None,
    };
    for (i, parameter) in function.parameters.iter().enumerate() {
        let Some(declared) = parameter.get_type_metadata().map(|t| &t.type_union) else {
            continue;
        };
        let name = parameter.get_name().0;
        let name = name
            .as_bytes()
            .strip_prefix(b"$")
            .unwrap_or(name.as_bytes());
        let argument = match invocation.get_argument(i, &[name]) {
            Some(a) => context.get_expression_type(a).cloned(),
            None => parameter.get_default_type().map(|d| d.type_union.clone()),
        };
        let Some(argument) = argument.as_ref() else {
            continue;
        };
        for atomic in declared.types.iter() {
            if atomic.is_null() {
                continue;
            }
            if let Some(g) = own(atomic)
                && declared
                    .types
                    .iter()
                    .all(|t| t.is_null() || own(t).is_some())
            {
                templates.add_lower_bound(g.parameter_name, g.defining_entity, argument.clone());
            }
            let TAtomic::Callable(TCallable::Signature(signature)) = atomic else {
                continue;
            };
            let Some(g) = signature.return_type.as_deref().and_then(single) else {
                continue;
            };
            let priced = invocation.get_argument(i, &[name]).and_then(|callback| {
                let arguments = callbacks(context, function, templates, invocation, None)
                    .into_iter()
                    .find(|c| std::ptr::eq(c.callback, callback))?
                    .arguments;
                context
                    .get_callback_return_type(callback, &arguments)
                    .cloned()
            });
            if let Some(returned) = priced {
                templates.add_lower_bound(g.parameter_name, g.defining_entity, returned);
                continue;
            }
            let returns: Vec<TUnion> = argument
                .types
                .iter()
                .filter_map(|a| match a {
                    TAtomic::Callable(TCallable::Signature(s)) => Some(
                        s.return_type
                            .as_deref()
                            .cloned()
                            .unwrap_or_else(mago_codex::ttype::get_mixed),
                    ),
                    TAtomic::Callable(TCallable::Alias(id)) => codebase
                        .get_function_like(id)
                        .and_then(|f| f.return_type_metadata.as_ref())
                        .map(|r| r.type_union.clone()),
                    _ => None,
                })
                .collect();
            for returned in returns {
                templates.add_lower_bound(g.parameter_name, g.defining_entity, returned);
            }
        }
    }
}

fn plain(t: TAtomic) -> TAtomic {
    match t {
        TAtomic::Object(TObject::Named(n)) => TAtomic::Object(TObject::Named(
            TNamedObject {
                is_this: false,
                ..n
            }
            .with_is_static(false),
        )),
        t => t,
    }
}

pub(crate) struct ScopeStaticCalls(pub(crate) std::collections::HashMap<u32, Vec<u8>>);

impl Provider for ScopeStaticCalls {
    fn meta() -> &'static ProviderMeta {
        &META
    }
}

impl mago_analyzer::plugin::ExpressionHook for ScopeStaticCalls {
    fn after_expression(
        &self,
        expr: &mago_syntax::cst::Expression<'_>,
        context: &mut mago_analyzer::plugin::HookContext<'_, '_>,
    ) -> mago_analyzer::plugin::HookResult<()> {
        use mago_span::HasSpan;
        use mago_syntax::cst::{Call, ClassLikeMemberSelector, Expression};
        let Expression::Call(Call::StaticMethod(call)) = expr else {
            return Ok(());
        };
        let ClassLikeMemberSelector::Identifier(method) = &call.method else {
            return Ok(());
        };
        let codebase = context.codebase();
        let Expression::Identifier(id) = call.class else {
            return Ok(());
        };
        let Some(class) = self.0.get(&id.span().start.offset) else {
            return Ok(());
        };
        let Some(class) = codebase.get_class_like(class).map(|k| k.name) else {
            return Ok(());
        };
        let Some(m) = codebase.get_declaring_method(class.as_bytes(), method.value) else {
            if let Some(ty) = static_of_facade(codebase, class.as_bytes(), method.value) {
                context.set_expression_type(expr, ty);
            }
            return Ok(());
        };
        let scope = m
            .method_metadata
            .as_ref()
            .is_some_and(|mm| !mm.visibility.is_public())
            && m.attributes
                .iter()
                .any(|a| a.name.as_bytes().eq_ignore_ascii_case(SCOPE));
        let inside = context
            .current_class_name()
            .is_some_and(|c| codebase.is_instance_of(c.as_bytes(), class.as_bytes()));
        if !scope || inside || !codebase.is_instance_of(class.as_bytes(), MODEL) {
            return Ok(());
        }
        let Some(model) = codebase
            .get_class_like(class.as_bytes())
            .map(|k| TNamedObject::new(k.original_name))
        else {
            return Ok(());
        };
        let builder = builder_of(codebase, &model);
        context.set_expression_type(
            expr,
            TUnion::from_atomic(TAtomic::Object(TObject::Named(builder))),
        );
        Ok(())
    }
}

pub(crate) fn with_method_class(
    codebase: &CodebaseMetadata,
    class: &[u8],
    method: &[u8],
) -> Option<mago_word::Word> {
    const CLASSES: [&[u8]; 3] = [
        b"Illuminate\\Http\\RedirectResponse",
        b"Illuminate\\View\\View",
        b"Illuminate\\Contracts\\View\\View",
    ];
    if !method.starts_with(b"with") || codebase.method_exists(class, method) {
        return None;
    }
    let k = codebase.get_class_like(class)?;
    CLASSES
        .iter()
        .any(|c| k.original_name.as_bytes() == *c)
        .then_some(k.original_name)
}

/// `MutatingScope::getType()` resolves late-resolvable types even while they hold a template
/// (`TypeUtils::resolveLateResolvableTypes($type, true)`): a call that returns `builder-of<TModel>` in the body of a
/// function generic in `TModel` is `Builder<TModel>`. Mago's expander keeps the placeholder until the template is
/// gone, so the call's type resolves it here.
pub(crate) struct LateBuilders;

impl Provider for LateBuilders {
    fn meta() -> &'static ProviderMeta {
        &META
    }
}

impl mago_analyzer::plugin::ExpressionHook for LateBuilders {
    fn after_expression(
        &self,
        expr: &mago_syntax::cst::Expression<'_>,
        context: &mut mago_analyzer::plugin::HookContext<'_, '_>,
    ) -> mago_analyzer::plugin::HookResult<()> {
        use mago_codex::ttype::expander::BUILDER_OF;
        let mago_syntax::cst::Expression::Call(_) = expr else {
            return Ok(());
        };
        let late = |t: &TAtomic| matches!(t, TAtomic::Object(TObject::Named(n)) if n.name.as_bytes() == BUILDER_OF);
        let Some(ty) = (context.get_expression_type(expr)).filter(|ty| ty.types.iter().any(late))
        else {
            return Ok(());
        };
        let mut types = Vec::new();
        for t in ty.types.iter() {
            match t {
                TAtomic::Object(TObject::Named(n)) if late(t) => {
                    let arguments = n.type_parameters.as_deref().unwrap_or_default();
                    let Some(resolved) = late_builder(context.codebase(), BUILDER_OF, arguments)
                    else {
                        return Ok(());
                    };
                    types.extend(resolved.types.iter().cloned());
                }
                t => types.push(t.clone()),
            }
        }
        context.set_expression_type(expr, TUnion::from_vec(types));
        Ok(())
    }
}

pub(crate) fn late_builder(
    codebase: &CodebaseMetadata,
    name: &[u8],
    arguments: &[TUnion],
) -> Option<TUnion> {
    match (name, arguments) {
        (mago_codex::ttype::expander::BUILDER_OF, [model, relation @ ..]) => {
            let (relation, unknown) = relation
                .first()
                .map_or((None, false), |key| resolve_relations(codebase, model, key));
            let related = match relation.as_ref().and_then(|r| related_model(codebase, r)) {
                Some(related) => related,
                None if unknown => TUnion::from_atomic(TAtomic::Object(TObject::Named(
                    TNamedObject::new(mago_word::word("Illuminate\\Database\\Eloquent\\Model")),
                ))),
                None => model.clone(),
            };
            // `$modelType->getObjectClassNames()`: a template's are its bound's, and the builder keeps the template
            let builders: Vec<TAtomic> = related
                .types
                .iter()
                .flat_map(|t| match t {
                    TAtomic::GenericParameter(p) => {
                        p.constraint.types.iter().map(|b| (t, b)).collect()
                    }
                    _ => vec![(t, t)],
                })
                .filter_map(|(t, class)| match class {
                    TAtomic::Object(TObject::Named(n)) if is_model(codebase, n.name.as_bytes()) => {
                        let builder = builder_name(codebase, n.name.as_bytes());
                        let generic = codebase
                            .get_class_like(builder.as_bytes())
                            .is_some_and(|k| !k.template_types.is_empty());
                        let model = TUnion::from_atomic(t.clone());
                        Some(TAtomic::Object(TObject::Named(
                            TNamedObject::new_with_type_parameters(
                                builder,
                                generic.then(|| vec![model]),
                            ),
                        )))
                    }
                    _ => None,
                })
                .collect();
            (!builders.is_empty()).then(|| TUnion::from_vec(builders))
        }
        (mago_codex::ttype::expander::RELATION_OF, [model, key]) => {
            let relation = resolve_relations(codebase, model, key)
                .0
                .unwrap_or_else(|| {
                    let mixed = mago_codex::ttype::get_mixed();
                    TUnion::from_atomic(TAtomic::Object(TObject::Named(
                        TNamedObject::new_with_type_parameters(
                            mago_word::word("Illuminate\\Database\\Eloquent\\Relations\\Relation"),
                            Some(vec![mixed.clone(), mixed.clone(), mixed]),
                        )
                        .with_variances(Some(vec![Variance::Bivariant; 3])),
                    )))
                });
            let mut relation =
                TUnion::from_vec(relation.types.iter().cloned().map(plain).collect());
            relation.set_ignore_nullable_issues(true);
            relation.set_ignore_falsable_issues(true);
            Some(relation)
        }
        _ => None,
    }
}

fn relation_model(codebase: &CodebaseMetadata, receiver: &TNamedObject) -> Option<TNamedObject> {
    let metadata = codebase.get_class_like(receiver.name.as_bytes())?;
    let relation = codebase.get_class_like(RELATION)?;
    let related = get_specialized_template_type(
        codebase,
        mago_word::word("TRelatedModel"),
        relation.name,
        metadata,
        receiver.type_parameters.as_deref(),
    )
    .and_then(|r| match r.types.first() {
        Some(TAtomic::Object(TObject::Named(n))) => Some(TNamedObject::new(n.name)),
        _ => None,
    })
    .unwrap_or_else(|| TNamedObject::new(mago_word::word("Illuminate\\Database\\Eloquent\\Model")));
    is_model(codebase, related.name.as_bytes()).then_some(related)
}

fn is_model(codebase: &CodebaseMetadata, class: &[u8]) -> bool {
    class.eq_ignore_ascii_case(MODEL) || codebase.is_instance_of(class, MODEL)
}

fn related_model(codebase: &CodebaseMetadata, relation: &TUnion) -> Option<TUnion> {
    let definer = codebase.get_class_like(RELATION)?.name;
    let models: Vec<TAtomic> = relation
        .types
        .iter()
        .filter_map(|t| match t {
            TAtomic::Object(TObject::Named(n)) => get_specialized_template_type(
                codebase,
                mago_word::word("TRelatedModel"),
                definer,
                codebase.get_class_like(n.name.as_bytes())?,
                n.type_parameters.as_deref(),
            ),
            _ => None,
        })
        .flat_map(|u| u.types.into_owned())
        .collect();
    (!models.is_empty()).then(|| TUnion::from_vec(models))
}

fn resolve_relations(
    codebase: &CodebaseMetadata,
    model: &TUnion,
    key: &TUnion,
) -> (Option<TUnion>, bool) {
    use mago_codex::ttype::atomic::scalar::TScalar;
    let keys: Option<Vec<&[u8]>> = key
        .types
        .iter()
        .map(|t| match t {
            TAtomic::Scalar(TScalar::String(s)) => s.get_known_literal_value(),
            _ => None,
        })
        .collect();
    let Some(keys) = keys.filter(|k| !k.is_empty()) else {
        return (None, false);
    };
    let mut results = Vec::new();
    let mut unknown = false;
    for path in keys {
        let path = path.split(|&b| b == b':').next().unwrap_or_default();
        let (relation, failed) = follow_relation_path(codebase, model, path);
        unknown |= failed;
        results.extend(relation.into_iter().flat_map(|r| r.types.into_owned()));
    }
    (
        (!results.is_empty()).then(|| TUnion::from_vec(results)),
        unknown,
    )
}

fn follow_relation_path(
    codebase: &CodebaseMetadata,
    model: &TUnion,
    path: &[u8],
) -> (Option<TUnion>, bool) {
    let mut related = model.clone();
    let mut relation = None;
    for name in path.split(|&b| b == b'.') {
        let mut relations = Vec::new();
        for t in related.types.iter() {
            let TAtomic::Object(TObject::Named(n)) = t else {
                continue;
            };
            let class = n.name.as_bytes();
            if !codebase.method_exists(class, name) {
                continue;
            }
            let Some(returned) =
                method_type(codebase, class, &TNamedObject::new(n.name), name, None)
            else {
                continue;
            };
            let relations_only = !returned.types.is_empty()
                && returned.types.iter().all(|r| {
                    matches!(r, TAtomic::Object(TObject::Named(o)) if o.name.as_bytes().eq_ignore_ascii_case(RELATION) || codebase.is_instance_of(o.name.as_bytes(), RELATION))
                });
            if relations_only {
                relations.extend(returned.types.into_owned());
            }
        }
        if relations.is_empty() {
            return (None, is_unknown_model(codebase, &related));
        }
        let union = TUnion::from_vec(relations);
        let Some(next) = related_model(codebase, &union) else {
            return (Some(union), false);
        };
        related = next;
        relation = Some(union);
    }
    (relation, false)
}

fn is_unknown_model(codebase: &CodebaseMetadata, ty: &TUnion) -> bool {
    let classes: Vec<_> = ty
        .types
        .iter()
        .filter_map(|t| match t {
            TAtomic::Object(TObject::Named(n)) => codebase.get_class_like(n.name.as_bytes()),
            _ => None,
        })
        .collect();
    classes.is_empty() || classes.iter().any(|k| k.flags.is_abstract())
}
