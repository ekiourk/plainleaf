use plainleaf_core::{DisplayDocument, SpanKind, Text};

/// The line ending the document uses.
pub fn line_ending(text: &Text) -> &'static str {
    if text.line_count() > 1 && text.slice(text.full_line_range(0)).ends_with("\r\n") {
        "\r\n"
    } else {
        "\n"
    }
}

/// Where the content of the line at `offset` starts, after quote marks, list
/// markers and indentation.
pub fn content_start(text: &Text, view: &DisplayDocument, offset: usize) -> usize {
    let line = text.line_start(text.line_at(offset));
    let index = view.block_at(line);
    let base = view.range(index).start;
    let spans = &view.block(index).spans;
    let prefix = spans.iter().find(|span| base + span.range.start == line);
    match prefix {
        Some(span) if span.kind == SpanKind::Prefix => base + span.range.end,
        _ => line,
    }
}

/// The prefix that keeps later lines in the same containers.
pub fn continuation(prefix: &str) -> String {
    prefix.chars().map(|c| if matches!(c, '>' | '\t') { c } else { ' ' }).collect()
}

/// A line prefix that ends with a list marker.
#[derive(Debug, PartialEq, Eq)]
pub struct ItemPrefix<'a> {
    /// What comes before the marker.
    pub outer: &'a str,
    pub marker: &'a str,
    pub space: &'a str,
    pub task: bool,
}

impl<'a> ItemPrefix<'a> {
    pub fn parse(prefix: &'a str) -> Option<Self> {
        let trimmed = prefix.trim_end();
        let task = trimmed.ends_with(']')
            && trimmed.len() >= 3
            && trimmed.as_bytes()[trimmed.len() - 3] == b'[';
        let before_task = if task { &trimmed[..trimmed.len() - 3] } else { prefix };
        let before_space = before_task.trim_end();
        let start = before_space.rfind([' ', '\t', '>']).map_or(0, |at| at + 1);
        let marker = &before_space[start..];
        let is_marker = matches!(marker, "-" | "*" | "+") || number(marker).is_some();
        is_marker.then(|| Self {
            outer: &prefix[..start],
            marker,
            space: match &before_task[before_space.len()..] {
                "" => " ",
                space => space,
            },
            task,
        })
    }

    /// The width of the marker and the space after it.
    pub fn width(&self) -> usize {
        self.marker.len() + self.space.len()
    }

    /// The prefix for the item after this one.
    pub fn next(&self) -> String {
        let marker = match number(self.marker) {
            Some((value, delimiter)) => format!("{}{delimiter}", value + 1),
            None => self.marker.to_owned(),
        };
        let task = if self.task { "[ ] " } else { "" };
        format!("{}{marker}{}{task}", continuation(self.outer), self.space)
    }
}

fn number(marker: &str) -> Option<(usize, &str)> {
    let digits = marker.len() - marker.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let delimiter = &marker[digits..];
    let value = marker[..digits].parse().ok()?;
    matches!(delimiter, "." | ")").then_some((value, delimiter))
}
