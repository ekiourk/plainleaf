use std::{borrow::Cow, ops::Range, sync::Arc};

use comrak::{
    Arena, Node,
    nodes::{AlertType, ListType, NodeValue, Sourcepos, TableAlignment},
    parse_document,
};
use plainleaf_core::{
    Align, Block, BlockKind, Callout, Container, Marker, SpanKind, Style, Table, Text,
};

use crate::{
    inlines::Inlines,
    options::options,
    sections::{self, Part},
    spans::{SpanWriter, line_len, spaces, trailing_ending},
};

/// How a container prefixes the lines inside it.
#[derive(Clone, Copy, Debug)]
pub enum Level {
    Quote,
    Indent(usize),
}

pub fn parse(text: &Text) -> Vec<Arc<Block>> {
    let source = normalized(text.as_str());
    let mut options = options();
    options.parse.leave_footnote_definitions = true;
    options.parse.leave_link_reference_definitions = true;
    options.parse.escaped_char_spans = true;
    let arena = Arena::new();
    let root = parse_document(&arena, &source, &options);
    let mut builder = Builder {
        text,
        source: &source,
        line: 0,
        top: 0,
        containers: vec![],
        levels: vec![],
        starts: vec![],
        blocks: vec![],
    };
    for child in root.children() {
        let first = builder.lines(child.data().sourcepos).start;
        builder.blanks(first);
        builder.top = builder.line;
        builder.visit(child);
    }
    builder.blanks(text.line_count());
    builder.blocks
}

/// Replaces characters that `comrak` counts differently, keeping the length.
fn normalized(source: &str) -> Cow<'_, str> {
    let bytes = source.as_bytes();
    let lone_return =
        |at: usize| bytes[at] == b'\r' && bytes.get(at + 1).is_none_or(|&next| next != b'\n');
    let has_mark = source.starts_with('\u{FEFF}');
    let odd: Vec<usize> =
        (0..bytes.len()).filter(|&at| bytes[at] == 0 || lone_return(at)).collect();
    if odd.is_empty() && !has_mark {
        return Cow::Borrowed(source);
    }
    let mut source = source.to_owned();
    for at in odd {
        source.replace_range(at..=at, " ");
    }
    if has_mark {
        source.replace_range(0..3, "   ");
    }
    Cow::Owned(source)
}

struct Builder<'a> {
    text: &'a Text,
    source: &'a str,
    /// The next line that no block covers yet.
    line: usize,
    /// The first line of the current top-level construct.
    top: usize,
    containers: Vec<Container>,
    levels: Vec<Level>,
    /// The first line of each container.
    starts: Vec<usize>,
    blocks: Vec<Arc<Block>>,
}

impl<'a> Builder<'a> {
    fn visit(&mut self, node: Node<'a>) {
        let data = node.data();
        let lines = self.lines(data.sourcepos);
        let container = match &data.value {
            NodeValue::BlockQuote => (Container::Quote, Level::Quote),
            NodeValue::Alert(alert) => {
                (Container::Callout(callout(alert.alert_type)), Level::Quote)
            }
            NodeValue::FootnoteDefinition(definition) => (
                Container::Footnote { label: definition.name.clone(), first: false },
                Level::Indent(4),
            ),
            NodeValue::List(_) => {
                for item in node.children() {
                    self.blanks(self.lines(item.data().sourcepos).start);
                    self.visit(item);
                }
                return self.blanks(lines.end);
            }
            NodeValue::Item(_) | NodeValue::TaskItem(_) => {
                let (marker, width) = self.item(node);
                (Container::Item { marker, first: false }, Level::Indent(width))
            }
            _ => {
                let range = self.range(data.sourcepos);
                let value = data.value.clone();
                drop(data);
                return self.leaf(node, &value, range, lines);
            }
        };
        let is_alert = matches!(data.value, NodeValue::Alert(_));
        drop(data);
        self.containers.push(container.0);
        self.levels.push(container.1);
        self.starts.push(lines.start);
        if is_alert && self.line == lines.start {
            self.callout_title();
        }
        for child in node.children() {
            self.blanks(self.lines(child.data().sourcepos).start);
            self.visit(child);
        }
        self.blanks(lines.end);
        self.containers.pop();
        self.levels.pop();
        self.starts.pop();
    }

