//! The languages offered for a code block.

use plainleaf_core::Language;

/// Languages with a name or tag that starts with `query`. An exact tag comes
/// first, then names that start with it.
pub fn matching(languages: &[Language], query: &str) -> Vec<Language> {
    let query = query.trim().to_lowercase();
    let special = |name: &str, tag: &str| Language { name: name.into(), tags: vec![tag.into()] };
    let (plain, diagram) = (special("Plain text", ""), special("Mermaid diagram", "mermaid"));
    let all = [&plain].into_iter().chain(languages).chain([&diagram]);
    let mut found: Vec<_> =
        all.filter_map(|language| Some((rank(language, &query)?, language.clone()))).collect();
    // Languages of the same rank keep their order.
    found.sort_by_key(|(rank, _)| *rank);
    found.into_iter().map(|(_, language)| language).collect()
}

/// How well a language matches. Lower is better.
fn rank(language: &Language, query: &str) -> Option<u8> {
    if query.is_empty() {
        return Some(0);
    }
    let name = language.name.to_lowercase();
    let mut tags = language.tags.iter().map(|tag| tag.to_lowercase());
    if tags.clone().any(|tag| tag == query) {
        return Some(0);
    }
    if name.starts_with(query) {
        return Some(1);
    }
    let mut words = name.split(|c: char| !c.is_alphanumeric());
    let is_match =
        words.any(|word| word.starts_with(query)) || tags.any(|tag| tag.starts_with(query));
    is_match.then_some(2)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn language(name: &str, tags: &[&str]) -> Language {
        Language { name: name.into(), tags: tags.iter().map(|&tag| tag.into()).collect() }
    }

    fn found(query: &str) -> Vec<String> {
        let languages = [
            language("Apache Conf", &["htaccess"]),
            language("C", &["c", "h"]),
            language("C++", &["c++", "cpp"]),
            language("CSS", &["css"]),
            language("Objective-C", &["objective-c", "m"]),
        ];
        matching(&languages, query).into_iter().map(|language| language.name).collect()
    }

    #[test]
    fn an_empty_query_offers_everything_and_plain_text_first() {
        let all = found("");
        assert_eq!(all[..3], ["Plain text", "Apache Conf", "C"]);
        assert_eq!(all.len(), 7);
    }

    #[test]
    fn an_exact_tag_comes_first() {
        assert_eq!(found("h"), ["C", "Apache Conf"]);
        assert_eq!(found("CPP"), ["C++"]);
    }

    #[test]
    fn names_come_before_other_words_and_tags() {
        assert_eq!(found("c"), ["C", "C++", "CSS", "Apache Conf", "Objective-C"]);
    }

    #[test]
    fn diagrams_are_offered_too() {
        assert_eq!(found("mer"), ["Mermaid diagram"]);
    }
}
