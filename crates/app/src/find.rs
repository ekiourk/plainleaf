use std::ops::Range;

use plainleaf_core::{Edit, Transaction};
use regex::{Regex, RegexBuilder};

/// What to search for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Query {
    pub text: String,
    pub case_sensitive: bool,
    pub regex: bool,
}

impl Query {
    /// Every match in order. Fails if the pattern is invalid.
    pub fn matches(&self, text: &str) -> Result<Vec<Range<usize>>, regex::Error> {
        if self.text.is_empty() {
            return Ok(vec![]);
        }
        let matches = self.pattern()?;
        let matches = matches.find_iter(text).map(|found| found.range());
        Ok(matches.filter(|range| !range.is_empty()).collect())
    }

    /// The text that replaces the match at `range`. Patterns can refer to
    /// groups with `$1`.
    pub fn replacement(
        &self,
        text: &str,
        range: Range<usize>,
        with: &str,
    ) -> Result<String, regex::Error> {
        let mut replacement = String::new();
        match self.pattern()?.captures_at(text, range.start) {
            Some(captures) if self.regex => captures.expand(with, &mut replacement),
            _ => replacement.push_str(with),
        }
        Ok(replacement)
    }

    pub fn replace_all(&self, text: &str, with: &str) -> Result<Transaction, regex::Error> {
        let edits = self
            .matches(text)?
            .into_iter()
            .map(|range| Ok(Edit::new(range.clone(), self.replacement(text, range, with)?)));
        Ok(Transaction::new(edits.collect::<Result<_, regex::Error>>()?))
    }

    fn pattern(&self) -> Result<Regex, regex::Error> {
        let pattern = if self.regex { self.text.clone() } else { regex::escape(&self.text) };
        RegexBuilder::new(&pattern).case_insensitive(!self.case_sensitive).multi_line(true).build()
    }
}