    fn item(&self, node: Node<'a>) -> (Marker, usize) {
        let list = node.parent().expect("items have a list");
        let list = list.data();
        let NodeValue::List(list) = &list.value else { return (Marker::Bullet, 2) };
        let width = list.marker_offset + list.padding;
        let marker = match &node.data().value {
            NodeValue::TaskItem(task) => Marker::Task {
                checked: task.symbol.is_some(),
                at: self.range(task.symbol_sourcepos).start,
            },
            _ if list.list_type == ListType::Ordered => {
                Marker::Number(list.start + node.preceding_siblings().count() - 1)
            }
            _ => Marker::Bullet,
        };
        (marker, width)
    }

    fn leaf(
        &mut self,
        node: Node<'a>,
        value: &NodeValue,
        range: Range<usize>,
        lines: Range<usize>,
    ) {
        if lines.end <= self.line {
            return;
        }
        if let NodeValue::HtmlBlock(html) = value
            // Lower types are comments, scripts and the like.
            && html.block_type >= 6
            && self.sections(range.start, lines.end)
        {
            return;
        }
        let block = self.text.line_start(self.line)..self.text.full_line_range(lines.end - 1).end;
        let range =
            range.start.clamp(block.start, block.end)..range.end.clamp(block.start, block.end);
        let levels = self.levels.clone();
        let mut spans = SpanWriter::new(self.source, &levels, block.clone());
        let relative = |range: Range<usize>| range.start - block.start..range.end - block.start;
        let kind = match value {
            NodeValue::Heading(heading) => {
                spans.structure(range.start);
                let line_end = block.end - trailing_ending(&self.source[block.clone()]);
                let element = range.start..line_end;
                Inlines::new(&mut spans, |pos| self.range(pos)).children(node, &element, true);
                BlockKind::Heading(heading.level)
            }
            NodeValue::CodeBlock(code) if code.fenced => {
                let body = fenced(&mut spans, range, code.closed, code.fence_offset, lines.len());
                let language = code.info.split([' ', ',', '{']).next().unwrap_or("").to_owned();
                BlockKind::Code { language, body: relative(body) }
            }
            NodeValue::CodeBlock(_) => {
                let body = indented(&mut spans, range.start);
                BlockKind::Code { language: String::new(), body: relative(body) }
            }
            NodeValue::MathBlock(math) => {
                let body = fenced(&mut spans, range, math.closed, math.fence_offset, lines.len());
                BlockKind::Math { body: relative(body) }
            }
            NodeValue::FrontMatter(_) => {
                fenced(&mut spans, range, true, 0, lines.len());
                BlockKind::FrontMatter
            }
            NodeValue::Table(table) => {
                let alignments = table.alignments.iter().map(align).collect();
                let rows = self.table(node, &mut spans, block.clone());
                BlockKind::Table(Table { alignments, rows })
            }
            NodeValue::ThematicBreak(_) => {
                spans.structure(range.start);
                spans.push(range.end, SpanKind::Marker(range.clone()), &Style::default());
                BlockKind::Rule
            }
            NodeValue::HtmlBlock(_) | NodeValue::LinkReferenceDefinition(_) => {
                spans.structure(range.start);
                let end = block.end - trailing_ending(&self.source[block.clone()]);
                spans.verbatim(end, true, &Style::default());
                match value {
                    NodeValue::HtmlBlock(_) => BlockKind::Html,
                    _ => BlockKind::Definition,
                }
            }
            _ => {
                spans.structure(range.start);
                Inlines::new(&mut spans, |pos| self.range(pos)).children(node, &range, false);
                BlockKind::Paragraph
            }
        };
        let spans = spans.finish();
        self.emit(kind, spans, block, lines.end);
    }

    /// Emits the parts of an HTML block with collapsible sections. Returns
    /// whether it has any.
    fn sections(&mut self, start: usize, end_line: usize) -> bool {
        let end = self.text.full_line_range(end_line - 1).end;
        let Some(parts) = sections::split(&self.source[start.min(end)..end]) else { return false };
        for (count, part) in parts {
            let first = self.text.line_start(self.line);
            let block = first..self.text.full_line_range(self.line + count - 1).end;
            let content_end = block.end - trailing_ending(&self.source[block.clone()]);
            let levels = self.levels.clone();
            let mut spans = SpanWriter::new(self.source, &levels, block.clone());
            // The first line may start with a list marker.
            let start = start.max(first);
            spans.structure(start);
            let element = start..content_end;
            let plain = Style::default();
            let kind = match part {
                Part::Start { open, summary } => {
                    if let Some(text) = summary {
                        spans.fill(start + text.start, Some(&element));
                        let end = start + text.end;
                        Inlines::new(&mut spans, |pos| self.range(pos)).markup(end, Some(&element));
                    }
                    spans.fill(content_end, Some(&element));
                    BlockKind::SectionStart { open }
                }
                Part::End => {
                    spans.fill(content_end, Some(&element));
                    BlockKind::SectionEnd
                }
                Part::Text => {
                    spans.structure(first + spans.prefix_len(first));
                    Inlines::new(&mut spans, |pos| self.range(pos)).markup(content_end, None);
                    BlockKind::Paragraph
                }
                Part::Other => {
                    spans.structure(first + spans.prefix_len(first));
                    spans.verbatim(content_end, true, &plain);
                    BlockKind::Html
                }
            };
            let spans = spans.finish();
            self.emit(kind, spans, block, self.line + count);
        }
        true
    }

