//! Turns one display block into positioned text and shapes.

use std::ops::Range;

use gpui::{
    Bounds, Font, FontFeatures, FontStyle, FontWeight, Hsla, Pixels, Point, ShapedLine,
    SharedString, Size, StrikethroughStyle, TextRun, UnderlineStyle, Window, font, point, px, size,
};
use plainleaf_app::background::State;
use plainleaf_core::{
    Align, Block, BlockKind, Callout, Color, Container, Figure, Marker, Object, Palette,
    Projection, Reveal, Run, RunKind, Style, Table, Token,
};
use unicode_segmentation::UnicodeSegmentation;

use crate::{
    colors::{callout_color, color, faded, token_color},
    media::{Drawn, ImageLocation, Media, Picture},
    wrap::wrap,
};

pub const TEXT_FONT: &str = "Inter";
pub const CODE_FONT: &str = "JetBrains Mono";

/// Space beside the text in Source, with and without line numbers.
const GUTTER: f32 = 52.0;
const NARROW_GUTTER: f32 = 20.0;
const ITEM_INDENT: f32 = 26.0;
const QUOTE_INDENT: f32 = 20.0;
const CARD_PADDING: f32 = 14.0;
const CELL_PADDING: f32 = 10.0;
/// Longer text is shaped in several pieces. Splitting a piece for a line
/// copies the rest of it, which would take too long for a huge one.
const LONGEST_PIECE: usize = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewKind {
    Source,
    Visual,
    Preview,
}

/// Everything the layout of a block depends on besides the media.
pub struct BlockInput<'a> {
    pub block: &'a Block,
    pub source: &'a str,
    pub view: ViewKind,
    pub reveal: Reveal,
    pub width: f32,
    pub text_size: f32,
    /// Whether a blank line only separates two blocks.
    pub is_gap: bool,
    /// Whether the section that starts here is open, if there is one.
    pub section: Option<bool>,
    /// The number of the block's first line.
    pub first_line: usize,
    pub folder: Option<&'a std::path::Path>,
}

enum Content {
    Text(Box<ShapedLine>),
    Picture(Drawn),
}

struct Piece {
    shown: Range<usize>,
    /// The text that was shaped together. Lines take parts of it.
    #[cfg(test)]
    shaped_from: Range<usize>,
    x: f32,
    width: f32,
    /// How far the piece is raised above the baseline.
    raise: f32,
    content: Content,
}

struct Line {
    shown: Range<usize>,
    /// Relative to the text box.
    top: f32,
    left: f32,
    height: f32,
    baseline: f32,
    pieces: Vec<Piece>,
}

/// Wrapped text at a position, mapped to the block's source.
struct TextBox {
    origin: Point<Pixels>,
    width: f32,
    height: f32,
    lines: Vec<Line>,
    projection: Projection,
    text_size: f32,
}

pub struct Shape {
    pub bounds: Bounds<Pixels>,
    pub fill: Option<Hsla>,
    pub border: Option<Hsla>,
    pub radius: f32,
}

/// Something in a block that reacts to a click.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    Task {
        checked: bool,
    },
    Copy,
    /// Offers other languages for a code block.
    Language,
    /// Opens or closes a section.
    Section,
}

pub struct BlockLayout {
    pub height: f32,
    /// Whether a picture or code color was still being prepared.
    pub is_waiting: bool,
    pub shapes: Vec<Shape>,
    pub controls: Vec<(Bounds<Pixels>, Control)>,
    /// Text that isn't part of the document, such as list markers.
    labels: Vec<(Point<Pixels>, f32, ShapedLine)>,
    pictures: Vec<(Bounds<Pixels>, Drawn, Figure)>,
    boxes: Vec<TextBox>,
}

/// Where a caret goes, relative to the block.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CaretBounds {
    pub x: f32,
    pub top: f32,
    pub height: f32,
}

impl BlockLayout {
    /// The layout of a block in a closed section.
    pub fn hidden() -> Self {
        Self {
            height: 0.0,
            is_waiting: false,
            shapes: vec![],
            controls: vec![],
            labels: vec![],
            pictures: vec![],
            boxes: vec![],
        }
    }

    pub fn new(input: &BlockInput<'_>, media: &mut Media, window: &Window) -> Self {
        media.was_pending = false;
        let mut builder = Builder {
            input,
            palette: media.palette.clone(),
            media,
            window,
            layout: Self::hidden(),
        };
        match input.view {
            ViewKind::Source => builder.source(),
            _ => builder.rendered(),
        }
        let is_waiting = builder.media.was_pending;
        Self { is_waiting, ..builder.layout }
    }

    /// The caret for a source offset in the block.
    pub fn caret(&self, offset: usize) -> CaretBounds {
        let Some(text) = self.box_for(offset) else {
            return CaretBounds { x: 0.0, top: 0.0, height: self.height };
        };
        let shown = text.projection.from_source(offset);
        let line = text.line_for(shown);
        let height = (text.text_size * 1.3).min(line.height);
        CaretBounds {
            x: f32::from(text.origin.x) + line.left + line.x_at(shown),
            top: f32::from(text.origin.y) + line.top + line.baseline - text.text_size * 0.98,
            height,
        }
    }

    /// The source offset closest to a point in the block.
    pub fn offset_at(&self, position: Point<Pixels>) -> Option<usize> {
        let (x, y) = (f32::from(position.x), f32::from(position.y));
        let distance = |start: f32, len: f32, at: f32| (start - at).max(at - start - len).max(0.0);
        let text = self.boxes.iter().min_by(|a, b| {
            let distance = |text: &TextBox| {
                let vertical = distance(text.origin.y.into(), text.height, y);
                (vertical, distance(text.origin.x.into(), text.width, x))
            };
            distance(a).partial_cmp(&distance(b)).expect("positions are finite")
        })?;
        let y = y - f32::from(text.origin.y);
        let line = text.lines.iter().find(|line| y < line.top + line.height);
        let line = line.or(text.lines.last())?;
        Some(text.offset_on(line, position.x - text.origin.x))
    }

    /// The link under a point in the block.
    pub fn link_at(&self, position: Point<Pixels>) -> Option<SharedString> {
        let (_, run) = self.piece_at(position)?;
        run.style.link.as_deref().map(SharedString::from)
    }

