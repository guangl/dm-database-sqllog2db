//! Compile metadata and transaction filters independently of the input source.

mod matcher;
mod processor;
mod serde_helpers;
pub(crate) mod transaction;
pub mod types;

#[cfg(test)]
#[path = "../../../../tests/unit/domain/pipeline/filters/mod.rs"]
mod tests;

pub(crate) use processor::FilterProcessor;

pub use types::FiltersFeature;