    /// Emits each cell's content and treats everything between as structure.
    fn table(
        &self,
        node: Node<'a>,
        spans: &mut SpanWriter<'_>,
        block: Range<usize>,
    ) -> Vec<Vec<Range<usize>>> {
        let mut rows = vec![];
        for row in node.children() {
            let mut cells = vec![];
            for cell in row.children() {
                let raw = self.range(cell.data().sourcepos);
                let raw = raw.start.clamp(spans.at, block.end)..raw.end.clamp(spans.at, block.end);
                let source = &self.source[raw.clone()];
                let content = source.trim();
                let start = raw.start + (source.len() - source.trim_start().len());
                if content.is_empty() {
                    // Leave one space on each side of where the caret goes.
                    let start = raw.start + source.len().min(1);
                    spans.structure(start);
                    cells.push(start - block.start..start - block.start);
                    continue;
                }
                spans.structure(start);
                let range = start..start + content.len();
                Inlines::new(spans, |pos| self.range(pos)).children(cell, &range, false);
                spans.fill(range.end, None);
                let space = raw.end.saturating_sub(1).max(range.end);
                spans.push(space, SpanKind::Space, &Style::default());
                cells.push(start - block.start..spans.at - block.start);
            }
            // Cells beyond the last column show while the last one is edited.
            let line = &self.source[spans.at..spans.at + line_len(spans.rest())];
            let extra = line.trim_end_matches([' ', '\t', '|']).len();
            if let Some(cell) = cells.last_mut().filter(|_| extra > 0) {
                let end = spans.at + extra;
                spans.push(end, SpanKind::Marker(block.start + cell.start..end), &Style::default());
                cell.end = end - block.start;
            }
            rows.push(cells);
        }
        spans.structure(block.end);
        rows
    }

    fn callout_title(&mut self) {
        let block = self.text.full_line_range(self.line);
        let levels = self.levels.clone();
        let mut spans = SpanWriter::new(self.source, &levels, block.clone());
        let end = block.start + line_len(&self.source[block.clone()]);
        let line = &self.source[block.start..end];
        let mark = line.find("[!").unwrap_or(0);
        let close = line[mark..].find(']').map_or(line.len(), |at| mark + at + 1);
        spans.structure(block.start + mark);
        spans.push(
            block.start + close,
            SpanKind::Marker(block.start + mark..end),
            &Style::default(),
        );
        let title = &line[close..];
        let title_end = close + title.trim_end().len();
        let title_start = close + (title.len() - title.trim_start().len());
        if title_start < title_end {
            spans.structure(block.start + title_start);
            spans.push(block.start + title_end, SpanKind::Text, &Style::default());
        }
        let spans = spans.finish();
        self.emit(BlockKind::CalloutTitle, spans, block, self.line + 1);
    }

    /// Emits the lines before `end` that no node covers, one block each.
    fn blanks(&mut self, end: usize) {
        while self.line < end.min(self.text.line_count()) {
            if self.levels.is_empty() {
                self.top = self.line;
            }
            let block = self.text.full_line_range(self.line);
            let levels = self.levels.clone();
            let mut spans = SpanWriter::new(self.source, &levels, block.clone());
            let content = block.start + line_len(&self.source[block.clone()]);
            let mut kind = BlockKind::Blank;
            if self.starts.contains(&self.line) {
                spans.structure(content);
            } else {
                spans.structure(block.start + spans.prefix_len(block.start));
                if !spans.source[spans.at..content].trim().is_empty() {
                    kind = BlockKind::Paragraph;
                    spans.push(content, SpanKind::Text, &Style::default());
                }
            }
            let spans = spans.finish();
            self.emit(kind, spans, block, self.line + 1);
        }
    }