    /// The image or diagram at a point. Math isn't a picture to look at.
    pub fn picture_at(&self, position: Point<Pixels>) -> Option<Picture> {
        let mut blocks = self.pictures.iter();
        if let Some((_, drawn, figure)) = blocks.find(|(area, ..)| area.contains(&position)) {
            let is_diagram = matches!(figure, Figure::Diagram { .. });
            return is_diagram
                .then(|| Picture { drawn: drawn.clone(), diagram: Some(figure.clone()) });
        }
        let (piece, run) = self.piece_at(position)?;
        match (&piece.content, &run.kind) {
            (Content::Picture(drawn), RunKind::Object(Object::Image { .. })) => {
                Some(Picture { drawn: drawn.clone(), diagram: None })
            }
            _ => None,
        }
    }

    /// What is painted at a point, and the run it belongs to.
    fn piece_at(&self, position: Point<Pixels>) -> Option<(&Piece, &Run)> {
        self.boxes.iter().find_map(|text| {
            let at = position - text.origin;
            let (x, y) = (f32::from(at.x), f32::from(at.y));
            let line = text.lines.iter().find(|l| y >= l.top && y < l.top + l.height)?;
            let x = x - line.left;
            let piece = line.pieces.iter().find(|p| x >= p.x && x < p.x + p.width)?;
            let shown = match &piece.content {
                Content::Text(shaped) => piece.shown.start + shaped.index_for_x(px(x - piece.x))?,
                Content::Picture(_) => piece.shown.start,
            };
            let run = text.projection.runs.iter().find(|run| run.range.contains(&shown))?;
            Some((piece, run))
        })
    }

    #[cfg(test)]
    pub fn picture_areas(&self) -> Vec<Bounds<Pixels>> {
        let blocks = self.pictures.iter().map(|(area, ..)| *area);
        let lines = self.placed_lines().flat_map(|placed| {
            let left = f32::from(placed.text.origin.x) + placed.line.left;
            let pieces = placed.line.pieces.iter();
            let pictures = pieces.filter(|piece| matches!(piece.content, Content::Picture(_)));
            let (top, height) = (placed.top, placed.line.height);
            pictures.map(move |piece| bounds(left + piece.x, top, piece.width, height))
        });
        blocks.chain(lines).collect()
    }

    /// The offset one visual line above or below, or `None` if that's
    /// outside the block.
    pub fn beside(&self, offset: usize, x: f32, down: bool) -> Option<usize> {
        let text = self.box_for(offset)?;
        let line = text.line_for(text.projection.from_source(offset));
        let top = f32::from(text.origin.y) + line.top;
        let bottom = top + line.height;
        let ahead = |line: &PlacedLine<'_>| {
            if down { line.top >= bottom - 1.0 } else { line.bottom() <= top + 1.0 }
        };
        self.nearest_line(x, down, ahead)
    }

    /// The offset on the first or last visual line that is closest to `x`.
    pub fn entry(&self, x: f32, from_top: bool) -> Option<usize> {
        self.nearest_line(x, from_top, |_| true)
    }

    /// Looks for the topmost or bottommost matching line. Cells of one row
    /// count as one line.
    fn nearest_line(
        &self,
        x: f32,
        topmost: bool,
        matches: impl Fn(&PlacedLine<'_>) -> bool,
    ) -> Option<usize> {
        let lines: Vec<_> = self.placed_lines().filter(matches).collect();
        let tops = lines.iter().map(|line| line.top);
        let top = if topmost { tops.reduce(f32::min) } else { tops.reduce(f32::max) }?;
        let distance = |line: &PlacedLine<'_>| {
            let left = f32::from(line.text.origin.x);
            (left - x).max(x - left - line.text.width).max(0.0)
        };
        let found = lines
            .iter()
            .filter(|line| (line.top - top).abs() < 1.0)
            .min_by(|a, b| distance(a).total_cmp(&distance(b)))?;
        let middle = point(px(x), px(found.top + found.line.height / 2.0));
        Some(found.text.offset_on(found.line, middle.x - found.text.origin.x))
    }

    fn placed_lines(&self) -> impl Iterator<Item = PlacedLine<'_>> {
        self.boxes.iter().flat_map(|text| {
            text.lines.iter().map(move |line| PlacedLine {
                top: f32::from(text.origin.y) + line.top,
                text,
                line,
            })
        })
    }

    /// The areas that cover a source range.
    pub fn selection(&self, range: Range<usize>) -> Vec<Bounds<Pixels>> {
        let mut areas = vec![];
        for text in &self.boxes {
            let start = text.projection.from_source(range.start);
            let end = text.projection.from_source(range.end);
            for line in &text.lines {
                let (from, to) = (start.max(line.shown.start), end.min(line.shown.end));
                let continues = start <= line.shown.end && end > line.shown.end;
                if from > to || (from == to && !continues) {
                    continue;
                }
                let (left, right) = (line.x_at(from), line.x_at(to));
                let right = if continues { right + 5.0 } else { right };
                areas.push(Bounds::new(
                    text.origin + point(px(line.left + left), px(line.top)),
                    size(px(right - left), px(line.height)),
                ));
            }
        }
        areas
    }

    /// The first and last source offsets of the visual line with the caret.
    pub fn line_bounds(&self, offset: usize) -> Option<Range<usize>> {
        let text = self.box_for(offset)?;
        let line = text.line_for(text.projection.from_source(offset));
        let shown = &text.projection.text[line.shown.clone()];
        let is_last = line.shown.end == text.projection.text.len()
            || text.projection.text[line.shown.end..].starts_with('\n');
        let end = if is_last { line.shown.end } else { line.shown.start + shown.trim_end().len() };
        Some(text.projection.to_source(line.shown.start)..text.projection.to_source(end))
    }

    /// Paints text and pictures that intersect `visible`, given in window
    /// coordinates.
    pub fn paint_content(
        &self,
        origin: Point<Pixels>,
        visible: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut gpui::App,
    ) {
        for (bounds, drawn, _) in &self.pictures {
            paint_picture(Bounds::new(origin + bounds.origin, bounds.size), drawn, window);
        }
        for (position, height, label) in &self.labels {
            paint_text(label, origin + *position, px(*height), window, cx);
        }
        for text in &self.boxes {
            let origin = origin + text.origin;
            for line in &text.lines {
                let top = origin.y + px(line.top);
                if top > visible.bottom() || top + px(line.height) < visible.top() {
                    continue;
                }
                for piece in &line.pieces {
                    let x = origin.x + px(line.left + piece.x);
                    let baseline = top + px(line.baseline - piece.raise);
                    match &piece.content {
                        Content::Text(shaped) => {
                            let up = shaped.ascent;
                            let height = shaped.ascent + shaped.descent;
                            paint_text(shaped, point(x, baseline - up), height, window, cx);
                        }
                        Content::Picture(drawn) => {
                            let height = px(piece.width * drawn.height / drawn.width);
                            let depth = height * (drawn.depth / drawn.height);
                            let origin = point(x, baseline + depth - height);
                            let bounds = Bounds::new(origin, size(px(piece.width), height));
                            paint_picture(bounds, drawn, window);
                        }
                    }
                }
            }
        }
    }

    fn box_for(&self, offset: usize) -> Option<&TextBox> {
        let after = self.boxes.partition_point(|text| text.projection.to_source(0) <= offset);
        self.boxes.get(after.saturating_sub(1))
    }
}

