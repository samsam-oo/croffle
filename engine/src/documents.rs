//! What bots know: their documents, profiles and skills. [`base`] has the
//! requests; [`idle`] keeps MEMORY and skills up on its own.

mod base;
pub(crate) mod embeddings;
pub mod idle;
pub(crate) mod import;
pub(crate) mod notes;
pub(crate) mod profile;
pub(crate) mod search;
pub(crate) mod skills;
mod store;

pub use base::*;
