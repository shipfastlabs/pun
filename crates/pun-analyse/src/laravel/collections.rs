use mago_codex::metadata::CodebaseMetadata;
use mago_codex::misc::GenericParent;
use mago_codex::ttype::atomic::TAtomic;
use mago_codex::ttype::atomic::object::TObject;
use mago_codex::ttype::atomic::object::named::TNamedObject;
use mago_codex::ttype::atomic::scalar::TScalar;
use mago_codex::ttype::expander::{StaticClassType, TypeExpansionOptions, expand_union};
use mago_codex::ttype::template::{TemplateResult, inferred_type_replacer};
use mago_codex::ttype::union::TUnion;
use mago_codex::ttype::{TType, TypeRef};
use mago_codex::ttype::{get_int, get_mixed, get_specialized_template_type};
use mago_word::{Word, word};

pub(crate) const ELOQUENT_COLLECTION: &[u8] = b"Illuminate\\Database\\Eloquent\\Collection";
const RELATION: &[u8] = b"Illuminate\\Database\\Eloquent\\Relations\\Relation";
const HAS_COLLECTION: &[u8] = b"Illuminate\\Database\\Eloquent\\HasCollection";
const ENUMERABLE: &[u8] = b"Illuminate\\Support\\Enumerable";
const SUPPORT_COLLECTION: &[u8] = b"Illuminate\\Support\\Collection";
const MODEL: &[u8] = b"Illuminate\\Database\\Eloquent\\Model";

fn named(class: Word, parameters: Option<Vec<TUnion>>) -> TAtomic {
    TAtomic::Object(TObject::Named(TNamedObject::new_with_type_parameters(
        class, parameters,
    )))
}

/// CollectionHelper::determineCollectionType(): the model's `#[CollectedBy]` when `newCollection()` is Laravel's own,
/// else what `newCollection()` returns, which can be a union or an intersection.
fn collection_type(codebase: &CodebaseMetadata, model: &[u8]) -> TUnion {
    let fallback = || TUnion::from_atomic(named(word(ELOQUENT_COLLECTION), None));
    let Some(k) = codebase.get_class_like(model) else {
        return fallback();
    };
    // the attribute is read by HasCollection::newCollection(), so it has no effect when that method is overridden
    let declaring = codebase.get_declaring_method_class(model, b"newCollection");
    let own = declaring.is_some_and(|d| {
        ![HAS_COLLECTION, MODEL]
            .iter()
            .any(|c| d.as_bytes().eq_ignore_ascii_case(c))
    });
    if !own && let Some(class) = super::attributes::collected_by(codebase, model) {
        return TUnion::from_atomic(named(class, None));
    }
    let Some(mut returned) = codebase
        .get_declaring_method(model, b"newCollection")
        .and_then(|f| f.return_type_metadata.as_ref())
        .map(|t| t.type_union.clone())
    else {
        return fallback();
    };
    let options = TypeExpansionOptions {
        self_class: declaring,
        static_class_type: StaticClassType::Object(TObject::Named(TNamedObject::new(
            k.original_name,
        ))),
        ..Default::default()
    };
    expand_union(codebase, &mut returned, &options);
    let objects = returned
        .types
        .iter()
        .all(|t| matches!(t, TAtomic::Object(TObject::Named(_))));
    if objects { returned } else { fallback() }
}

