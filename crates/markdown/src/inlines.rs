use std::ops::Range;

use comrak::{
    Node,
    nodes::{NodeCode, NodeValue, Sourcepos},
};
use entities::ENTITIES;
use plainleaf_core::{Object, SpanKind, Style};

use crate::spans::{SpanWriter, ending_len};

/// Writes the inline content of a block or table cell.
pub struct Inlines<'w, 'a, R> {
    spans: &'w mut SpanWriter<'a>,
    range_of: R,
}

impl<'w, 'a, R: Fn(Sourcepos) -> Range<usize>> Inlines<'w, 'a, R> {
    pub fn new(spans: &'w mut SpanWriter<'a>, range_of: R) -> Self {
        Self { spans, range_of }
    }

    /// Covers `range`. Source between children is syntax of the element when
    /// `is_element` is set, and structure otherwise.
    pub fn children<'n>(&mut self, node: Node<'n>, range: &Range<usize>, is_element: bool) {
        self.styled_children(node, range, is_element, &Style::default());
    }

    fn styled_children<'n>(
        &mut self,
        node: Node<'n>,
        range: &Range<usize>,
        is_element: bool,
        style: &Style,
    ) {
        let element = is_element.then_some(range);
        let mut open_tags: Vec<(String, Style)> = vec![];
        for child in node.children() {
            let at = (self.range_of)(child.data().sourcepos);
            let start = at.start.clamp(self.spans.at, range.end.max(self.spans.at));
            let at = start..at.end.clamp(start, range.end.max(start));
            self.spans.fill(at.start, element);
            let style = open_tags.last().map_or(style, |(_, style)| style).clone();
            if let NodeValue::HtmlInline(html) = &child.data().value {
                self.html(html, at.clone(), &at, &style, &mut open_tags);
            } else {
                self.inline(child, at, &style);
            }
        }
        if is_element {
            self.spans.fill(range.end, element);
        }
    }

    fn inline<'n>(&mut self, node: Node<'n>, at: Range<usize>, style: &Style) {
        let mut style = style.clone();
        match &node.data().value {
            NodeValue::Text(text) => return self.text(text, at, &style),
            NodeValue::SoftBreak => return self.line_break(false, &style),
            NodeValue::LineBreak => return self.line_break(true, &style),
            NodeValue::Escaped => {
                self.spans.push(at.start + 1, SpanKind::Marker(at.clone()), &style);
                return self.spans.push(at.end, SpanKind::Text, &style);
            }
            NodeValue::Code(code) => {
                style.code = true;
                return self.code(code, at, &style);
            }
            NodeValue::Math(math) => {
                let object = Object::Math { tex: math.literal.clone(), display: math.display_math };
                return self.spans.push(at.end, SpanKind::Object(object), &style);
            }
            NodeValue::Image(link) => {
                let object = Object::Image { url: link.url.clone(), alt: plain_text(node) };
                return self.spans.push(at.end, SpanKind::Object(object), &style);
            }
            NodeValue::ShortCode(code) => {
                return self.spans.push(at.end, SpanKind::Replaced(code.emoji.clone()), &style);
            }
            NodeValue::FootnoteReference(note) => {
                style.superscript = true;
                style.link = Some(format!("#fn-{}", note.name).into());
                return self.spans.push(at.end, SpanKind::Replaced(note.name.clone()), &style);
            }
            NodeValue::Emph(_) => style.italic = true,
            NodeValue::Strong(_) => style.bold = true,
            NodeValue::Strikethrough(_) => style.strike = true,
            NodeValue::Highlight => style.highlight = true,
            NodeValue::Link(link) => style.link = Some(link.url.as_str().into()),
            _ => return self.spans.verbatim(at.end, false, &style),
        }
        self.styled_children(node, &at, true, &style);
    }

    /// Splits text where the source differs from what it means.
    fn text(&mut self, text: &str, at: Range<usize>, style: &Style) {
        let source = &self.spans.source[at.clone()];
        let Some(pieces) = align(source, text) else {
            return self.spans.verbatim(at.end, false, style);
        };
        for (end, kind) in pieces {
            let end = at.start + end;
            let kind = match kind {
                Piece::Same => SpanKind::Text,
                Piece::Entity(shown) => SpanKind::Replaced(shown),
                Piece::Backslash => SpanKind::Marker(self.spans.at..end + 1),
            };
            self.spans.push(end, kind, style);
        }
    }

    fn line_break(&mut self, hard: bool, style: &Style) {
        let rest = self.spans.rest();
        let Some(newline) = rest.find('\n') else { return };
        let stop = newline - usize::from(rest[..newline].ends_with('\r'));
        let backslash = rest[..stop].trim_end_matches('\\').len();
        let start = self.spans.at;
        self.spans.push(start + backslash, SpanKind::Space, style);
        self.spans.push(start + stop, SpanKind::Marker(start + backslash..start + stop), style);
        let end = start + stop + ending_len(&rest[stop..]);
        self.spans.push(end, SpanKind::Break { hard }, style);
    }

    fn code(&mut self, code: &NodeCode, at: Range<usize>, style: &Style) {
        let ticks = code.num_backticks;
        let source = &self.spans.source[at.clone()];
        let inner = source.get(ticks..source.len().saturating_sub(ticks)).unwrap_or("");
        let padded = inner.len() > 1
            && inner.starts_with(' ')
            && inner.ends_with(' ')
            && !inner.trim().is_empty();
        let fence = ticks + usize::from(padded);
        let close = at.end.saturating_sub(fence).max(at.start);
        self.spans.push(at.start + fence, SpanKind::Marker(at.clone()), style);
        // Only tables take the backslash away.
        if !code.literal.contains("\\|") {
            let inner = &self.spans.source[self.spans.at.min(close)..close];
            let start = self.spans.at;
            for (escape, _) in inner.match_indices("\\|") {
                let escape = start + escape;
                self.spans.verbatim(escape, false, style);
                self.spans.push(escape + 1, SpanKind::Marker(at.clone()), style);
            }
        }
        self.spans.verbatim(close, false, style);
        self.spans.push(at.end, SpanKind::Marker(at.clone()), style);
    }

    /// Writes the content of an HTML block up to `to`. Its tags are syntax of
    /// `element`, or of their own.
    pub fn markup(&mut self, to: usize, element: Option<&Range<usize>>) {
        let source = self.spans.source;
        let mut open: Vec<(String, Style)> = vec![];
        while self.spans.at < to {
            let (at, rest) = (self.spans.at, &source[self.spans.at..to]);
            let style = open.last().map(|(_, style)| style.clone()).unwrap_or_default();
            if let Some(tag) = tag(rest) {
                let range = at..at + tag.len();
                self.html(tag, range.clone(), element.unwrap_or(&range), &style, &mut open);
            } else if let Some((len, shown)) = entity(rest) {
                self.spans.push(at + len, SpanKind::Replaced(shown), &style);
            } else if rest.starts_with(['\r', '\n']) {
                self.spans.push(at + ending_len(rest), SpanKind::Break { hard: false }, &style);
                let line = self.spans.at + self.spans.prefix_len(self.spans.at);
                let indent = source[line.min(to)..to].trim_start_matches([' ', '\t']).len();
                self.spans.structure(to - indent);
            } else {
                let next = |c: char| matches!(c, '<' | '&' | '\r' | '\n');
                let first = rest.chars().next().map_or(0, char::len_utf8);
                let len = rest[first..].find(next).map_or(rest.len(), |found| first + found);
                let ends_line = rest[len..].starts_with(['\r', '\n']);
                let text = if ends_line { rest[..len].trim_end().len() } else { len };
                self.spans.push(at + text, SpanKind::Text, &style);
                self.spans.push(at + len, SpanKind::Space, &style);
            }
        }
    }

    /// Applies tags that style text. Other tags are hidden.
    fn html(
        &mut self,
        html: &str,
        at: Range<usize>,
        element: &Range<usize>,
        style: &Style,
        open: &mut Vec<(String, Style)>,
    ) {
        let name = tag_name(html);
        if name == "br" {
            return self.spans.push(at.end, SpanKind::Replaced("\n".into()), style);
        }
        if name == "img"
            && let Some(url) = attribute(html, "src")
        {
            let object = Object::Image { url, alt: attribute(html, "alt").unwrap_or_default() };
            return self.spans.push(at.end, SpanKind::Object(object), style);
        }
        if html.starts_with("</") {
            if let Some(opened) = open.iter().rposition(|(tag, _)| *tag == name) {
                open.truncate(opened);
            }
        } else if let Some(style) = tag_style(&name, html, style) {
            open.push((name, style));
        }
        self.spans.push(at.end, SpanKind::Marker(element.clone()), &Style::default());
    }
}

