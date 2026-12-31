use std::collections::HashMap;
use std::sync::Arc;

use mago_analyzer::plugin::context::{InvocationInfo, ProviderContext};
use mago_analyzer::plugin::provider::method::{MethodReturnTypeProvider, MethodTarget};
use mago_analyzer::plugin::provider::{Provider, ProviderMeta};
use mago_codex::metadata::CodebaseMetadata;
use mago_codex::ttype::atomic::TAtomic;
use mago_codex::ttype::atomic::array::TArray;
use mago_codex::ttype::atomic::array::key::ArrayKey;
use mago_codex::ttype::atomic::array::keyed::{KnownItems, TKeyedArray};
use mago_codex::ttype::atomic::object::TObject;
use mago_codex::ttype::flags::UnionFlags;
use mago_codex::ttype::union::TUnion;
use mago_codex::ttype::{
    get_arraykey, get_explicit_mixed, get_literal_string, get_mixed, get_string,
};
use mago_word::word;

use crate::laravel::{Models, Serialization, accessor_type, camel, cast_type, has_accessor};

const MODEL: &[u8] = b"Illuminate\\Database\\Eloquent\\Model";
const DATE_TIME: &[u8] = b"DateTimeInterface";
const ENUMERABLE: &[u8] = b"Illuminate\\Support\\Enumerable";
const ARRAYABLE: &[u8] = b"Illuminate\\Contracts\\Support\\Arrayable";

static META: ProviderMeta = ProviderMeta::new(
    "pun-model-serialization",
    "pun",
    "Larastan's model serialization shapes",
);

/// ModelSerializationDynamicMethodReturnTypeExtension: `toArray()` and `attributesToArray()` of a model that keeps
/// Eloquent's serialization are a shape of its columns and appends, unsealed for selects, aggregates and relations.
pub(super) struct ModelArrays {
    pub models: Arc<Models>,
    pub serializations: Arc<HashMap<String, Serialization>>,
}

impl Provider for ModelArrays {
    fn meta() -> &'static ProviderMeta {
        &META
    }
}

impl MethodReturnTypeProvider for ModelArrays {
    fn targets() -> &'static [MethodTarget] {
        static TARGETS: [MethodTarget; 2] = [
            MethodTarget::any_class(b"toArray"),
            MethodTarget::any_class(b"attributesToArray"),
        ];
        &TARGETS
    }

    fn get_return_type(
        &self,
        context: &ProviderContext<'_, '_, '_>,
        class: &[u8],
        method: &[u8],
        invocation: &InvocationInfo<'_, '_, '_>,
    ) -> Option<TUnion> {
        let codebase = context.codebase();
        let class = invocation
            .inner()
            .target
            .get_method_context()
            .map_or(class, |t| t.class_like_metadata.name.as_bytes());
        let metadata = codebase.get_class_like(class)?;
        if !codebase.is_instance_of(class, MODEL)
            || metadata.flags.is_abstract()
            || class.eq_ignore_ascii_case(MODEL)
        {
            return None;
        }
        // a model that overrides the serialization or its configuration keeps the declared type; Model's own methods
        // may come from its traits
        let overridden = [
            method,
            b"attributesToArray",
            b"getAppends",
            b"getHidden",
            b"getVisible",
        ]
        .iter()
        .any(|name| {
            match (
                codebase.get_declaring_method(class, name),
                codebase.get_declaring_method(MODEL, name),
            ) {
                (Some(own), Some(model)) => !std::ptr::eq(own, model),
                _ => false,
            }
        });
        if overridden {
            return None;
        }
        let name = metadata.original_name.as_str_lossy().into_owned();
        let key = name.to_ascii_lowercase();
        let serialization = self.serializations.get(&key)?;
        let mut names = serialization.columns.clone();
        for append in &serialization.appends {
            if !names.contains(append) {
                names.push(append.clone());
            }
        }
        if names.is_empty() {
            return None;
        }
        let mut items = KnownItems::default();
        for attribute in names {
            if serialization.hidden.contains(&attribute)
                || !serialization.visible.is_empty() && !serialization.visible.contains(&attribute)
            {
                continue;
            }
            let ty = self.attribute(codebase, &name, &attribute, serialization);
            items.insert(ArrayKey::String(word(attribute.as_bytes())), (true, ty));
        }
        let mut keys = get_string();
        keys.flags.insert(UnionFlags::CONSTANT_ARRAY_KEY);
        let mut shape = TKeyedArray::new_with_parameters(Arc::new(keys), Arc::new(get_mixed()));
        shape.known_items = Some(items.into());
        Some(TUnion::from_atomic(TAtomic::Array(TArray::Keyed(shape))))
    }
}

