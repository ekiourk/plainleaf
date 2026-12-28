use std::{collections::HashSet, ops::Range, sync::LazyLock};

use plainleaf_core::{Highlighter, Language, Token};
use syntect::{
    parsing::{ParseState, Scope, ScopeStack, SyntaxReference, SyntaxSet},
    util::LinesWithEndings,
};

/// Lines longer than this, usually minified code, are left plain.
const LONGEST_LINE: usize = 5_000;

static SYNTAXES: LazyLock<SyntaxSet> = LazyLock::new(two_face::syntax::extra_newlines);

static LANGUAGES: LazyLock<Vec<Language>> = LazyLock::new(|| {
    let mut seen = HashSet::new();
    let mut languages: Vec<_> = SYNTAXES
        .syntaxes()
        .iter()
        .filter(|syntax| !syntax.hidden && syntax.name != "Plain Text")
        .filter_map(|syntax| {
            // Names such as “Bourne Again Shell (bash)” can't be a tag.
            let tags =
                [syntax.name.to_lowercase()].into_iter().chain(syntax.file_extensions.clone());
            let is_tag = |tag: &String| {
                !tag.contains(|c: char| c.is_whitespace() || c == '`') && find(tag).is_some()
            };
            let tags: Vec<_> = tags.filter(is_tag).collect();
            (!tags.is_empty()).then(|| Language { name: syntax.name.clone(), tags })
        })
        .collect();
    languages.sort_by_key(|language| language.name.to_lowercase());
    languages.retain(|language| seen.insert(language.tags[0].clone()));
    languages
});

/// The more specific scope comes first where two could match.
static SCOPES: LazyLock<Vec<(Scope, Option<Token>)>> = LazyLock::new(|| {
    [
        ("comment", Some(Token::Comment)),
        ("constant.character.escape", Some(Token::Number)),
        ("string", Some(Token::String)),
        ("constant", Some(Token::Number)),
        ("entity.name.function", Some(Token::Function)),
        ("support.function", Some(Token::Function)),
        ("variable.function", Some(Token::Function)),
        ("entity.other.attribute-name", Some(Token::Function)),
        ("entity.name.tag", Some(Token::Keyword)),
        ("entity.name", Some(Token::Type)),
        ("support.type", Some(Token::Type)),
        ("support.class", Some(Token::Type)),
        ("storage", Some(Token::Keyword)),
        ("keyword.operator.word", Some(Token::Keyword)),
        ("keyword.operator", None),
        ("keyword", Some(Token::Keyword)),
        ("markup.inserted", Some(Token::Inserted)),
        ("markup.deleted", Some(Token::Deleted)),
    ]
    .into_iter()
    .map(|(scope, token)| (Scope::new(scope).expect("scope names are valid"), token))
    .collect()
});

/// Highlights code with Sublime Text grammars.
pub struct SyntectHighlighter;

impl Highlighter for SyntectHighlighter {
    fn supports(&self, language: &str) -> bool {
        find(language).is_some()
    }

    fn languages(&self) -> Vec<Language> {
        LANGUAGES.clone()
    }

    fn highlight(&self, language: &str, code: &str) -> Vec<(Range<usize>, Token)> {
        let Some(syntax) = find(language) else { return vec![] };
        let mut state = ParseState::new(syntax);
        let mut scopes = ScopeStack::new();
        let mut tokens: Vec<(Range<usize>, Token)> = vec![];
        let mut start = 0;
        for line in LinesWithEndings::from(code) {
            let end = start + line.len();
            if line.len() <= LONGEST_LINE {
                let Ok(parsed) = state.parse_line(line, &SYNTAXES) else { return tokens };
                let content = line.trim_end_matches(['\r', '\n']).len();
                let mut at = 0;
                for (next, change) in parsed {
                    add(&mut tokens, start + at..start + next.min(content), &scopes);
                    if scopes.apply(&change).is_err() {
                        return tokens;
                    }
                    at = next;
                }
                add(&mut tokens, start + at..start + content, &scopes);
            }
            start = end;
        }
        tokens
    }
}

fn find(language: &str) -> Option<&'static SyntaxReference> {
    let name = match language.to_ascii_lowercase().as_str() {
        "" => return None,
        "shell" | "console" => "sh".to_owned(),
        "jsonc" | "json5" => "json".to_owned(),
        "csharp" => "cs".to_owned(),
        "golang" => "go".to_owned(),
        name => name.to_owned(),
    };
    SYNTAXES.find_syntax_by_token(&name)
}

fn add(tokens: &mut Vec<(Range<usize>, Token)>, range: Range<usize>, scopes: &ScopeStack) {
    let token = scopes.as_slice().iter().rev().find_map(|&scope| {
        SCOPES.iter().find(|(prefix, _)| prefix.is_prefix_of(scope)).map(|(_, token)| *token)
    });
    let Some(token) = token.flatten().filter(|_| !range.is_empty()) else { return };
    match tokens.last_mut() {
        Some((last, same)) if last.end == range.start && *same == token => last.end = range.end,
        _ => tokens.push((range, token)),
    }
}