fn paint_text(
    line: &ShapedLine,
    origin: Point<Pixels>,
    height: Pixels,
    window: &mut Window,
    cx: &mut gpui::App,
) {
    let align = gpui::TextAlign::Left;
    // Painting only fails when a glyph can't be drawn, and then it's skipped.
    let _ = line.paint_background(origin, height, align, None, window, cx);
    let _ = line.paint(origin, height, align, None, window, cx);
}

fn paint_picture(bounds: Bounds<Pixels>, drawn: &Drawn, window: &mut Window) {
    let corners = gpui::Corners::all(px(4.0));
    // A picture that doesn't fit the graphics memory is left out.
    let _ = window.paint_image(bounds, bounds, corners, drawn.image.clone(), 0, false);
}

/// A visual line and where its box puts it in the block.
struct PlacedLine<'a> {
    text: &'a TextBox,
    line: &'a Line,
    top: f32,
}

impl PlacedLine<'_> {
    fn bottom(&self) -> f32 {
        self.top + self.line.height
    }
}

impl TextBox {
    /// The source offset at `x` on one of the box's lines.
    fn offset_on(&self, line: &Line, x: Pixels) -> usize {
        let shown = line.index_at(f32::from(x) - line.left);
        // The end of a wrapped line belongs to the next one.
        let is_wrapped = shown == line.shown.end
            && self.lines.iter().any(|next| next.shown.start == shown && next.top > line.top);
        let shown = if is_wrapped && shown > line.shown.start {
            self.projection.text.floor_char_boundary(shown - 1)
        } else {
            shown
        };
        self.projection.to_source(shown)
    }

    fn line_for(&self, shown: usize) -> &Line {
        let after = self.lines.partition_point(|line| line.shown.start <= shown);
        &self.lines[after.saturating_sub(1)]
    }
}

impl Line {
    fn x_at(&self, shown: usize) -> f32 {
        let piece = self.pieces.iter().find(|piece| shown < piece.shown.end);
        match piece {
            Some(piece) => match &piece.content {
                Content::Text(shaped) if shown > piece.shown.start => {
                    piece.x + f32::from(shaped.x_for_index(shown - piece.shown.start))
                }
                _ => piece.x,
            },
            None => self.pieces.last().map_or(0.0, |piece| piece.x + piece.width),
        }
    }

    fn index_at(&self, x: f32) -> usize {
        let Some(piece) =
            self.pieces.iter().find(|piece| x < piece.x + piece.width).or(self.pieces.last())
        else {
            return self.shown.start;
        };
        match &piece.content {
            Content::Text(shaped) => piece.shown.start + closest_index(shaped, px(x - piece.x)),
            Content::Picture(_) if x < piece.x + piece.width / 2.0 => piece.shown.start,
            Content::Picture(_) => piece.shown.end,
        }
    }
}

/// The character boundary closest to `x`. GPUI's own version never returns the
/// start of the last character.
pub fn closest_index(line: &ShapedLine, x: Pixels) -> usize {
    let glyphs = line.runs.iter().flat_map(|run| &run.glyphs);
    let stops = glyphs.map(|glyph| (glyph.index, glyph.position.x));
    let distance = |stop: &(usize, Pixels)| f32::from(stop.1 - x).abs();
    stops
        .chain([(line.len(), line.width)])
        .min_by(|a, b| distance(a).total_cmp(&distance(b)))
        .map_or(0, |(index, _)| index)
}

/// The base look of a text box. Runs add their own style.
#[derive(Clone, Copy)]
struct Look {
    size: f32,
    line_height: f32,
    color: Color,
    is_code: bool,
    bold: bool,
}

struct Builder<'a> {
    input: &'a BlockInput<'a>,
    palette: Palette,
    media: &'a mut Media,
    window: &'a Window,
    layout: BlockLayout,
}

