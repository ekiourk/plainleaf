//! Editing commands. Each one looks at the document and plans a transaction.

mod blocks;
mod delete;
mod inline;
mod lines;
mod lists;
mod newline;
mod prefix;
mod table;

pub use blocks::{Snippet, insert_block, set_language, slash_query};
pub use delete::{delete_backward, delete_forward, delete_structure};
pub use inline::{link, toggle_wrap};
pub use lines::{set_heading, toggle_list, toggle_quote, type_text};
pub use lists::{indent, outdent, toggle_task};
pub use newline::newline;
pub use prefix::line_ending;
pub use table::format_table;

/// Which kind of view the user edits in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Source,
    Visual,
}
