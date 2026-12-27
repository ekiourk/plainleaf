use std::ops::Range;

use crate::{Block, Object, SpanKind, Style};

/// Which hidden syntax to show. Offsets are relative to the block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reveal {
    Nothing,
    Touching(Range<usize>),
}

impl Reveal {
    fn touches(&self, element: &Range<usize>) -> bool {
        match self {
            Self::Nothing => false,
            Self::Touching(caret) => caret.start <= element.end && caret.end >= element.start,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunKind {
    Text,
    /// Markdown syntax that is currently revealed.
    Syntax,
    Object(Object),
}

/// A stretch of shown text with one look.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub range: Range<usize>,
    pub kind: RunKind,
    pub style: Style,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Segment {
    source: Range<usize>,
    shown: Range<usize>,
    kind: SegmentKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SegmentKind {
    Verbatim,
    Replaced,
    Break,
}

/// The text shown for a block, mapped to and from its source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Projection {
    pub text: String,
    pub runs: Vec<Run>,
    segments: Vec<Segment>,
    /// The source position to use when nothing is shown.
    empty_at: usize,
}

impl Projection {
    /// Projects a whole block. `source` is the block's own text.
    pub fn new(block: &Block, source: &str, reveal: &Reveal) -> Self {
        Self::part(block, source, 0..block.len, reveal)
    }

    /// Projects the spans inside `part`, such as one table cell.
    pub fn part(block: &Block, source: &str, part: Range<usize>, reveal: &Reveal) -> Self {
        let mut shown =
            Self { text: String::new(), runs: vec![], segments: vec![], empty_at: part.start };
        let first = block.spans.partition_point(|span| span.range.end <= part.start);
        for span in &block.spans[first..] {
            if span.range.start >= part.end {
                break;
            }
            let range = span.range.start.max(part.start)..span.range.end.min(part.end);
            let text = &source[range.clone()];
            match &span.kind {
                SpanKind::Text => shown.verbatim(range, text, RunKind::Text, &span.style),
                SpanKind::Prefix => shown.empty_at = range.end,
                SpanKind::Marker(element) if reveal.touches(element) => {
                    shown.verbatim(range, text, RunKind::Syntax, &span.style);
                }
                SpanKind::MarkerBreak(element) if reveal.touches(element) => {
                    shown.push(range, "\n", RunKind::Syntax, &span.style, SegmentKind::Break);
                }
                SpanKind::Marker(_) | SpanKind::MarkerBreak(_) | SpanKind::End => {}
                SpanKind::Space => {
                    if let Reveal::Touching(caret) = reveal
                        && range.contains(&(caret.end.saturating_sub(1)))
                    {
                        let end = caret.end;
                        let text = &source[range.start..end];
                        shown.verbatim(range.start..end, text, RunKind::Text, &span.style);
                    }
                }
                SpanKind::Replaced(_) | SpanKind::Object(_) if reveal.touches(&span.range) => {
                    shown.verbatim(range, text, RunKind::Syntax, &span.style);
                }
                SpanKind::Replaced(with) => {
                    shown.push(range, with, RunKind::Text, &span.style, SegmentKind::Replaced);
                }
                SpanKind::Object(object) => {
                    let kind = RunKind::Object(object.clone());
                    shown.push(range, "\u{FFFC}", kind, &span.style, SegmentKind::Replaced);
                }
                SpanKind::Break { hard } => {
                    let text = if *hard { "\n" } else { " " };
                    shown.push(range, text, RunKind::Text, &span.style, SegmentKind::Break);
                }
            }
        }
        shown
    }

    /// Shows a block as it is written, with its syntax marked.
    pub fn source(block: &Block, source: &str) -> Self {
        let mut shown = Self { text: String::new(), runs: vec![], segments: vec![], empty_at: 0 };
        for span in &block.spans {
            let text = &source[span.range.clone()];
            let range = span.range.clone();
            match &span.kind {
                SpanKind::End => {}
                SpanKind::Break { .. } | SpanKind::MarkerBreak(_) => {
                    shown.push(range, "\n", RunKind::Text, &span.style, SegmentKind::Break);
                }
                SpanKind::Text | SpanKind::Space => {
                    shown.verbatim(range, text, RunKind::Text, &span.style);
                }
                _ => shown.written(range, text, &span.style, block.len),
            }
        }
        shown
    }

    /// The shown position for a source offset. Hidden offsets map to the
    /// nearest shown position before them.
    pub fn from_source(&self, offset: usize) -> usize {
        let after = self.segments.partition_point(|segment| segment.source.end < offset);
        match self.segments.get(after) {
            Some(segment) if segment.source.start <= offset => match segment.kind {
                SegmentKind::Verbatim => segment.shown.start + offset - segment.source.start,
                _ if offset == segment.source.end => segment.shown.end,
                _ => segment.shown.start,
            },
            Some(segment) => segment.shown.start,
            None => self.text.len(),
        }
    }

    /// The source offset for a shown position. At a border this is the end of
    /// the text on the left, or the start of the line after a break.
    pub fn to_source(&self, offset: usize) -> usize {
        let index = self.segments.partition_point(|segment| segment.shown.end < offset);
        let Some(segment) = self.segments.get(index) else {
            return self.segments.last().map_or(self.empty_at, |last| last.source.end);
        };
        if segment.kind == SegmentKind::Break && offset == segment.shown.end {
            return self.segments.get(index + 1).map_or(segment.source.end, |s| s.source.start);
        }
        match segment.kind {
            SegmentKind::Verbatim => segment.source.start + offset - segment.shown.start,
            _ if offset == segment.shown.end => segment.source.end,
            _ => segment.source.start,
        }
    }

    /// Syntax that may span lines, as in a table.
    fn written(&mut self, range: Range<usize>, text: &str, style: &Style, block_len: usize) {
        let mut at = range.start;
        for line in text.split_inclusive('\n') {
            let content = match line.strip_suffix('\n') {
                Some(content) => content.strip_suffix('\r').unwrap_or(content).len(),
                None => line.len(),
            };
            self.verbatim(at..at + content, &line[..content], RunKind::Syntax, style);
            // A table's last line ending closes the block.
            if content < line.len() && at + line.len() < block_len {
                let ending = at + content..at + line.len();
                self.push(ending, "\n", RunKind::Text, style, SegmentKind::Break);
            }
            at += line.len();
        }
    }

    fn verbatim(&mut self, source: Range<usize>, text: &str, kind: RunKind, style: &Style) {
        self.push(source, text, kind, style, SegmentKind::Verbatim);
    }

    fn push(
        &mut self,
        source: Range<usize>,
        text: &str,
        kind: RunKind,
        style: &Style,
        segment: SegmentKind,
    ) {
        if text.is_empty() {
            return;
        }
        let start = self.text.len();
        self.text.push_str(text);
        let shown = start..self.text.len();
        match self.runs.last_mut() {
            Some(run) if run.kind == kind && run.style == *style && !is_object(&kind) => {
                run.range.end = shown.end;
            }
            _ => self.runs.push(Run { range: shown.clone(), kind, style: style.clone() }),
        }
        self.segments.push(Segment { source, shown, kind: segment });
    }
}

fn is_object(kind: &RunKind) -> bool {
    matches!(kind, RunKind::Object(_))
}
