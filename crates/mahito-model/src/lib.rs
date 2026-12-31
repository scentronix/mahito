//! Mahito's documents.
//!
//! A [`doc::Document`] is the design as text: named parameters, components and a timeline of
//! features, each holding expressions and references and no geometry. A [`Model`] is a document
//! together with what it evaluates to.

#[cfg(test)]
mod curve_tests;
pub mod datum;
pub mod definition;
pub mod doc;
pub mod eval;
pub mod exchange;
pub mod faces;
pub mod files;
mod keep;
pub mod material;
pub mod place;
pub mod sketch;
pub mod thread;
pub mod units;

pub use definition::Definition;
pub use doc::Document;
pub use eval::{Body, Model, ModelError, Output};
pub use files::Files;