    fn emit(
        &mut self,
        kind: BlockKind,
        spans: Vec<plainleaf_core::Span>,
        range: Range<usize>,
        next_line: usize,
    ) {
        let containers = self.containers.iter().zip(&self.starts).map(|(container, &start)| {
            let first = start == self.line;
            match container.clone() {
                Container::Item { marker: Marker::Task { checked, at }, .. } => {
                    let at = if first { at.saturating_sub(range.start) } else { 0 };
                    Container::Item { marker: Marker::Task { checked, at }, first }
                }
                Container::Item { marker, .. } => Container::Item { marker, first },
                Container::Footnote { label, .. } => Container::Footnote { label, first },
                other => other,
            }
        });
        self.blocks.push(Arc::new(Block {
            kind,
            len: range.len(),
            containers: containers.collect(),
            spans,
            top: self.top == self.line,
        }));
        self.line = next_line;
    }

    /// The zero-based lines of a node, clipped to the text.
    fn lines(&self, pos: Sourcepos) -> Range<usize> {
        let count = self.text.line_count();
        let start = pos.start.line.saturating_sub(1).min(count - 1);
        start..pos.end.line.clamp(start + 1, count)
    }

    fn range(&self, pos: Sourcepos) -> Range<usize> {
        let offset = |line: usize, column: usize| {
            let line = line.saturating_sub(1).min(self.text.line_count() - 1);
            let range = self.text.full_line_range(line);
            self.text.clip((range.start + column).min(range.end))
        };
        let start = offset(pos.start.line, pos.start.column.saturating_sub(1));
        start..offset(pos.end.line, pos.end.column).max(start)
    }
}

/// Writes a block between two fence lines and returns the range of its body.
fn fenced(
    spans: &mut SpanWriter<'_>,
    range: Range<usize>,
    closed: bool,
    offset: usize,
    lines: usize,
) -> Range<usize> {
    let plain = Style::default();
    spans.structure(range.start);
    let end = spans.at + spans.rest().len() - trailing_ending(spans.rest());
    let element = spans.at..end;
    spans.push(spans.at + line_len(spans.rest()), SpanKind::Marker(element.clone()), &plain);
    let body_lines = lines.saturating_sub(if closed { 2 } else { 1 });
    let mut body = spans.at..spans.at;
    for line in 0..body_lines {
        let ending = spans.at + trailing_ending(&spans.rest()[..first_ending(spans.rest())]);
        let line_break = match line {
            0 => SpanKind::MarkerBreak(element.clone()),
            _ => SpanKind::Break { hard: true },
        };
        spans.push(ending, line_break, &plain);
        let prefix = spans.at + spans.prefix_len(spans.at);
        let indent = spaces(&spans.source.as_bytes()[prefix..end.max(prefix)], offset);
        spans.structure((prefix + indent).min(end));
        if line == 0 {
            body.start = spans.at;
        }
        spans.push(spans.at + line_len(spans.rest()), SpanKind::Text, &plain);
        body.end = spans.at;
    }
    if closed && spans.at < end {
        let ending = spans.at + first_ending(spans.rest());
        spans.push(ending, SpanKind::MarkerBreak(element.clone()), &plain);
        spans.structure((spans.at + spans.prefix_len(spans.at)).min(end));
        spans.push(end, SpanKind::Marker(element), &plain);
    }
    body
}

/// The length up to and including the first line ending.
fn first_ending(text: &str) -> usize {
    text.find('\n').map_or(text.len(), |at| at + 1)
}

/// Writes a block indented by four columns and returns the range of its body.
fn indented(spans: &mut SpanWriter<'_>, start: usize) -> Range<usize> {
    let plain = Style::default();
    spans.structure(start);
    let body = spans.at;
    let end = spans.at + spans.rest().len() - trailing_ending(spans.rest());
    while spans.at < end {
        spans.push(spans.at + line_len(spans.rest()), SpanKind::Text, &plain);
        if spans.at < end {
            let ending = spans.at + first_ending(spans.rest());
            spans.push(ending, SpanKind::Break { hard: true }, &plain);
            let prefix = spans.at + spans.prefix_len(spans.at);
            let indent = spaces(&spans.source.as_bytes()[prefix.min(end)..end], 4);
            spans.structure((prefix + indent).min(end));
        }
    }
    body..end
}

fn align(alignment: &TableAlignment) -> Align {
    match alignment {
        TableAlignment::Center => Align::Center,
        TableAlignment::Right => Align::Right,
        TableAlignment::Left | TableAlignment::None => Align::Left,
    }
}

fn callout(kind: AlertType) -> Callout {
    match kind {
        AlertType::Tip => Callout::Tip,
        AlertType::Important => Callout::Important,
        AlertType::Warning => Callout::Warning,
        AlertType::Caution => Callout::Caution,
        _ => Callout::Note,
    }
}
