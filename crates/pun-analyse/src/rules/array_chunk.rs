use std::sync::Arc;

use mago_analyzer::plugin::context::{InvocationInfo, ProviderContext};
use mago_analyzer::plugin::provider::function::{FunctionReturnTypeProvider, FunctionTarget};
use mago_analyzer::plugin::provider::{Provider, ProviderMeta};
use mago_codex::ttype::atomic::TAtomic;
use mago_codex::ttype::atomic::array::TArray;
use mago_codex::ttype::atomic::array::keyed::TKeyedArray;
use mago_codex::ttype::atomic::array::list::TList;
use mago_codex::ttype::get_non_negative_int;
use mago_codex::ttype::union::TUnion;

static META: ProviderMeta = ProviderMeta::new(
    "pun-array-chunk",
    "pun",
    "PHPStan's array_chunk() return type",
);

/// ArrayChunkFunctionReturnTypeExtension for an array of unknown size (ArrayTypeTrait::chunkArray): each chunk is
/// a `non-empty-list` of the values, or with `preserve_keys: true` the array itself made non-empty (a list becomes
/// `non-empty-array<int<0, max>, V>`), and the result
/// is a list of chunks that is non-empty when the array is. A constant array, which PHPStan chunks offset by
/// offset, keeps the stub's type.
pub(super) struct ArrayChunk;

impl Provider for ArrayChunk {
    fn meta() -> &'static ProviderMeta {
        &META
    }
}

impl FunctionReturnTypeProvider for ArrayChunk {
    fn targets() -> FunctionTarget {
        FunctionTarget::Exact(b"array_chunk")
    }

    fn get_return_type(
        &self,
        context: &ProviderContext<'_, '_, '_>,
        invocation: &InvocationInfo<'_, '_, '_>,
    ) -> Option<TUnion> {
        let array = context.get_expression_type(invocation.get_argument(0, &[b"array"])?)?;
        invocation.get_argument(1, &[b"length"])?;
        let preserve_keys = match invocation.get_argument(2, &[b"preserve_keys"]) {
            None => false,
            Some(argument) => context.get_expression_type(argument)?.is_true(),
        };
        let chunks = array
            .types
            .iter()
            .map(|atomic| chunked(atomic, preserve_keys))
            .collect::<Option<Vec<_>>>()?;
        if chunks.is_empty() {
            return None;
        }
        Some(TUnion::from_vec(chunks))
    }
}

/// The chunks of one array of unknown size, or `None` for anything else.
fn chunked(atomic: &TAtomic, preserve_keys: bool) -> Option<TAtomic> {
    let TAtomic::Array(array) = atomic else {
        return None;
    };
    let (chunk, non_empty) = match array {
        TArray::List(list) if list.known_elements.is_none() => {
            let chunk = if preserve_keys {
                TArray::Keyed(
                    TKeyedArray::new_with_parameters(
                        Arc::new(get_non_negative_int()),
                        list.element_type.clone(),
                    )
                    .with_non_empty(true),
                )
            } else {
                TArray::List(TList::new_non_empty(list.element_type.clone()))
            };
            (chunk, list.non_empty)
        }
        TArray::Keyed(keyed) if keyed.known_items.is_none() => {
            let (_, value) = keyed.parameters.as_ref()?;
            let chunk = if preserve_keys {
                TArray::Keyed(keyed.clone().with_non_empty(true))
            } else {
                TArray::List(TList::new_non_empty(value.clone()))
            };
            (chunk, keyed.non_empty)
        }
        _ => return None,
    };
    let chunk = Arc::new(TUnion::from_atomic(TAtomic::Array(chunk)));
    let chunks = if non_empty {
        TList::new_non_empty(chunk)
    } else {
        TList::new(chunk)
    };
    Some(TAtomic::Array(TArray::List(chunks)))
}
