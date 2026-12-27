use plainleaf_app::editing::Snippet;
use plainleaf_core::Callout;

use crate::keys::Format;

/// The blocks offered after typing `/`.
const ITEMS: [(&str, Format); 15] = [
    ("Heading 1", Format::Heading(1)),
    ("Heading 2", Format::Heading(2)),
    ("Heading 3", Format::Heading(3)),
    ("Bullet list", Format::BulletList),
    ("Numbered list", Format::NumberedList),
    ("Task list", Format::TaskList),
    ("Quote", Format::Quote),
    ("Code block", Format::Insert(Snippet::Code)),
    ("Table", Format::Insert(Snippet::Table { columns: 3, rows: 2 })),
    ("Diagram", Format::Insert(Snippet::Mermaid)),
    ("Math", Format::Insert(Snippet::Math)),
    ("Divider", Format::Insert(Snippet::Rule)),
    ("Note", Format::Insert(Snippet::Callout(Callout::Note))),
    ("Tip", Format::Insert(Snippet::Callout(Callout::Tip))),
    ("Warning", Format::Insert(Snippet::Callout(Callout::Warning))),
];

/// Items with a word that starts with `query`, ignoring case and spaces.
pub fn matching(query: &str) -> Vec<(&'static str, Format)> {
    let query = query.to_lowercase();
    let is_match = |name: &str| {
        let name = name.to_lowercase();
        name.replace(' ', "").starts_with(&query)
            || name.split(' ').any(|word| word.starts_with(&query))
    };
    ITEMS.into_iter().filter(|(name, _)| is_match(name)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(query: &str) -> Vec<&'static str> {
        matching(query).into_iter().map(|(name, _)| name).collect()
    }

    #[test]
    fn an_empty_query_offers_everything() {
        assert_eq!(names("").len(), ITEMS.len());
    }

    #[test]
    fn any_word_of_a_name_matches() {
        assert_eq!(names("LIST"), ["Bullet list", "Numbered list", "Task list"]);
    }

    #[test]
    fn spaces_in_a_name_can_be_left_out() {
        assert_eq!(names("heading2"), ["Heading 2"]);
    }
}
