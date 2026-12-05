//! The document model: what a document holds, independent of any file format.
//!
//! No stable API; `twip::api` is the contract. The model names no other engine module and no dependency but serde
//! (`tests::boundaries`), so nothing in it can read or write a package.

#![warn(missing_docs)]
#![forbid(unsafe_code)]

pub mod anchor;
pub mod authored;
mod blank;
pub mod content;
pub mod definitions;
pub mod fonts;
pub mod foreign;
pub mod format;
pub mod forms;
pub mod glossary;
pub mod graphic;
pub mod ident;
pub mod line;
pub mod model;
pub mod numbers;
pub mod origin;
pub mod paragraph;
pub mod policy;
pub mod position;
pub mod properties;
pub mod resource;
pub mod review;
pub mod section;
