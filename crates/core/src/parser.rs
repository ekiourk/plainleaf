use crate::{Change, Edit, Text};

/// Turns text into display blocks.
///
/// The parser remembers the blocks it returned last. `edits` lead from the
/// previous text to `text`, so an incremental parser can use them; others may
/// ignore them. The blocks must always cover the whole text.
pub trait Parser: Send {
    fn update(&mut self, text: &Text, edits: &[Edit]) -> Change;
}
