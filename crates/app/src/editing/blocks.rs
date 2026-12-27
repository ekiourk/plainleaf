use std::ops::Range;

use plainleaf_core::{Callout, Document, Selection, Transaction};

use super::prefix::line_ending;

/// A block that can be inserted from a menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Snippet {
    Code,
    Mermaid,
    Math,
    Rule,
    Callout(Callout),
    /// `rows` excludes the header.
    Table {
        columns: usize,
        rows: usize,
    },
}

impl Snippet {
    /// The Markdown around `selected`, with `¦` where the caret goes.
    fn template(self, selected: &str) -> String {
        match self {
            Self::Code => format!("```\n{selected}¦\n```"),
            Self::Mermaid if selected.is_empty() => {
                "```mermaid\nflowchart LR\n  A[Start] --> B[End]¦\n```".into()
            }
            Self::Mermaid => format!("```mermaid\n{selected}¦\n```"),
            Self::Math => format!("$$\n{selected}¦\n$$"),
            Self::Rule => "---\n¦".into(),
            Self::Callout(kind) => {
                let name = callout_name(kind);
                format!("> [!{name}]\n> {}¦", selected.replace('\n', "\n> "))
            }
            Self::Table { columns, rows } => {
                let row = format!("|{}", "  |".repeat(columns));
                let header = row.replacen("| ", "| ¦", 1);
                let rule = format!("|{}", " --- |".repeat(columns));
                format!("{header}\n{rule}{}", format!("\n{row}").repeat(rows))
            }
        }
    }
}

pub fn callout_name(kind: Callout) -> &'static str {
    match kind {
        Callout::Note => "NOTE",
        Callout::Tip => "TIP",
        Callout::Important => "IMPORTANT",
        Callout::Warning => "WARNING",
        Callout::Caution => "CAUTION",
    }
}

/// Inserts a block with blank lines around it. It wraps the selection if the
/// block has room for text.
pub fn insert_block(document: &Document, snippet: &Snippet) -> Transaction {
    let text = document.text();
    let mut range = document.selection().range();
    let selected = text.slice(range.clone()).replace("\r\n", "\n");
    let (first, last) = (text.line_at(range.start), text.line_at(range.end));
    let is_text = |range: Range<usize>| !text.slice(range).trim().is_empty();
    if range.is_empty() && is_text(text.line_range(last)) {
        let end = text.line_range(last).end;
        range = end..end;
    }

    let before = if is_text(text.line_start(first)..range.start) {
        "\n\n"
    } else if first > 0 && is_text(text.line_range(first - 1)) {
        "\n"
    } else {
        ""
    };
    let after = if is_text(range.end..text.line_range(last).end) {
        "\n\n"
    } else if last + 1 < text.line_count() && is_text(text.line_range(last + 1)) {
        "\n"
    } else {
        ""
    };
    let ending = line_ending(text);
    let block = format!("{before}{}{after}", snippet.template(&selected)).replace('\n', ending);
    let caret = Selection::caret(range.start + block.find('¦').expect("templates mark the caret"));
    Transaction::replace(range, block.replacen('¦', "", 1)).select(caret)
}

/// The `/command` being typed at the start of the caret's line.
pub fn slash_query(document: &Document) -> Option<Range<usize>> {
    let caret = document.selection().head;
    let start = document.text().line_start(document.text().line_at(caret));
    let typed = document.text().slice(start..caret);
    let is_query = document.selection().is_empty()
        && typed.starts_with('/')
        && !typed.contains(char::is_whitespace);
    is_query.then_some(start..caret)
}
