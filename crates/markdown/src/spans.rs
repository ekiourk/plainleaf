use std::ops::Range;

use plainleaf_core::{Span, SpanKind, Style};

use crate::blocks::Level;

/// Collects the spans of one block in source order. Takes offsets into the
/// whole source and stores them relative to the block.
pub struct SpanWriter<'a> {
    pub source: &'a str,
    pub levels: &'a [Level],
    base: usize,
    pub at: usize,
    end: usize,
    pub spans: Vec<Span>,
}

impl<'a> SpanWriter<'a> {
    pub fn new(source: &'a str, levels: &'a [Level], block: Range<usize>) -> Self {
        Self { source, levels, base: block.start, at: block.start, end: block.end, spans: vec![] }
    }

    pub fn rest(&self) -> &'a str {
        &self.source[self.at..self.end]
    }

    /// Adds a span from the current position to `to`.
    pub fn push(&mut self, to: usize, kind: SpanKind, style: &Style) {
        let to = to.min(self.end);
        if to <= self.at || !self.source.is_char_boundary(to) {
            return;
        }
        let range = self.at - self.base..to - self.base;
        let kind = match kind {
            SpanKind::Marker(element) => SpanKind::Marker(self.relative(element)),
            SpanKind::MarkerBreak(element) => SpanKind::MarkerBreak(self.relative(element)),
            kind => kind,
        };
        self.at = to;
        self.spans.push(Span { range, kind, style: style.clone() });
    }

    fn relative(&self, range: Range<usize>) -> Range<usize> {
        range.start.saturating_sub(self.base)..range.end.min(self.end).saturating_sub(self.base)
    }

    fn plain(&mut self, to: usize, kind: SpanKind) {
        self.push(to, kind, &Style::default());
    }

    /// Everything up to `to` is structure.
    pub fn structure(&mut self, to: usize) {
        self.plain(to, SpanKind::Prefix);
    }

    /// Covers source that no node claims. Inside an element it is that
    /// element's syntax, otherwise it is structure or trailing space.
    pub fn fill(&mut self, to: usize, element: Option<&Range<usize>>) {
        let to = to.min(self.end);
        while self.at < to {
            if self.at_line_start() {
                let prefix = self.prefix_len(self.at);
                let line = &self.source[self.at + prefix..];
                let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
                self.structure((self.at + prefix + indent).min(to));
                if self.at >= to {
                    return;
                }
            }
            let part = &self.source[self.at..to];
            let stop = self.at + part.find(['\r', '\n']).unwrap_or(part.len());
            if let Some(element) = element {
                self.plain(stop, SpanKind::Marker(element.clone()));
            } else {
                let content = self.source[self.at..stop].trim_end_matches([' ', '\t']).len();
                self.structure(self.at + content);
                let ends_line = stop < to || self.source[stop..self.end].trim().is_empty();
                self.plain(stop, if ends_line { SpanKind::Space } else { SpanKind::Prefix });
            }
            if stop < to {
                let line_break = match element {
                    Some(element) => SpanKind::MarkerBreak(element.clone()),
                    None => SpanKind::Break { hard: false },
                };
                self.plain(stop + ending_len(&self.source[stop..]), line_break);
            }
        }
    }

    /// Shows `..to` as written, hiding the containers' prefix on later lines.
    pub fn verbatim(&mut self, to: usize, hard: bool, style: &Style) {
        let to = to.min(self.end);
        while self.at < to {
            let part = &self.source[self.at..to];
            let stop = self.at + line_len(part);
            self.push(stop, SpanKind::Text, style);
            if stop < to {
                self.push(stop + ending_len(&self.source[stop..]), SpanKind::Break { hard }, style);
                self.structure((self.at + self.prefix_len(self.at)).min(to));
            }
        }
    }

    /// Closes the block with whatever is left on its last line.
    pub fn finish(mut self) -> Vec<Span> {
        let ending = self.end - trailing_ending(self.rest());
        self.fill(ending, None);
        self.plain(self.end, SpanKind::End);
        // Long documents keep hundreds of thousands of spans.
        self.spans.shrink_to_fit();
        self.spans
    }

    /// The length of the containers' prefix on the line starting at `at`.
    pub fn prefix_len(&self, at: usize) -> usize {
        prefix_len(&self.source[at..self.end], self.levels)
    }

    fn at_line_start(&self) -> bool {
        self.at == 0 || self.source.as_bytes()[self.at - 1] == b'\n'
    }
}

/// The length of the first line in `text`, without its ending.
pub fn line_len(text: &str) -> usize {
    let line = text.find('\n').map_or(text, |at| &text[..=at]);
    line.len() - trailing_ending(line)
}

pub fn ending_len(text: &str) -> usize {
    if text.starts_with("\r\n") { 2 } else { 1 }
}

pub fn trailing_ending(text: &str) -> usize {
    match text {
        _ if text.ends_with("\r\n") => 2,
        _ if text.ends_with('\n') => 1,
        _ => 0,
    }
}

fn prefix_len(text: &str, levels: &[Level]) -> usize {
    let line = &text.as_bytes()[..line_len(text)];
    let mut at = 0;
    for level in levels {
        match level {
            Level::Quote => {
                let mark = at + spaces(&line[at..], 3);
                if line.get(mark) != Some(&b'>') {
                    break;
                }
                at = mark + 1;
                at += usize::from(matches!(line.get(at), Some(b' ' | b'\t')));
            }
            Level::Indent(width) => at += spaces(&line[at..], *width),
        }
    }
    at
}

/// The number of leading bytes that make up at most `width` columns of space.
pub fn spaces(line: &[u8], width: usize) -> usize {
    let mut column = 0;
    line.iter()
        .take_while(|&&byte| {
            let fits = column < width;
            column += match byte {
                b' ' => 1,
                b'\t' => 4 - column % 4,
                _ => return false,
            };
            fits
        })
        .count()
}
