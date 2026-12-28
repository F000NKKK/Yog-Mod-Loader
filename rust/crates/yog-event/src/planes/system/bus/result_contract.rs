//! Offline metadata selected by the actual Rust import return type.

use std::marker::PhantomData;
use yog_data::Schema;

/// The two payload schemas of a std Result return, for offline import
/// inspection. Kept separate from Descriptor: Result's tagged transport
/// shape is Any and existing callers keep exactly that descriptor.
#[derive(Debug, Clone, PartialEq, Schema)]
pub struct ResultImportContract {
    /// The addressed export, also present in ImportContract.
    pub address: String,
    /// Success payload (including Optional and actual named definitions).
    pub success: yog_data::ShapeDoc,
    /// Business error payload, distinct from a missing transport reply.
    pub error: yog_data::ShapeDoc,
}

/// A type-only value used by the generated import module.
#[doc(hidden)]
pub struct ResultContractProbe<R>(PhantomData<fn() -> R>);

impl<R> Default for ResultContractProbe<R> {
    fn default() -> Self {
        Self(PhantomData)
    }
}

/// Generated imports select the exact Result implementation on the value,
/// or automatically borrow it to get the fallback for other return types.
/// This also handles Rust aliases without requiring Schema or static bounds
/// on generic arguments of an unrelated custom type.
#[doc(hidden)]
pub trait ResultContractDescription {
    fn describe(self, address: impl FnOnce() -> String) -> Option<ResultImportContract>;
}

impl<R> ResultContractDescription for &ResultContractProbe<R> {
    fn describe(self, _address: impl FnOnce() -> String) -> Option<ResultImportContract> {
        None
    }
}

impl<T: Schema, E: Schema> ResultContractDescription for ResultContractProbe<Result<T, E>> {
    fn describe(self, address: impl FnOnce() -> String) -> Option<ResultImportContract> {
        Some(ResultImportContract {
            address: address(),
            success: T::shape().describe(),
            error: E::shape().describe(),
        })
    }
}
