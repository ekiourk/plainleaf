//! Text, edits and undo, plus the display model and the traits that other
//! parts implement. This crate has no UI, file or parser dependencies.

mod document;
mod edit;
mod text;

pub use document::{Document, EditKind};
pub use edit::{Edit, Selection, Transaction};
pub use text::Text;
