use plainleaf_app::outline::{Heading, outline};
use plainleaf_core::{Parser, Text};
use plainleaf_markdown::MarkdownParser;

fn headings(source: &str) -> Vec<Heading> {
    let text = Text::new(source);
    outline(&MarkdownParser::default().update(&text, &[]).blocks, &text)
}

fn anchors(source: &str) -> Vec<String> {
    headings(source).into_iter().map(|heading| heading.anchor).collect()
}

#[test]
fn headings_are_listed_with_their_level_and_place() {
    let expected = [
        Heading { level: 1, title: "One".into(), anchor: "one".into(), offset: 0 },
        Heading { level: 3, title: "Two bold".into(), anchor: "two-bold".into(), offset: 12 },
    ];
    assert_eq!(headings("# One\n\ntext\n### Two **bold**\n"), expected);
}

#[test]
fn a_document_without_headings_has_no_outline() {
    assert!(headings("text\n\n```\n# code\n```").is_empty());
}

#[test]
fn anchors_drop_punctuation_and_keep_letters_of_any_script() {
    assert_eq!(anchors("# What's new? Ωmega_1-a"), ["whats-new-ωmega_1-a"]);
}

#[test]
fn repeated_anchors_are_numbered() {
    assert_eq!(anchors("# A\n# A\n# A"), ["a", "a-1", "a-2"]);
}