impl Builder<'_> {
    fn text_look(&self) -> Look {
        Look {
            size: self.input.text_size,
            line_height: 1.6,
            color: self.palette.text,
            is_code: false,
            bold: false,
        }
    }

    fn code_look(&self) -> Look {
        Look { size: self.input.text_size * 0.875, is_code: true, ..self.text_look() }
    }

    fn source(&mut self) {
        let input = self.input;
        let projection = Projection::source(input.block, input.source);
        let look =
            Look { bold: matches!(input.block.kind, BlockKind::Heading(_)), ..self.code_look() };
        let tokens = match &input.block.kind {
            BlockKind::Code { language, body } => {
                self.tokens(&projection, language, &input.source[body.clone()], body.start)
            }
            _ => vec![],
        };
        let has_numbers = self.media.show_line_numbers;
        let gutter = if has_numbers { GUTTER } else { NARROW_GUTTER };
        let width = input.width - gutter;
        let text = self.text_box(projection, tokens, look, point(px(gutter), px(0.0)), width);
        let number_look = Look { color: self.palette.muted, bold: false, ..look };
        let mut number = input.first_line + 1;
        for line in &text.lines {
            let starts_line =
                line.shown.start == 0 || text.projection.text[..line.shown.start].ends_with('\n');
            if starts_line && has_numbers {
                let label = self.label(&number.to_string(), number_look);
                let x = GUTTER - 18.0 - f32::from(label.width);
                self.layout.labels.push((point(px(x), px(line.top)), line.height, label));
                number += 1;
            }
        }
        self.layout.height = text.height;
        self.layout.boxes.push(text);
    }

    fn rendered(&mut self) {
        let input = self.input;
        let size = input.text_size;
        let is_preview = input.view == ViewKind::Preview;
        match &input.block.kind {
            BlockKind::Definition | BlockKind::SectionEnd if is_preview => return,
            BlockKind::Html if is_preview && is_comment(input.source) => return,
            _ => {}
        }
        let (left, item) = self.indent();
        let width = (input.width - left).max(40.0);
        let mut look = self.text_look();
        let (mut top, mut bottom) = (0.0, 0.0);
        let mut plain = None;
        match &input.block.kind {
            BlockKind::Blank => {
                let projection = Projection::new(input.block, input.source, &input.reveal);
                let text = self.text_box(projection, vec![], look, point(px(left), px(0.0)), width);
                self.layout.height = if input.is_gap { size * 0.75 } else { text.height };
                self.layout.boxes.push(text);
                plain = None;
            }
            BlockKind::Paragraph => plain = Some(look),
            BlockKind::Heading(level) => {
                let scale = [1.9, 1.5, 1.25, 1.1, 1.0, 1.0][usize::from(level - 1).min(5)];
                look = Look { size: size * scale, line_height: 1.3, bold: true, ..look };
                if *level == 6 {
                    look.color = self.palette.muted;
                }
                (top, bottom) = (size * 0.5, size * 0.25);
                plain = Some(look);
            }
            BlockKind::CalloutTitle => self.callout_title(left, width),
            BlockKind::Definition => {
                plain = Some(Look { color: self.palette.muted, ..self.code_look() });
            }
            BlockKind::Html => {
                plain = Some(Look { color: self.palette.muted, ..self.code_look() });
            }
            BlockKind::SectionStart { .. } => self.section_start(left, width),
            BlockKind::SectionEnd => {
                let projection = Projection::new(input.block, input.source, &input.reveal);
                let is_shown = !projection.text.is_empty();
                let look = self.code_look();
                let text = self.text_box(projection, vec![], look, point(px(left), px(0.0)), width);
                self.layout.height = if is_shown { text.height } else { size * 0.5 };
                self.layout.boxes.push(text);
            }
            BlockKind::FrontMatter => self.card(left, width, Some("Properties"), None, false),
            BlockKind::Code { language, body } => {
                let code = &input.source[body.clone()];
                if language == "mermaid" {
                    let source = body_text(input.block, input.source).unwrap_or_default();
                    let figure = Figure::Diagram { source };
                    self.figure(figure, left, width, "mermaid");
                } else {
                    let label = if language.is_empty() { "text" } else { language };
                    self.card(left, width, Some(label), Some((language, code)), true);
                }
            }
            BlockKind::Math { .. } => {
                let tex = body_text(input.block, input.source).unwrap_or_default();
                let figure = Figure::Math { tex, display: true };
                self.figure(figure, left, width, "math");
            }
            BlockKind::Table(table) => self.table(table, left, width),
            BlockKind::Rule => {
                let projection = Projection::new(input.block, input.source, &input.reveal);
                let height = size * 1.6;
                if projection.text.is_empty() {
                    self.layout.shapes.push(Shape {
                        bounds: bounds(left, height / 2.0, width, 1.0),
                        fill: Some(color(self.palette.border)),
                        border: None,
                        radius: 0.0,
                    });
                }
                let look = Look { color: self.palette.muted, ..look };
                let text = self.text_box(projection, vec![], look, point(px(left), px(0.0)), width);
                self.layout.height = height;
                self.layout.boxes.push(text);
            }
        }
        if let Some(look) = plain {
            let projection = Projection::new(input.block, input.source, &input.reveal);
            let origin = point(px(left), px(top));
            let text = self.text_box(projection, vec![], look, origin, width);
            self.layout.height = top + text.height + bottom;
            self.layout.boxes.push(text);
        }
        if let Some((x, marker)) = item {
            self.marker(marker, x);
        }
        self.container_shapes();
    }

    /// Where the content starts, and the list marker to draw before it.
    fn indent(&self) -> (f32, Option<(f32, Marker)>) {
        let mut left = 0.0;
        let mut item = None;
        for container in &self.input.block.containers {
            match container {
                Container::Quote | Container::Callout(_) => left += QUOTE_INDENT,
                Container::Item { marker, first } => {
                    left += ITEM_INDENT;
                    if *first {
                        item = Some((left, *marker));
                    }
                }
                Container::Footnote { .. } => left += ITEM_INDENT,
            }
        }
        (left, item)
    }

    /// Quote bars and callout backgrounds, over the full height of the block.
    fn container_shapes(&mut self) {
        let mut left = 0.0;
        let height = self.layout.height;
        let mut shapes = vec![];
        for container in &self.input.block.containers {
            let bar = |color: Hsla| Shape {
                bounds: bounds(left, 0.0, 3.0, height),
                fill: Some(color),
                border: None,
                radius: 0.0,
            };
            match container {
                Container::Quote => {
                    shapes.push(bar(color(self.palette.border)));
                    left += QUOTE_INDENT;
                }
                Container::Callout(callout) => {
                    let tone = callout_color(&self.palette, *callout);
                    shapes.push(Shape {
                        bounds: bounds(left, 0.0, self.input.width - left, height),
                        fill: Some(faded(tone, 0.08)),
                        border: None,
                        radius: 0.0,
                    });
                    shapes.push(bar(color(tone)));
                    left += QUOTE_INDENT;
                }
                Container::Item { .. } => left += ITEM_INDENT,
                Container::Footnote { label, first } => {
                    if *first {
                        let look = Look {
                            size: self.input.text_size * 0.8,
                            color: self.palette.accent,
                            ..self.text_look()
                        };
                        let label = self.label(label, look);
                        let height = self.input.text_size * 1.6;
                        self.layout.labels.push((point(px(left), px(0.0)), height, label));
                    }
                    left += ITEM_INDENT;
                }
            }
        }
        shapes.append(&mut self.layout.shapes);
        self.layout.shapes = shapes;
    }

    fn marker(&mut self, marker: Marker, content: f32) {
        let size = self.input.text_size;
        let line = self.layout.boxes.first().and_then(|text| {
            let line = text.lines.first()?;
            Some((f32::from(text.origin.y) + line.top, line.height))
        });
        let (top, height) = line.unwrap_or((0.0, size * 1.6));
        let middle = top + height / 2.0;
        match marker {
            Marker::Bullet => {
                let side = size * 0.32;
                self.layout.shapes.push(Shape {
                    bounds: bounds(content - size - side / 2.0, middle - side / 2.0, side, side),
                    fill: Some(color(self.palette.muted)),
                    border: None,
                    radius: side / 2.0,
                });
            }
            Marker::Number(number) => {
                let look = Look { color: self.palette.muted, ..self.text_look() };
                let label = self.label(&format!("{number}."), look);
                let x = content - 8.0 - f32::from(label.width);
                self.layout.labels.push((point(px(x), px(top)), height, label));
            }
            Marker::Task { checked, .. } => {
                let side = size;
                let area = bounds(content - side - 8.0, middle - side / 2.0, side, side);
                let accent = color(self.palette.accent);
                self.layout.shapes.push(Shape {
                    bounds: area,
                    fill: checked.then_some(accent),
                    border: Some(if checked { accent } else { color(self.palette.muted) }),
                    radius: 4.0,
                });
                if checked {
                    let look = Look {
                        size: size * 0.8,
                        color: self.palette.background,
                        bold: true,
                        ..self.text_look()
                    };
                    let check = self.label("✓", look);
                    let x = area.center().x - check.width / 2.0;
                    self.layout.labels.push((point(x, area.origin.y), side, check));
                }
                self.layout.controls.push((area, Control::Task { checked }));
            }
        }
    }

    /// The summary of a section, with an arrow that opens it.
    fn section_start(&mut self, left: f32, width: f32) {
        let input = self.input;
        let look = self.text_look();
        let indent = if input.section.is_some() { input.text_size * 1.3 } else { 0.0 };
        let projection = Projection::new(input.block, input.source, &input.reveal);
        let is_empty = projection.text.is_empty();
        let origin = point(px(left + indent), px(0.0));
        let text = self.text_box(projection, vec![], look, origin, width - indent);
        if is_empty {
            let label = self.label("Details", look);
            self.layout.labels.push((origin, text.height, label));
        }
        if let Some(is_open) = input.section {
            let height = look.size * look.line_height;
            let small = Look { size: look.size * 0.65, color: self.palette.muted, ..look };
            let arrow = self.label(if is_open { "▼" } else { "▶" }, small);
            self.layout.labels.push((point(px(left + 2.0), px(0.0)), height, arrow));
            let area = match input.view {
                ViewKind::Preview => bounds(left, 0.0, width, text.height),
                _ => bounds(left, 0.0, indent, height),
            };
            self.layout.controls.push((area, Control::Section));
        }
        self.layout.height = text.height;
        self.layout.boxes.push(text);
    }

    fn callout_title(&mut self, left: f32, width: f32) {
        let callout = self.input.block.containers.iter().rev().find_map(|container| {
            if let Container::Callout(callout) = container { Some(*callout) } else { None }
        });
        let (name, tone) = match callout {
            Some(callout) => (callout_label(callout), callout_color(&self.palette, callout)),
            None => ("", self.palette.text),
        };
        let look = Look { bold: true, color: tone, ..self.text_look() };
        let projection = Projection::new(self.input.block, self.input.source, &self.input.reveal);
        let is_empty = projection.text.is_empty();
        let origin = point(px(left), px(6.0));
        let text = self.text_box(projection, vec![], look, origin, width);
        if is_empty {
            let label = self.label(name, look);
            self.layout.labels.push((origin, text.height, label));
        }
        self.layout.height = text.height + 6.0;
        self.layout.boxes.push(text);
    }

    /// A box with an optional title, used for code and metadata.
    fn card(
        &mut self,
        left: f32,
        width: f32,
        title: Option<&str>,
        code: Option<(&str, &str)>,
        can_copy: bool,
    ) {
        let input = self.input;
        let look = self.code_look();
        let projection = Projection::new(input.block, input.source, &input.reveal);
        let tokens = match (code, &input.block.kind) {
            (Some((language, code)), BlockKind::Code { body, .. }) => {
                self.tokens(&projection, language, code, body.start)
            }
            _ => vec![],
        };
        let header = if title.is_some() { 30.0 } else { 0.0 };
        let origin = point(px(left + CARD_PADDING), px(header + 4.0));
        let text = self.text_box(projection, tokens, look, origin, width - 2.0 * CARD_PADDING);
        let height = header + 4.0 + text.height + CARD_PADDING;
        self.layout.shapes.push(Shape {
            bounds: bounds(left, 0.0, width, height),
            fill: Some(color(self.palette.surface)),
            border: Some(color(self.palette.border)),
            radius: 8.0,
        });
        let small =
            Look { size: input.text_size * 0.78, color: self.palette.muted, ..self.text_look() };
        if let Some(title) = title {
            // Only fences have room for the name of a language.
            let is_fenced = |range: &Range<usize>| input.source[..range.start].contains('\n');
            let can_choose = input.view == ViewKind::Visual
                && code.is_some()
                && matches!(&input.block.kind, BlockKind::Code { body, .. } if is_fenced(body));
            let title = if can_choose { format!("{title} ▾") } else { title.to_owned() };
            let label = self.label(&title, small);
            if can_choose {
                let x = left + CARD_PADDING - 8.0;
                let area = bounds(x, 4.0, f32::from(label.width) + 16.0, header);
                self.layout.controls.push((area, Control::Language));
            }
            self.layout.labels.push((point(px(left + CARD_PADDING), px(4.0)), header, label));
        }
        if can_copy {
            let label = self.label("Copy", small);
            let x = left + width - CARD_PADDING - f32::from(label.width);
            let area = bounds(x - 8.0, 4.0, f32::from(label.width) + 16.0, header);
            self.layout.labels.push((point(px(x), px(4.0)), header, label));
            self.layout.controls.push((area, Control::Copy));
        }
        self.layout.height = height;
        self.layout.boxes.push(text);
    }

    /// A drawn figure. Its source shows instead while it's being edited or
    /// can't be drawn.
    fn figure(&mut self, figure: Figure, left: f32, width: f32, name: &str) {
        let input = self.input;
        let state = self.media.figure(&figure, self.window.scale_factor());
        let is_edited = matches!(input.reveal, Reveal::Touching(_));
        let drawn = match &state {
            State::Ready(drawn) => Some(drawn.clone()),
            _ => None,
        };
        let mut top = 0.0;
        if is_edited || drawn.is_none() {
            self.card(left, width, Some(name), None, true);
            top = self.layout.height;
        }
        if let Some(drawn) = drawn {
            let scale = input.text_size / 16.0;
            let fit = (width / (drawn.width * scale)).min(1.0) * scale;
            let (figure_width, height) = (drawn.width * fit, drawn.height * fit);
            let area = bounds(left + (width - figure_width) / 2.0, top + 8.0, figure_width, height);
            self.layout.pictures.push((area, drawn, figure));
            top += height + 16.0;
        } else if let State::Failed(reason) = &state {
            let look = Look {
                size: input.text_size * 0.8,
                color: self.palette.caution,
                ..self.text_look()
            };
            let reason = reason.lines().next().unwrap_or_default();
            let label = self.label(reason, look);
            self.layout.labels.push((point(px(left), px(top + 2.0)), 22.0, label));
            top += 26.0;
        }
        if self.layout.boxes.is_empty() {
            // The caret still needs somewhere to go.
            let look = self.code_look();
            let start = Projection::part(input.block, input.source, 0..0, &input.reveal);
            self.layout.boxes.push(self.empty_box(start, look, left));
        }
        self.layout.height = top;
    }

    fn empty_box(&self, projection: Projection, look: Look, left: f32) -> TextBox {
        let height = look.size * look.line_height;
        let line = Line {
            shown: 0..0,
            top: 0.0,
            left: 0.0,
            height,
            baseline: height * 0.75,
            pieces: vec![],
        };
        TextBox {
            origin: point(px(left), px(0.0)),
            width: 0.0,
            height,
            lines: vec![line],
            projection,
            text_size: look.size,
        }
    }

    fn table(&mut self, table: &Table, left: f32, width: f32) {
        let input = self.input;
        let columns = table.alignments.len().max(1);
        let project = |cell: &Range<usize>| {
            Projection::part(input.block, input.source, cell.clone(), &input.reveal)
        };
        let look = |row: usize, look: Look| Look { bold: row == 0, ..look };
        let base = self.text_look();
        let mut natural = vec![0.0f32; columns];
        for (row, cells) in table.rows.iter().enumerate() {
            for (column, cell) in cells.iter().enumerate().take(columns) {
                let zero = point(px(0.0), px(0.0));
                let text = self.text_box(project(cell), vec![], look(row, base), zero, 1e6);
                let widest = text.lines.iter().map(Line::width).fold(0.0, f32::max);
                natural[column] = natural[column].max(widest);
            }
        }
        let widths = column_widths(&natural, width);
        let mut top = 0.0;
        let row_lines = |top: f32| Shape {
            bounds: bounds(left, top, widths.iter().sum(), 1.0),
            fill: None,
            border: None,
            radius: 0.0,
        };
        let border = color(self.palette.border);
        for (row, cells) in table.rows.iter().enumerate() {
            let mut x = left;
            let mut height = base.size * base.line_height;
            for (column, &column_width) in widths.iter().enumerate() {
                if let Some(cell) = cells.get(column) {
                    let origin = point(px(x + CELL_PADDING), px(top + 6.0));
                    let inner = column_width - 2.0 * CELL_PADDING;
                    let mut text =
                        self.text_box(project(cell), vec![], look(row, base), origin, inner);
                    text.align(table.alignments.get(column).copied().unwrap_or_default(), inner);
                    height = height.max(text.height);
                    self.layout.boxes.push(text);
                }
                x += column_width;
            }
            let bottom = top + height + 12.0;
            if row == 0 {
                self.layout.shapes.push(Shape {
                    bounds: bounds(left, top, widths.iter().sum(), bottom - top),
                    fill: Some(color(self.palette.surface)),
                    border: None,
                    radius: 0.0,
                });
            }
            top = bottom;
            self.layout.shapes.push(Shape { fill: Some(border), ..row_lines(top - 1.0) });
        }
        self.layout.height = top + 1.0;
        let mut x = left;
        for column_width in &widths[..widths.len() - 1] {
            x += column_width;
            self.layout.shapes.push(Shape {
                bounds: bounds(x, 0.0, 1.0, top),
                fill: Some(border),
                border: None,
                radius: 0.0,
            });
        }
        self.layout.shapes.push(Shape {
            bounds: bounds(left, 0.0, widths.iter().sum(), top),
            fill: None,
            border: Some(border),
            radius: 0.0,
        });
    }

    /// Code colors, in positions of the shown text.
    fn tokens(
        &mut self,
        projection: &Projection,
        language: &str,
        code: &str,
        start: usize,
    ) -> Vec<(Range<usize>, Token)> {
        let tokens = self.media.tokens(language, code);
        tokens
            .iter()
            .map(|(range, token)| {
                let from = projection.from_source(start + range.start);
                (from..projection.from_source(start + range.end), *token)
            })
            .collect()
    }

    fn label(&self, text: &str, look: Look) -> ShapedLine {
        let run = TextRun {
            color: color(look.color),
            strikethrough: None,
            ..self.text_run(text.len(), &Style::default(), false, look, None)
        };
        let text = SharedString::from(text.replace(['\n', '\r'], " "));
        self.window.text_system().shape_line(text, px(look.size), &[run], None)
    }

    fn text_run(
        &self,
        len: usize,
        style: &Style,
        is_syntax: bool,
        look: Look,
        token: Option<Token>,
    ) -> TextRun {
        let is_source = self.input.view == ViewKind::Source;
        let is_code = look.is_code || style.code || style.key;
        let tone = match token {
            Some(token) => token_color(&self.palette, token),
            None if is_syntax => self.palette.muted,
            None if style.link.is_some() => self.palette.accent,
            None if is_source && look.bold => self.palette.accent,
            None => look.color,
        };
        let done = self.is_done_task() && !is_source;
        let tone = if done && token.is_none() { self.palette.muted } else { tone };
        let background = if style.highlight {
            Some(color(self.palette.highlight))
        } else if (style.code || style.key) && !look.is_code {
            Some(color(self.palette.surface))
        } else {
            None
        };
        let line = |thickness| UnderlineStyle {
            thickness: px(thickness),
            color: Some(color(tone)),
            wavy: false,
        };
        TextRun {
            len,
            font: Font {
                weight: if look.bold || style.bold {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::NORMAL
                },
                style: if style.italic { FontStyle::Italic } else { FontStyle::Normal },
                features: if is_code {
                    // Every character keeps its own shape and place.
                    FontFeatures::disable_ligatures()
                } else {
                    FontFeatures::default()
                },
                ..font(if is_code { CODE_FONT } else { TEXT_FONT })
            },
            color: color(tone),
            background_color: background,
            underline: (style.underline || (style.link.is_some() && !style.superscript))
                .then(|| line(1.0)),
            strikethrough: (style.strike || done)
                .then(|| StrikethroughStyle { thickness: px(1.0), color: Some(color(tone)) }),
        }
    }

    fn is_done_task(&self) -> bool {
        let last = self.input.block.containers.last();
        matches!(last, Some(Container::Item { marker: Marker::Task { checked: true, .. }, .. }))
    }

    /// Lays out projected text, wrapped to `width`.
    fn text_box(
        &mut self,
        projection: Projection,
        tokens: Vec<(Range<usize>, Token)>,
        look: Look,
        origin: Point<Pixels>,
        width: f32,
    ) -> TextBox {
        let mut lines = vec![];
        let mut top = 0.0;
        let mut start = 0;
        let mut run = 0;
        let mut token = 0;
        for paragraph in projection.text.split('\n') {
            let range = start..start + paragraph.len();
            while projection.runs.get(run).is_some_and(|run| run.range.end <= range.start) {
                run += 1;
            }
            while tokens.get(token).is_some_and(|(token, _)| token.end <= range.start) {
                token += 1;
            }
            let pieces = self.shape(
                &projection.text,
                range.clone(),
                &projection.runs[run..],
                &tokens[token..],
                look,
                width,
            );
            for line in break_lines(paragraph, start, pieces, width, look) {
                let line = Line { top, ..line };
                top += line.height;
                lines.push(line);
            }
            start = range.end + 1;
        }
        TextBox { origin, width, height: top, lines, projection, text_size: look.size }
    }

    /// Shapes one paragraph as pieces that each have a single text size.
    fn shape(
        &mut self,
        text: &str,
        range: Range<usize>,
        runs: &[Run],
        tokens: &[(Range<usize>, Token)],
        look: Look,
        width: f32,
    ) -> Vec<Piece> {
        let mut pieces: Vec<Piece> = vec![];
        let mut pending: Vec<TextRun> = vec![];
        let mut pending_range = range.start..range.start;
        let mut pending_metrics = (look.size, 0.0);
        let mut tokens = tokens.iter().peekable();
        for run in runs.iter().take_while(|run| run.range.start < range.end) {
            let part = run.range.start.max(range.start)..run.range.end.min(range.end);
            if part.is_empty() {
                continue;
            }
            if let RunKind::Object(object) = &run.kind {
                self.flush(text, &mut pending, &pending_range, pending_metrics, &mut pieces);
                let content = self.object(object, look, width);
                let width = match &content {
                    Content::Text(shaped) => shaped.width.into(),
                    Content::Picture(drawn) => drawn.width,
                };
                pieces.push(Piece {
                    shown: part.clone(),
                    #[cfg(test)]
                    shaped_from: part.clone(),
                    x: 0.0,
                    width,
                    raise: 0.0,
                    content,
                });
                pending_range = part.end..part.end;
                continue;
            }
            let metrics = run_metrics(&run.style, look);
            if metrics != pending_metrics {
                self.flush(text, &mut pending, &pending_range, pending_metrics, &mut pieces);
                pending_range = part.start..part.start;
                pending_metrics = metrics;
            }
            let is_syntax = run.kind == RunKind::Syntax;
            let mut at = part.start;
            while at < part.end {
                if at >= piece_end(text, pending_range.start) {
                    self.flush(text, &mut pending, &pending_range, pending_metrics, &mut pieces);
                    pending_range = at..at;
                }
                let stop = piece_end(text, pending_range.start).min(part.end);
                while tokens.peek().is_some_and(|(token, _)| token.end <= at) {
                    tokens.next();
                }
                let (end, token) = match tokens.peek() {
                    Some((token, kind)) if token.start <= at => (token.end.min(stop), Some(*kind)),
                    Some((token, _)) => (token.start.min(stop), None),
                    None => (stop, None),
                };
                pending.push(self.text_run(end - at, &run.style, is_syntax, look, token));
                at = end;
                pending_range.end = at;
            }
        }
        self.flush(text, &mut pending, &pending_range, pending_metrics, &mut pieces);
        pieces
    }

    fn flush(
        &self,
        text: &str,
        runs: &mut Vec<TextRun>,
        range: &Range<usize>,
        (size, raise): (f32, f32),
        pieces: &mut Vec<Piece>,
    ) {
        if range.is_empty() || runs.is_empty() {
            return;
        }
        let part = SharedString::from(text[range.clone()].to_owned());
        let shaped = self.window.text_system().shape_line(part, px(size), runs, None);
        runs.clear();
        pieces.push(Piece {
            shown: range.clone(),
            #[cfg(test)]
            shaped_from: range.clone(),
            x: 0.0,
            width: shaped.width.into(),
            raise,
            content: Content::Text(Box::new(shaped)),
        });
    }

    /// An inline picture, or text in its place.
    fn object(&mut self, object: &Object, look: Look, width: f32) -> Content {
        let scale = look.size / 16.0;
        let (state, fallback) = match object {
            Object::Math { tex, display } => {
                let figure = Figure::Math { tex: tex.clone(), display: *display };
                (self.media.figure(&figure, self.window.scale_factor()), tex.clone())
            }
            Object::Image { url, alt } => {
                let name = if alt.is_empty() { url } else { alt };
                let state = match ImageLocation::new(url, self.input.folder) {
                    Some(location) => self.media.image(&location),
                    None => Some(State::Failed(String::new())),
                };
                match state {
                    Some(state) => (state, format!("[image: {name}]")),
                    None => {
                        (State::Failed(String::new()), format!("[remote image not loaded: {name}]"))
                    }
                }
            }
        };
        match state {
            State::Ready(drawn) => {
                let scale = if matches!(object, Object::Math { .. }) { scale } else { 1.0 };
                let fit = (width / (drawn.width * scale)).min(1.0) * scale;
                Content::Picture(Drawn {
                    width: drawn.width * fit,
                    height: drawn.height * fit,
                    depth: drawn.depth * fit,
                    ..drawn
                })
            }
            _ => Content::Text(Box::new(self.label(
                &fallback,
                Look { size: look.size * 0.875, color: self.palette.muted, ..look },
            ))),
        }
    }
}