/// The tag at the start of `html`, if it ends on the same line.
pub fn tag(html: &str) -> Option<&str> {
    let name = html.strip_prefix('<')?;
    let name = name.strip_prefix('/').unwrap_or(name);
    let end = html.find(['>', '\n']).filter(|&end| html[end..].starts_with('>'))?;
    name.starts_with(|c: char| c.is_ascii_alphabetic()).then(|| &html[..=end])
}

pub fn tag_name(tag: &str) -> String {
    let name = tag.trim_start_matches(['<', '/']).chars();
    name.take_while(char::is_ascii_alphanumeric).map(|c| c.to_ascii_lowercase()).collect()
}

fn tag_style(name: &str, html: &str, style: &Style) -> Option<Style> {
    let mut style = style.clone();
    match name {
        "b" | "strong" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => style.bold = true,
        "i" | "em" => style.italic = true,
        "s" | "del" => style.strike = true,
        "u" | "ins" => style.underline = true,
        "code" => style.code = true,
        "mark" => style.highlight = true,
        "kbd" => style.key = true,
        "sup" => style.superscript = true,
        "sub" => style.subscript = true,
        "a" => style.link = Some(attribute(html, "href")?.into()),
        _ => return None,
    }
    Some(style)
}

/// The value of a quoted attribute in a single tag.
fn attribute(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let mut from = 0;
    while let Some(found) = lower[from..].find(name).map(|at| at + from) {
        from = found + name.len();
        let value = tag[from..].trim_start().strip_prefix('=').map(str::trim_start);
        let spaced = lower[..found].ends_with(char::is_whitespace);
        if let Some(value) = value.filter(|_| spaced) {
            let quote = value.chars().next().filter(|c| matches!(c, '"' | '\''))?;
            return value[1..].split(quote).next().map(str::to_owned);
        }
    }
    None
}