/// CollectionHelper::determineCollectionClass() on one member of the collection type: a collection takes the key and
/// the model as its type arguments, and the other members of an intersection keep theirs.
fn collection_member(
    codebase: &CodebaseMetadata,
    member: &TAtomic,
    key: &TUnion,
    model: &TUnion,
) -> TAtomic {
    let TAtomic::Object(TObject::Named(n)) = member else {
        return member.clone();
    };
    let class = n.name.as_bytes();
    let collection = [ENUMERABLE, SUPPORT_COLLECTION, ELOQUENT_COLLECTION]
        .iter()
        .any(|c| class.eq_ignore_ascii_case(c) || codebase.is_instance_of(class, c));
    let mut result = match codebase.get_class_like(class) {
        Some(k) if collection => {
            let parameters = match k.template_types.len() {
                2 => Some(vec![key.clone(), model.clone()]),
                1 if k.template_types.contains_key(&word("TModel")) => Some(vec![model.clone()]),
                _ => None,
            };
            TNamedObject::new_with_type_parameters(k.original_name, parameters)
        }
        _ => {
            // Larastan puts the model where the type says `static`
            let mut other = n.clone();
            for parameter in other.type_parameters.iter_mut().flatten() {
                *parameter = without_static(parameter);
            }
            other
        }
    };
    result.intersection_types = n.intersection_types.as_ref().map(|members| {
        Box::new(
            members
                .iter()
                .map(|m| collection_member(codebase, m, key, model))
                .collect(),
        )
    });
    TAtomic::Object(TObject::Named(result))
}

fn without_static(ty: &TUnion) -> TUnion {
    TUnion::from_vec(
        ty.types
            .iter()
            .map(|t| match t {
                TAtomic::Object(TObject::Named(n)) if n.is_static => {
                    TAtomic::Object(TObject::Named(n.clone().with_is_static(false)))
                }
                t => t.clone(),
            })
            .collect(),
    )
}

pub(crate) fn collection_class(codebase: &CodebaseMetadata, model: &[u8]) -> TUnion {
    keyed_collection_class(codebase, model, &get_int())
}

fn keyed_collection_class(codebase: &CodebaseMetadata, model: &[u8], key: &TUnion) -> TUnion {
    let name = codebase
        .get_class_like(model)
        .map_or_else(|| word(model), |m| m.original_name);
    let value = TUnion::from_atomic(named(name, None));
    TUnion::from_vec(
        collection_type(codebase, model)
            .types
            .iter()
            .map(|member| collection_member(codebase, member, key, &value))
            .collect(),
    )
}

pub(crate) fn collection_of(
    codebase: &CodebaseMetadata,
    model: &TUnion,
    key: Option<&TUnion>,
) -> Option<TUnion> {
    let classes = object_class_names(model);
    let models = classes.iter().any(|c| {
        c.as_bytes().eq_ignore_ascii_case(MODEL) || codebase.is_instance_of(c.as_bytes(), MODEL)
    });
    let key = key.cloned().unwrap_or_else(|| {
        let mut key = TUnion::from_vec(vec![
            TAtomic::Scalar(TScalar::int()),
            TAtomic::Scalar(TScalar::string()),
        ]);
        key.set_ignore_nullable_issues(true);
        key.set_ignore_falsable_issues(true);
        key
    });
    models.then(|| {
        TUnion::from_vec(
            classes
                .iter()
                .flat_map(|c| {
                    keyed_collection_class(codebase, c.as_bytes(), &key)
                        .types
                        .into_owned()
                })
                .collect(),
        )
    })
}

fn object_class_names(ty: &TUnion) -> Vec<Word> {
    ty.types
        .iter()
        .filter_map(|t| match t {
            TAtomic::Object(TObject::Named(n)) => Some(n.name),
            _ => None,
        })
        .collect()
}

fn collection_models(codebase: &CodebaseMetadata, n: &TNamedObject) -> Option<Vec<Word>> {
    let class = n.name.as_bytes();
    if !class.eq_ignore_ascii_case(ELOQUENT_COLLECTION)
        && !codebase.is_instance_of(class, ELOQUENT_COLLECTION)
    {
        return None;
    }
    let k = codebase.get_class_like(class)?;
    let models = get_specialized_template_type(
        codebase,
        word("TModel"),
        codebase.get_class_like(ELOQUENT_COLLECTION)?.name,
        k,
        n.type_parameters.as_deref(),
    )?;
    Some(object_class_names(&models))
}