impl Line {
    fn width(&self) -> f32 {
        self.pieces.last().map_or(0.0, |piece| piece.x + piece.width)
    }
}

impl TextBox {
    fn align(&mut self, align: Align, width: f32) {
        for line in &mut self.lines {
            let room = (width - line.width()).max(0.0);
            line.left = match align {
                Align::Left => 0.0,
                Align::Center => room / 2.0,
                Align::Right => room,
            };
        }
    }
}

/// The text size and raise of a run.
fn run_metrics(style: &Style, look: Look) -> (f32, f32) {
    if style.superscript {
        (look.size * 0.75, look.size * 0.35)
    } else if style.subscript {
        (look.size * 0.75, look.size * -0.15)
    } else if (style.code || style.key) && !look.is_code {
        (look.size * 0.9, 0.0)
    } else {
        (look.size, 0.0)
    }
}

/// Where a piece that starts at `start` has to end: after a space if there is
/// one, and never inside a character.
fn piece_end(text: &str, start: usize) -> usize {
    let limit = start + LONGEST_PIECE;
    if limit >= text.len() {
        return text.len();
    }
    let part = &text[start..text.floor_char_boundary(limit)];
    if let Some(space) = part.rfind(' ') {
        return start + space + 1;
    }
    // The last character may continue behind the limit.
    let last = part.grapheme_indices(true).next_back().map_or(0, |(at, _)| at);
    start + if last > 0 { last } else { part.len() }
}

