//! Text, edits and undo, plus the display model and the traits that other
//! parts implement. This crate has no UI, file or parser dependencies.

#[cfg(feature = "contract")]
pub mod contract;
mod display;
mod document;
mod edit;
mod palette;
mod parser;
mod parts;
mod patch;
mod projection;
mod text;

pub use display::{
    Align, Block, BlockId, BlockKind, Callout, Change, Container, DisplayDocument, Marker, Object,
    Span, SpanKind, Style, Table,
};
pub use document::{Document, EditKind};
pub use edit::{Edit, Selection, Transaction};
pub use palette::{Color, Palette};
pub use parser::Parser;
pub use parts::{Exporter, Figure, FigureRenderer, Highlighter, Language, Svg, Token};
pub use projection::{Projection, Reveal, Run, RunKind};
pub use text::Text;