pub(crate) fn references_collection(ty: &TUnion) -> bool {
    ty.types.iter().any(|t| match t {
        TAtomic::Object(TObject::Named(n)) => {
            n.name.as_bytes().eq_ignore_ascii_case(ELOQUENT_COLLECTION)
                || n.type_parameters
                    .iter()
                    .flatten()
                    .any(references_collection)
        }
        _ => false,
    })
}

pub(crate) fn replace_collections(codebase: &CodebaseMetadata, ty: &TUnion) -> TUnion {
    if !references_collection(ty) {
        return ty.clone();
    }
    let mut types = Vec::new();
    for t in ty.types.iter() {
        let TAtomic::Object(TObject::Named(n)) = t else {
            types.push(t.clone());
            continue;
        };
        match collection_models(codebase, n) {
            Some(models) if !models.is_empty() => {
                types.extend(
                    models
                        .iter()
                        .flat_map(|m| collection_class(codebase, m.as_bytes()).types.into_owned()),
                );
            }
            Some(_) => types.push(t.clone()),
            None => {
                let mut n = n.clone();
                if let Some(parameters) = n.type_parameters.as_mut() {
                    for p in parameters.iter_mut() {
                        *p = replace_collections(codebase, p);
                    }
                }
                types.push(TAtomic::Object(TObject::Named(n)));
            }
        }
    }
    TUnion::from_vec(types)
}

pub(crate) fn is_relation(codebase: &CodebaseMetadata, ty: &TUnion) -> bool {
    !ty.types.is_empty()
        && ty.types.iter().all(|a| {
            matches!(a, TAtomic::Object(TObject::Named(n)) if codebase.is_instance_of(n.name.as_bytes(), RELATION))
        })
}

pub(crate) fn relation_property(
    codebase: &CodebaseMetadata,
    object: &TNamedObject,
    property: &str,
) -> Option<TUnion> {
    let class = object.name.as_bytes();
    let method = codebase.get_declaring_method(class, property.as_bytes())?;
    let declared = &method.return_type_metadata.as_ref()?.type_union;
    if !is_relation(codebase, declared) {
        return None;
    }
    let mut returned = declared.clone();
    let options = TypeExpansionOptions {
        self_class: Some(codebase.get_class_like(class)?.name),
        static_class_type: StaticClassType::Object(TObject::Named(object.clone())),
        ..Default::default()
    };
    expand_union(codebase, &mut returned, &options);
    let relation = codebase.get_class_like(RELATION)?.name;
    let mut types = Vec::new();
    for t in returned.types.iter() {
        let TAtomic::Object(TObject::Named(n)) = t else {
            types.push(t.clone());
            continue;
        };
        let k = codebase.get_class_like(n.name.as_bytes())?;
        let mut result = get_specialized_template_type(
            codebase,
            word("TResult"),
            relation,
            k,
            n.type_parameters.as_deref(),
        )?;
        for _ in 0..4 {
            let pending: Vec<_> = result
                .get_all_child_nodes()
                .into_iter()
                .filter_map(|node| match node {
                    TypeRef::Atomic(TAtomic::GenericParameter(p)) => match p.defining_entity {
                        GenericParent::ClassLike(class) if class != k.name && class != relation => {
                            Some((p.parameter_name, class))
                        }
                        _ => None,
                    },
                    _ => None,
                })
                .collect();
            if pending.is_empty() {
                break;
            }
            let mut templates = TemplateResult::default();
            for (name, class) in pending {
                if let Some(t) = get_specialized_template_type(
                    codebase,
                    name,
                    class,
                    k,
                    n.type_parameters.as_deref(),
                ) {
                    templates.add_lower_bound(name, GenericParent::ClassLike(class), t);
                }
            }
            result = inferred_type_replacer::replace(&result, &templates, codebase);
        }
        types.extend(result.types.iter().cloned());
    }
    Some(replace_collections(codebase, &TUnion::from_vec(types)))
}