/// Splits shaped pieces into lines and aligns them on a baseline.
fn break_lines(text: &str, start: usize, pieces: Vec<Piece>, width: f32, look: Look) -> Vec<Line> {
    let mut x = vec![0.0; text.len() + 1];
    let mut at = 0.0;
    for piece in &pieces {
        let range = piece.shown.start - start..piece.shown.end - start;
        match &piece.content {
            Content::Text(shaped) if !piece.is_label(text, start) => {
                let mut next = range.start;
                for glyph in shaped.runs.iter().flat_map(|run| &run.glyphs) {
                    let index = range.start + glyph.index;
                    for position in x.iter_mut().take(index + 1).skip(next) {
                        *position = at + f32::from(glyph.position.x);
                    }
                    next = next.max(index + 1);
                }
                for position in x.iter_mut().take(range.end).skip(next) {
                    *position = at + piece.width;
                }
            }
            _ => x[range.clone()].fill(at),
        }
        at += piece.width;
    }
    x[text.len()] = at;

    let mut pieces = pieces.into_iter();
    let mut next = pieces.next();
    let mut lines = vec![];
    for range in wrap(text, &x, width) {
        let range = range.start + start..range.end + start;
        let mut line_pieces = vec![];
        let mut left = 0.0;
        while let Some(mut piece) = next.take_if(|piece| piece.shown.start < range.end) {
            if piece.shown.end > range.end
                && let Content::Text(shaped) = &piece.content
            {
                let (head, tail) = shaped.split_at(range.end - piece.shown.start);
                let rest = Piece {
                    shown: range.end..piece.shown.end,
                    #[cfg(test)]
                    shaped_from: piece.shaped_from.clone(),
                    x: 0.0,
                    width: tail.width.into(),
                    raise: piece.raise,
                    content: Content::Text(Box::new(tail)),
                };
                piece.shown.end = range.end;
                piece.width = head.width.into();
                piece.content = Content::Text(Box::new(head));
                piece.x = left;
                line_pieces.push(piece);
                next = Some(rest);
                break;
            }
            piece.x = left;
            left += piece.width;
            line_pieces.push(piece);
            next = pieces.next();
        }
        lines.push(measured(range, line_pieces, look));
    }
    lines
}