impl ModelArrays {
    /// attributeType(): the accessor's or column's type, as `toArray()` serializes it.
    fn attribute(
        &self,
        codebase: &CodebaseMetadata,
        model: &str,
        attribute: &str,
        s: &Serialization,
    ) -> TUnion {
        let accessor = has_accessor(codebase, model, attribute);
        let mut ty = if accessor {
            accessor_type(codebase, model, attribute).unwrap_or_else(get_mixed)
        } else if let Some(ty) = self
            .models
            .get(&model.to_ascii_lowercase())
            .and_then(|p| p.get(attribute))
        {
            ty.clone()
        } else {
            return get_mixed();
        };
        let cast = s.casts.get(attribute);
        let cast_class = cast
            .map(|c| c.split(':').next().unwrap_or_default())
            .and_then(|c| codebase.get_class_like(c.as_bytes()));
        let class_cast = cast_class.is_some_and(|k| {
            !k.kind.is_enum()
                && !codebase.is_instance_of(
                    k.name.as_bytes(),
                    b"Illuminate\\Contracts\\Database\\Eloquent\\CastsInboundAttributes",
                )
        });
        let enum_cast = !accessor && cast_class.is_some_and(|k| k.kind.is_enum());
        let mut date = !accessor
            || codebase
                .get_declaring_method(model.as_bytes(), camel(attribute).as_bytes())
                .is_some();
        if let (true, Some(cast)) = (accessor && class_cast, cast) {
            // mutateAttributeForArray() reads class casts before accessors, without their serialize hook
            ty = cast_type(cast, get_mixed(), &ty, codebase);
            date = false;
        }
        let cast = if accessor { None } else { cast };
        if let (false, true, Some(k)) = (accessor, class_cast, cast_class) {
            let cast_name = k.original_name.as_str_lossy().into_owned();
            let base = cast_name.rsplit('\\').next().unwrap_or_default();
            if matches!(base, "AsArrayObject" | "AsEncryptedArrayObject") {
                let mut keys = get_arraykey();
                keys.set_ignore_nullable_issues(false);
                let array = TKeyedArray::new_with_parameters(Arc::new(keys), Arc::new(get_mixed()));
                return TUnion::from_atomic(TAtomic::Array(TArray::Keyed(array))).as_nullable();
            }
            if codebase.is_instance_of(
                cast_name.as_bytes(),
                b"Illuminate\\Contracts\\Database\\Eloquent\\Castable",
            ) && !matches!(
                base,
                "AsCollection" | "AsEncryptedCollection" | "AsStringable"
            ) {
                return get_mixed();
            }
            if let Some(serialized) = returned(codebase, cast_name.as_bytes(), b"serialize") {
                ty = serialized;
                date = false;
            }
        }
        let types = ty
            .types
            .iter()
            .flat_map(|atomic| {
                self.serialized(
                    codebase,
                    model,
                    atomic,
                    cast.map(String::as_str),
                    date,
                    enum_cast,
                )
            })
            .collect();
        let mut serialized = TUnion::from_vec(types);
        serialized.flags = ty.flags;
        serialized
    }

    fn serialized(
        &self,
        codebase: &CodebaseMetadata,
        model: &str,
        atomic: &TAtomic,
        cast: Option<&str>,
        date: bool,
        enum_cast: bool,
    ) -> Vec<TAtomic> {
        let name = match atomic {
            TAtomic::Object(TObject::Named(n)) => n.name,
            TAtomic::Object(TObject::Enum(e)) => e.name,
            atomic => return vec![atomic.clone()],
        };
        let class = name.as_bytes();
        if date && codebase.is_instance_of(class, DATE_TIME) {
            let formatted = cast.is_some_and(|c| {
                c.split_once(':').is_some_and(|(base, _)| {
                    matches!(
                        base,
                        "date" | "datetime" | "immutable_date" | "immutable_datetime"
                    )
                })
            });
            return if formatted {
                get_string().types.into_owned()
            } else {
                returned(codebase, model.as_bytes(), b"serializeDate")
                    .unwrap_or_else(get_string)
                    .types
                    .into_owned()
            };
        }
        if codebase.is_instance_of(class, ENUMERABLE) {
            let parameters = match atomic {
                TAtomic::Object(TObject::Named(n)) => n.type_parameters.as_deref(),
                _ => None,
            };
            let key = parameters
                .and_then(|p| p.first().cloned())
                .unwrap_or_else(get_arraykey);
            let value = parameters
                .and_then(|p| p.get(1).cloned())
                .unwrap_or_else(get_explicit_mixed);
            let value = TUnion::from_vec(
                value
                    .types
                    .iter()
                    .flat_map(|item| match item {
                        TAtomic::Object(TObject::Named(n))
                            if codebase.is_instance_of(n.name.as_bytes(), ARRAYABLE) =>
                        {
                            returned(codebase, n.name.as_bytes(), b"toArray")
                                .map_or_else(|| vec![item.clone()], |t| t.types.into_owned())
                        }
                        item => vec![item.clone()],
                    })
                    .collect(),
            );
            let array = TKeyedArray::new_with_parameters(Arc::new(key), Arc::new(value));
            return vec![TAtomic::Array(TArray::Keyed(array))];
        }
        if codebase.is_instance_of(class, ARRAYABLE)
            && let Some(array) = returned(codebase, class, b"toArray")
        {
            return array.types.into_owned();
        }
        if enum_cast
            && let Some(k) = codebase.get_class_like(class)
            && k.kind.is_enum()
        {
            let mut cases: Vec<_> = k.enum_cases.values().collect();
            cases.sort_by_key(|case| case.name_span.start.offset);
            let values: Vec<TAtomic> = cases
                .into_iter()
                .flat_map(|case| {
                    case.value_type.clone().map_or_else(
                        || get_literal_string(case.name).types.into_owned(),
                        |v| vec![v],
                    )
                })
                .collect();
            return if values.is_empty() {
                get_mixed().types.into_owned()
            } else {
                values
            };
        }
        vec![atomic.clone()]
    }
}

fn returned(codebase: &CodebaseMetadata, class: &[u8], method: &[u8]) -> Option<TUnion> {
    codebase
        .get_declaring_method(class, method)?
        .return_type_metadata
        .as_ref()
        .map(|t| t.type_union.clone())
}
