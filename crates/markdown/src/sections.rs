//! Finds collapsible `<details>` sections in HTML blocks.

use std::ops::Range;

use crate::inlines::{tag, tag_name};

/// Tags that only group their content.
const WRAPPERS: [&str; 4] = ["p", "div", "center", "span"];
const INLINE: [&str; 17] = [
    "a", "b", "br", "code", "del", "em", "i", "img", "ins", "kbd", "mark", "s", "strong", "sub",
    "sup", "u", "small",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part {
    /// The start of a section. `summary` is the range of its text.
    Start {
        open: bool,
        summary: Option<Range<usize>>,
    },
    End,
    /// Text with tags that only style it.
    Text,
    Other,
}

/// Splits an HTML block into runs of whole lines, given as the number of lines
/// and what they are. `None` if it has no sections.
pub fn split(html: &str) -> Option<Vec<(usize, Part)>> {
    let lines: Vec<&str> = html.split_inclusive('\n').collect();
    let mut parts: Vec<(usize, Part)> = vec![];
    let (mut line, mut at, mut other) = (0, 0, 0..0);
    let mut found = false;
    while line < lines.len() {
        let Some((count, part)) = section_tag(&html[at..], &lines[line..]) else {
            line += 1;
            at += lines[line - 1].len();
            other.end = at;
            // This closes a section as well.
            if lines[line - 1].trim_end().to_ascii_lowercase().ends_with("</details>") {
                push_other(&mut parts, html, &mut other);
            }
            continue;
        };
        found = true;
        push_other(&mut parts, html, &mut other);
        line += count;
        at += lines[line - count..line].iter().map(|line| line.len()).sum::<usize>();
        other = at..at;
        parts.push((count, part));
    }
    push_other(&mut parts, html, &mut other);
    found.then_some(parts)
}

fn push_other(parts: &mut Vec<(usize, Part)>, html: &str, other: &mut Range<usize>) {
    let text = &html[other.clone()];
    if !text.is_empty() {
        let is_text = has_only(text, |name| WRAPPERS.contains(&name) || INLINE.contains(&name));
        let part = if is_text { Part::Text } else { Part::Other };
        parts.push((text.split_inclusive('\n').count(), part));
    }
    other.start = other.end;
}

/// A section's start or end on the first of `lines`, with the lines it takes.
fn section_tag(html: &str, lines: &[&str]) -> Option<(usize, Part)> {
    let opening = html.len() - html.trim_start().len();
    if let Some(tag) = tag(&html[opening..]).filter(|tag| tag_name(tag) == "details")
        && !tag.starts_with("</")
        && html[..opening].find('\n').is_none()
    {
        let open = tag[8..]
            .split([' ', '\t', '>', '=', '/'])
            .any(|word| word.eq_ignore_ascii_case("open"));
        let after = opening + tag.len();
        let summary = summary(html, after);
        let end = summary.as_ref().map_or(after, |(_, end)| *end);
        let mut count = html[..end].split_inclusive('\n').count();
        let line_end: usize = lines[..count].iter().map(|line| line.len()).sum();
        if !is_wrapping(&html[end..line_end]) {
            return None;
        }
        count += lines[count..].iter().take_while(|line| is_wrapping(line)).count();
        return Some((count, Part::Start { open, summary: summary.map(|(text, _)| text) }));
    }
    let wrappers = lines.iter().take_while(|line| is_wrapping(line)).count();
    let line = lines.get(wrappers)?.trim();
    let rest =
        &line[tag(line).filter(|tag| tag.starts_with("</") && tag_name(tag) == "details")?.len()..];
    is_wrapping(rest).then_some((wrappers + 1, Part::End))
}

/// The text of the summary that follows `at`, and where its closing tag ends.
fn summary(html: &str, at: usize) -> Option<(Range<usize>, usize)> {
    let start = html.len() - html[at..].trim_start().len();
    let opening = tag(&html[start..]).filter(|tag| tag_name(tag) == "summary")?;
    let text = start + opening.len();
    let close = text + html[text..].to_ascii_lowercase().find("</summary>")?;
    let content = &html[text..close];
    let first = text + content.len() - content.trim_start().len();
    Some((first..first + content.trim().len(), close + "</summary>".len()))
}

fn is_wrapping(html: &str) -> bool {
    has_only(html, |name| WRAPPERS.contains(&name)) && {
        let mut rest = html.trim_start();
        while let Some(tag) = tag(rest) {
            rest = rest[tag.len()..].trim_start();
        }
        rest.is_empty()
    }
}

/// Whether all tags pass, and nothing else looks like markup.
fn has_only(html: &str, allowed: impl Fn(&str) -> bool) -> bool {
    html.match_indices('<').all(|(at, _)| match tag(&html[at..]) {
        Some(tag) => allowed(&tag_name(tag)),
        None => {
            !html[at + 1..].starts_with(['!', '?', '/'])
                && !html[at + 1..].starts_with(|c: char| c.is_ascii_alphabetic())
        }
    })
}