/// Finds a line height and baseline that fit all pieces.
fn measured(shown: Range<usize>, pieces: Vec<Piece>, look: Look) -> Line {
    let height = look.size * look.line_height;
    // Text sits a little below the middle of its line.
    let mut above = height / 2.0 + look.size * 0.36;
    let mut below = height - above;
    for piece in &pieces {
        if let Content::Picture(drawn) = &piece.content {
            above = above.max(drawn.height - drawn.depth + 3.0);
            below = below.max(drawn.depth + 3.0);
        }
    }
    Line { shown, top: 0.0, left: 0.0, height: above + below, baseline: above, pieces }
}

impl Piece {
    /// Whether this is replacement text for an object.
    fn is_label(&self, text: &str, start: usize) -> bool {
        &text[self.shown.start - start..self.shown.end - start] == "\u{FFFC}"
    }
}

/// Gives columns their natural width, or shrinks the wide ones to fit.
fn column_widths(natural: &[f32], available: f32) -> Vec<f32> {
    let wanted: Vec<f32> = natural.iter().map(|width| width + 2.0 * CELL_PADDING + 2.0).collect();
    let total: f32 = wanted.iter().sum();
    if total <= available {
        return wanted.into_iter().map(|width| width.max(56.0)).collect();
    }
    let fair = available / wanted.len() as f32;
    let narrow: f32 = wanted.iter().filter(|&&width| width <= fair).sum();
    let wide: f32 = wanted.iter().filter(|&&width| width > fair).sum();
    let factor = (available - narrow) / wide;
    wanted
        .into_iter()
        .map(|width| if width <= fair { width } else { (width * factor).max(56.0) })
        .collect()
}

fn callout_label(callout: Callout) -> &'static str {
    match callout {
        Callout::Note => "Note",
        Callout::Tip => "Tip",
        Callout::Important => "Important",
        Callout::Warning => "Warning",
        Callout::Caution => "Caution",
    }
}

/// The content of a code or math block without its fences.
pub fn body_text(block: &Block, source: &str) -> Option<String> {
    let (BlockKind::Code { body, .. } | BlockKind::Math { body }) = &block.kind else {
        return None;
    };
    Some(Projection::part(block, source, body.clone(), &Reveal::Nothing).text)
}

fn is_comment(source: &str) -> bool {
    let source = source.trim();
    source.starts_with("<!--") && source.ends_with("-->")
}

fn bounds(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
    Bounds { origin: point(px(x), px(y)), size: Size { width: px(width), height: px(height) } }
}

#[cfg(test)]
#[path = "block_layout_tests.rs"]
mod tests;