/// The type of a member of a higher-order proxy's items, as `Type::getMethod()` and `getInstanceProperty()` find it:
/// `mixed` has every member, itself `mixed`, a template has its bound's, and a union only what each of its types has.
/// `member` answers for one object type; an item without the member gives `None`.
pub(crate) fn proxied_member(
    items: &TUnion,
    member: &dyn Fn(&TAtomic) -> Option<TUnion>,
) -> Option<TUnion> {
    let mut found = Vec::new();
    for item in items.types.iter() {
        let ty = match item {
            TAtomic::Mixed(_) => get_mixed(),
            TAtomic::GenericParameter(p) => proxied_member(&p.constraint, member)?,
            item => member(item)?,
        };
        for t in ty.types.into_owned() {
            if !found.contains(&t) {
                found.push(t);
            }
        }
    }
    (!found.is_empty()).then(|| TUnion::from_vec(found))
}

/// HigherOrderCollectionProxyHelper::determineReturnType(): the result of `$collection->{name}->member`, whose member
/// is a `returned` on each item.
pub(crate) fn proxy_result(
    codebase: &CodebaseMetadata,
    name: &str,
    value: &TUnion,
    returned: TUnion,
    collection: &TUnion,
) -> Option<TUnion> {
    use mago_codex::ttype::comparator::{ComparisonResult, union_comparator};
    let collection_class = match collection.types.as_ref() {
        [TAtomic::Object(TObject::Named(c))] => c.name,
        _ => word(ELOQUENT_COLLECTION),
    };
    let generic = |class: Word, key: TUnion, value: TUnion| -> Option<TUnion> {
        let k = codebase.get_class_like(class.as_bytes())?;
        let parameters = match k.template_types.len() {
            2 => Some(vec![key, value]),
            1 if k.template_types.contains_key(&word("TModel")) => Some(vec![value]),
            _ => None,
        };
        Some(TUnion::from_atomic(named(k.original_name, parameters)))
    };
    let benevolent = || {
        let mut t = mago_codex::ttype::get_int_or_string();
        t.set_ignore_nullable_issues(true);
        t.set_ignore_falsable_issues(true);
        t
    };
    let support = word("Illuminate\\Support\\Collection");
    match name {
        "average" | "avg" => Some(mago_codex::ttype::get_float()),
        "contains" | "every" | "some" => Some(mago_codex::ttype::get_bool()),
        "each" | "filter" | "reject" | "skipUntil" | "skipWhile" | "sortBy" | "sortByDesc"
        | "takeUntil" | "takeWhile" | "unique" => {
            generic(collection_class, get_int(), value.clone())
        }
        "keyBy" => generic(collection_class, benevolent(), value.clone()),
        "first" if value.is_mixed() => Some(value.clone()),
        "first" => Some(TUnion::from_vec(
            value.types.iter().cloned().chain([TAtomic::Null]).collect(),
        )),
        "flatMap" => generic(support, get_int(), get_mixed()),
        "groupBy" => generic(
            collection_class,
            // Collection::groupBy() casts a bool group key to int
            if returned.is_int() || returned.is_bool() {
                get_int()
            } else {
                benevolent()
            },
            generic(collection_class, get_int(), value.clone())?,
        ),
        "partition" => generic(
            collection_class,
            get_int(),
            generic(collection_class, get_int(), value.clone())?,
        ),
        "map" => generic(support, benevolent(), returned),
        "max" | "min" => Some(returned),
        "sum" => {
            // `isInteger()->yes() || accepts(int)`: an int-backed enum's literal values sum to an int too
            (returned.is_int()
                || union_comparator::is_contained_by(
                    codebase,
                    &get_int(),
                    &returned,
                    false,
                    false,
                    true,
                    &mut ComparisonResult::new(),
                ))
            .then(get_int)
        }
        _ => None,
    }
}
