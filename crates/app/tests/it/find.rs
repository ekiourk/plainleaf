use plainleaf_app::find::Query;
use plainleaf_core::{Document, EditKind};

fn query(text: &str) -> Query {
    Query { text: text.into(), ..Query::default() }
}

#[test]
fn search_ignores_case_by_default() {
    assert_eq!(query("ab").matches("Ab aB x").unwrap(), [0..2, 3..5]);
}

#[test]
fn case_sensitive_search_is_exact() {
    let query = Query { case_sensitive: true, ..query("ab") };
    assert_eq!(query.matches("Ab ab").unwrap(), [3..5]);
}

#[test]
fn plain_search_treats_symbols_literally() {
    assert_eq!(query("a.b").matches("axb a.b").unwrap(), [4..7]);
}

#[test]
fn an_empty_query_matches_nothing() {
    assert!(query("").matches("abc").unwrap().is_empty());
}

#[test]
fn an_invalid_pattern_is_an_error() {
    let query = Query { regex: true, ..query("(") };
    assert!(query.matches("(").is_err());
}

#[test]
fn patterns_match_line_starts_and_skip_empty_matches() {
    let query = Query { regex: true, ..query("^#*") };
    assert_eq!(query.matches("# a\nb\n## c").unwrap(), [0..1, 6..8]);
}

#[test]
fn replacing_all_is_one_undo_step() {
    let mut document = Document::new("a b a");
    let change = query("a").replace_all(document.text().as_str(), "xy").unwrap();
    document.apply(change, EditKind::Command);
    assert_eq!(document.text().as_str(), "xy b xy");
    document.undo();
    assert_eq!(document.text().as_str(), "a b a");
}

#[test]
fn pattern_replacements_can_use_groups() {
    let query = Query { regex: true, ..query(r"(\w)-(\w)") };
    assert_eq!(query.replacement("a-b c-d", 0..3, "$2$1").unwrap(), "ba");
}

#[test]
fn plain_replacements_keep_dollar_signs() {
    assert_eq!(query("a").replacement("a", 0..1, "$1").unwrap(), "$1");
}
