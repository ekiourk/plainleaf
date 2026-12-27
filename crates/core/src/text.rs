use std::{ops::Range, sync::Arc};

use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};

/// UTF-8 text with a line index. Offsets are bytes. Clones are cheap
/// snapshots that later edits don't affect.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Text {
    content: Arc<String>,
    line_starts: Arc<Vec<usize>>,
}

impl Default for Text {
    fn default() -> Self {
        Self::new("")
    }
}

impl Text {
    pub fn new(content: impl Into<String>) -> Self {
        let content = content.into();
        let mut line_starts = vec![0];
        line_starts.extend(line_breaks(&content));
        Self { content: Arc::new(content), line_starts: Arc::new(line_starts) }
    }

    pub fn as_str(&self) -> &str {
        &self.content
    }

    pub fn len(&self) -> usize {
        self.content.len()
    }

    pub fn is_empty(&self) -> bool {
        self.content.is_empty()
    }

    pub fn slice(&self, range: Range<usize>) -> &str {
        &self.content[range]
    }

    pub fn replace(&mut self, range: Range<usize>, insert: &str) {
        Arc::make_mut(&mut self.content).replace_range(range.clone(), insert);
        let lines = Arc::make_mut(&mut self.line_starts);
        let first = lines.partition_point(|&start| start <= range.start);
        let last = lines.partition_point(|&start| start <= range.end);
        for start in &mut lines[last..] {
            *start = *start - range.len() + insert.len();
        }
        lines.splice(first..last, line_breaks(insert).map(|at| at + range.start));
    }

    pub fn line_count(&self) -> usize {
        self.line_starts.len()
    }

    pub fn line_at(&self, offset: usize) -> usize {
        self.line_starts.partition_point(|&start| start <= offset) - 1
    }

    pub fn line_start(&self, line: usize) -> usize {
        self.line_starts[line]
    }

    /// The line's bytes without its `\n` or `\r\n` ending.
    pub fn line_range(&self, line: usize) -> Range<usize> {
        let full = self.full_line_range(line);
        let content = &self.content[full.clone()];
        let content = content.strip_suffix('\n').unwrap_or(content);
        let content = content.strip_suffix('\r').unwrap_or(content);
        full.start..full.start + content.len()
    }

    /// The line's bytes including its ending.
    pub fn full_line_range(&self, line: usize) -> Range<usize> {
        let end = self.line_starts.get(line + 1).copied().unwrap_or(self.len());
        self.line_starts[line]..end
    }

    pub fn line(&self, line: usize) -> &str {
        &self.content[self.line_range(line)]
    }

    /// The nearest character boundary at or before `offset`.
    pub fn clip(&self, offset: usize) -> usize {
        self.content.floor_char_boundary(offset)
    }

    pub fn to_utf16(&self, offset: usize) -> usize {
        utf16_len(&self.content.as_bytes()[..offset])
    }

    pub fn from_utf16(&self, units: usize) -> usize {
        const CHUNK: usize = 4096;
        let bytes = self.content.as_bytes();
        let (mut at, mut seen) = (0, 0);
        while at + CHUNK < bytes.len() {
            let next = self.clip(at + CHUNK);
            let len = utf16_len(&bytes[at..next]);
            if seen + len > units {
                break;
            }
            seen += len;
            at = next;
        }
        for c in self.content[at..].chars() {
            seen += c.len_utf16();
            if seen > units {
                break;
            }
            at += c.len_utf8();
        }
        at
    }

    pub fn next_grapheme(&self, offset: usize) -> usize {
        GraphemeCursor::new(offset, self.len(), true)
            .next_boundary(&self.content, 0)
            .ok()
            .flatten()
            .unwrap_or(self.len())
    }

    pub fn prev_grapheme(&self, offset: usize) -> usize {
        GraphemeCursor::new(offset, self.len(), true)
            .prev_boundary(&self.content, 0)
            .ok()
            .flatten()
            .unwrap_or(0)
    }

    /// The end of the next word, skipping spaces and punctuation.
    pub fn next_word(&self, offset: usize) -> usize {
        self.content[offset..]
            .split_word_bound_indices()
            .find(|(_, part)| is_word(part))
            .map_or(self.len(), |(at, word)| offset + at + word.len())
    }

    /// The start of the previous word, skipping spaces and punctuation.
    pub fn prev_word(&self, offset: usize) -> usize {
        self.content[..offset]
            .split_word_bound_indices()
            .rev()
            .find(|(_, part)| is_word(part))
            .map_or(0, |(at, _)| at)
    }

    /// The word, space or punctuation around `offset`, within its line.
    pub fn word_at(&self, offset: usize) -> Range<usize> {
        let line = self.line_range(self.line_at(offset));
        self.content[line.clone()]
            .split_word_bound_indices()
            .map(|(at, part)| line.start + at..line.start + at + part.len())
            .find(|part| offset < part.end)
            .unwrap_or(line.end..line.end)
    }
}

fn is_word(part: &str) -> bool {
    part.chars().any(char::is_alphanumeric)
}

fn line_breaks(text: &str) -> impl Iterator<Item = usize> + '_ {
    text.match_indices('\n').map(|(at, _)| at + 1)
}

/// Every character starts with one non-continuation byte. Four-byte
/// characters need a second unit.
fn utf16_len(bytes: &[u8]) -> usize {
    bytes.iter().map(|&b| usize::from(b & 0xC0 != 0x80) + usize::from(b >= 0xF0)).sum()
}
