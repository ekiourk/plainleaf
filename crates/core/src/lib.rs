//! Text, edits and undo, plus the display model and the traits that other
//! parts implement. This crate has no UI, file or parser dependencies.

#[cfg(feature = "contract")]
pub mod contract;
mod display;
mod document;
mod edit;
mod parser;
mod patch;
mod projection;
mod text;

pub use display::{
    Align, Block, BlockId, BlockKind, Callout, Change, Container, DisplayDocument, Marker, Object,
    Span, SpanKind, Style, Table,
};
pub use document::{Document, EditKind};
pub use edit::{Edit, Selection, Transaction};
pub use parser::Parser;
pub use projection::{Projection, Reveal, Run, RunKind};
pub use text::Text;
