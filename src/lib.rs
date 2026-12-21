//! Rabbit's editor and document engines. No shell, web view or network services.
#![forbid(unsafe_code)]
pub mod assets;
pub mod buffer;
pub mod convert;
pub mod edit;
pub mod html_table;
pub mod media;
pub mod merge;
pub mod openui;
pub mod recovery;
mod resources;
pub use resources::documentation;
pub mod search;
pub mod storage;
pub mod syntax;
