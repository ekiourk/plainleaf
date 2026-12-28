use std::ops::Range;

use crate::Palette;

/// What a piece of code is, for coloring.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Token {
    Keyword,
    String,
    Number,
    Function,
    Type,
    Comment,
    Inserted,
    Deleted,
}

/// A programming language that can be chosen for a code block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Language {
    pub name: String,
    /// What a code block may call it. The first one is used for new choices.
    pub tags: Vec<String>,
}

/// Finds the tokens in code.
pub trait Highlighter: Send + Sync {
    /// Whether `language`, a name or file extension, is known.
    fn supports(&self, language: &str) -> bool;

    /// The languages to choose from, sorted by name.
    fn languages(&self) -> Vec<Language>;

    /// Tokens in order, without overlaps. Plain code is left out.
    fn highlight(&self, language: &str, code: &str) -> Vec<(Range<usize>, Token)>;
}

/// Source that is drawn as a picture.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Figure {
    Diagram { source: String },
    Math { tex: String, display: bool },
}

/// A picture with its size in pixels at a text size of 16.
#[derive(Clone, Debug, PartialEq)]
pub struct Svg {
    pub markup: String,
    pub width: f32,
    pub height: f32,
    /// How far the picture reaches below the text baseline.
    pub depth: f32,
}

/// Draws figures. Runs on a background thread and may be slow.
pub trait FigureRenderer: Send + Sync {
    fn render(&self, figure: &Figure, palette: &Palette) -> Result<Svg, String>;
}

/// Converts a document to a complete file in another format.
pub trait Exporter: Send + Sync {
    fn export(&self, title: &str, source: &str, palette: &Palette) -> String;
}