fn plain_text(node: Node<'_>) -> String {
    let mut text = String::new();
    for child in node.descendants() {
        match &child.data().value {
            NodeValue::Text(part) => text.push_str(part),
            NodeValue::Code(code) => text.push_str(&code.literal),
            NodeValue::SoftBreak | NodeValue::LineBreak => text.push(' '),
            _ => {}
        }
    }
    text
}

enum Piece {
    Same,
    Entity(String),
    Backslash,
}

/// Matches source against its meaning. Returns where each piece ends, or
/// `None` if the two can't be matched.
fn align(source: &str, text: &str) -> Option<Vec<(usize, Piece)>> {
    if source == text {
        return Some(vec![(source.len(), Piece::Same)]);
    }
    let mut pieces = vec![];
    let (mut at, mut same, mut text) = (0, 0, text);
    while at < source.len() {
        let rest = &source[at..];
        let piece = match entity(rest) {
            Some((len, shown)) if text.starts_with(&shown) => {
                text = &text[shown.len()..];
                Some((len, Piece::Entity(shown)))
            }
            _ if rest.starts_with('\\') && !text.starts_with('\\') => Some((1, Piece::Backslash)),
            _ => None,
        };
        if let Some((len, piece)) = piece {
            if same < at {
                pieces.push((at, Piece::Same));
            }
            at += len;
            same = at;
            pieces.push((at, piece));
            continue;
        }
        let next = rest.chars().next()?;
        text = text.strip_prefix(next)?;
        at += next.len_utf8();
    }
    if same < at {
        pieces.push((at, Piece::Same));
    }
    text.is_empty().then_some(pieces)
}

/// The entity at the start of `text`, as its length and meaning.
fn entity(text: &str) -> Option<(usize, String)> {
    let body = text.strip_prefix('&')?;
    let len = body.bytes().take(40).position(|byte| byte == b';')?;
    let body = &body[..len];
    let shown = match body.strip_prefix('#') {
        Some(number) => {
            let code = match number.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => number.parse().ok()?,
            };
            char::from_u32(code).filter(|&c| c != '\0').unwrap_or('\u{FFFD}').into()
        }
        None => {
            let name = &text[..len + 2];
            ENTITIES.iter().find(|entity| entity.entity == name)?.characters.to_owned()
        }
    };
    Some((len + 2, shown))
}
