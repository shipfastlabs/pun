//! The class attributes Laravel reads off a model, looked up where Laravel looks them up.

use mago_codex::metadata::CodebaseMetadata;
use mago_codex::metadata::attribute::{AttributeArgumentMetadata, AttributeMetadata};
use mago_codex::metadata::class_like::ClassLikeMetadata;
use mago_codex::ttype::atomic::TAtomic;
use mago_codex::ttype::atomic::scalar::TScalar;
use mago_codex::ttype::atomic::scalar::class_like_string::TClassLikeString;
use mago_word::{Word, word};

const USE_ELOQUENT_BUILDER: &[u8] =
    b"Illuminate\\Database\\Eloquent\\Attributes\\UseEloquentBuilder";
const COLLECTED_BY: &[u8] = b"Illuminate\\Database\\Eloquent\\Attributes\\CollectedBy";
const MODEL: &[u8] = b"Illuminate\\Database\\Eloquent\\Model";

/// BuilderHelper::findUseEloquentBuilderClassName(): the class the model's `#[UseEloquentBuilder]` names; since Laravel
/// 13.31 the first one on the model, its traits, then each parent and its traits.
pub(crate) fn use_eloquent_builder(codebase: &CodebaseMetadata, model: &[u8]) -> Option<Word> {
    let classes: Vec<&ClassLikeMetadata> = if laravel_at_least(codebase, "13.31") {
        lineage(codebase, model)
            .flat_map(|k| std::iter::once(k).chain(own_traits(codebase, k)))
            .collect()
    } else {
        codebase.get_class_like(model).into_iter().collect()
    };
    let attribute = classes
        .into_iter()
        .find_map(|k| attribute(k, USE_ELOQUENT_BUILDER))?;
    class_argument(attribute.arguments.iter().find(|a| {
        a.name
            .is_none_or(|n| n.as_bytes().eq_ignore_ascii_case(b"builderClass"))
    })?)
}

/// CollectionHelper::findCollectedByClassName(): the class the model's `#[CollectedBy]` names, since Laravel 13.4 also
/// a parent's. Only a positional argument counts.
pub(crate) fn collected_by(codebase: &CodebaseMetadata, model: &[u8]) -> Option<Word> {
    let classes = if laravel_at_least(codebase, "13.4") {
        usize::MAX
    } else {
        1
    };
    class_argument(lineage(codebase, model).take(classes).find_map(|k| {
        attribute(k, COLLECTED_BY)?
            .arguments
            .first()
            .filter(|a| a.name.is_none())
    })?)
}

fn attribute<'c>(k: &'c ClassLikeMetadata, name: &[u8]) -> Option<&'c AttributeMetadata> {
    k.attributes
        .iter()
        .find(|a| a.name.as_bytes().eq_ignore_ascii_case(name))
}

/// The class an argument names, as `X::class` or as a string.
fn class_argument(argument: &AttributeArgumentMetadata) -> Option<Word> {
    match argument.value_type.as_ref()?.types.first()? {
        TAtomic::Scalar(TScalar::ClassLikeString(TClassLikeString::Literal { value })) => {
            Some(*value)
        }
        other => {
            let name = other.get_literal_string_value()?;
            let start = name.iter().position(|b| *b != b'\\')?;
            Some(word(&name[start..]))
        }
    }
}

/// The class and its parents below Model, nearest first: Model and its traits carry none of these attributes.
fn lineage<'c>(
    codebase: &'c CodebaseMetadata,
    class: &[u8],
) -> impl Iterator<Item = &'c ClassLikeMetadata> {
    std::iter::successors(codebase.get_class_like(class), |k| {
        codebase.get_class_like(k.direct_parent_class?.as_bytes())
    })
    .take_while(|k| !k.name.as_bytes().eq_ignore_ascii_case(MODEL))
}

/// The traits a class names itself, as `class_uses()` gives them: Mago's `used_traits` also holds its parents' traits
/// and its traits' traits. In name order.
fn own_traits<'c>(
    codebase: &'c CodebaseMetadata,
    k: &ClassLikeMetadata,
) -> Vec<&'c ClassLikeMetadata> {
    let used: Vec<&ClassLikeMetadata> = k
        .used_traits
        .iter()
        .filter_map(|t| codebase.get_class_like(t.as_bytes()))
        .collect();
    let parent = k
        .direct_parent_class
        .and_then(|p| codebase.get_class_like(p.as_bytes()));
    let mut own: Vec<&ClassLikeMetadata> = used
        .iter()
        .copied()
        .filter(|t| {
            !parent.is_some_and(|p| p.used_traits.contains(&t.name))
                && !used.iter().any(|other| other.used_traits.contains(&t.name))
        })
        .collect();
    own.sort_by(|a, b| a.name.as_bytes().cmp(b.name.as_bytes()));
    own
}

/// Whether the app's Laravel, by `Application::VERSION`, is at least `version`. An app whose version Pun can't read
/// is taken to be a recent one.
fn laravel_at_least(codebase: &CodebaseMetadata, version: &str) -> bool {
    codebase
        .get_class_constant(b"Illuminate\\Foundation\\Application", b"VERSION")
        .and_then(|c| c.inferred_type.as_ref())
        .and_then(|t| t.types.first()?.get_literal_string_value())
        .is_none_or(|installed| {
            crate::larastan::stubs::compare(&String::from_utf8_lossy(installed), version)
                != std::cmp::Ordering::Less
        })
}
