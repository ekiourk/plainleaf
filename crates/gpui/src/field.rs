//! A one-line text input.

use std::ops::Range;

use gpui::{
    App, Bounds, ClipboardItem, Context, ElementInputHandler, Entity, EntityInputHandler,
    EventEmitter, FocusHandle, Focusable, MouseButton, MouseDownEvent, Pixels, Point, Role,
    ShapedLine, SharedString, TextRun, UTF16Selection, Window, canvas, div, fill, point,
    prelude::*, px, size,
};
use plainleaf_core::{Document, EditKind, Selection, Text, Transaction};

use crate::{
    block_layout::closest_index,
    colors::color,
    keys::{
        Backspace, Copy, Cut, Delete, DeleteWordLeft, DeleteWordRight, Motion, Move, Paste, Redo,
        SelectAll, Undo,
    },
    media::Media,
};

const TEXT_SIZE: f32 = 13.0;
const HEIGHT: f32 = 20.0;

pub struct FieldChanged;

pub struct Field {
    document: Document,
    label: SharedString,
    media: Entity<Media>,
    focus: FocusHandle,
    line: Option<ShapedLine>,
    bounds: Bounds<Pixels>,
    scroll: Pixels,
}

impl EventEmitter<FieldChanged> for Field {}

impl Focusable for Field {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Field {
    pub fn new(
        label: impl Into<SharedString>,
        media: Entity<Media>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            document: Document::new(""),
            label: label.into(),
            media,
            focus: cx.focus_handle().tab_stop(true),
            line: None,
            bounds: Bounds::default(),
            scroll: px(0.0),
        }
    }

    pub fn text(&self) -> &str {
        self.document.text().as_str()
    }

    pub fn set_text(&mut self, text: &str, cx: &mut Context<Self>) {
        self.document = Document::new(text);
        self.changed(cx);
    }

    pub fn select_all_text(&mut self, cx: &mut Context<Self>) {
        self.document.select(Selection::new(0, self.document.text().len()));
        cx.notify();
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        cx.emit(FieldChanged);
        cx.notify();
    }

    fn insert(&mut self, text: &str, kind: EditKind, cx: &mut Context<Self>) {
        self.document.insert(&text.replace(['\r', '\n'], " "), kind);
        self.changed(cx);
    }

    fn target(&self, motion: Motion) -> usize {
        let (text, head) = (self.document.text(), self.document.selection().head);
        match motion {
            Motion::Left => text.prev_grapheme(head),
            Motion::Right => text.next_grapheme(head),
            Motion::WordLeft => text.prev_word(head),
            Motion::WordRight => text.next_word(head),
            Motion::Up | Motion::PageUp | Motion::LineStart | Motion::DocumentStart => 0,
            Motion::Down | Motion::PageDown | Motion::LineEnd | Motion::DocumentEnd => text.len(),
        }
    }

    fn move_caret(&mut self, action: &Move, _: &mut Window, cx: &mut Context<Self>) {
        let selection = self.document.selection();
        let at = match action.motion {
            Motion::Left if !action.extend && !selection.is_empty() => selection.range().start,
            Motion::Right if !action.extend && !selection.is_empty() => selection.range().end,
            motion => self.target(motion),
        };
        let anchor = if action.extend { selection.anchor } else { at };
        self.document.select(Selection::new(anchor, at));
        cx.notify();
    }

    fn delete(&mut self, motion: Motion, cx: &mut Context<Self>) {
        let selection = self.document.selection();
        let range = if selection.is_empty() {
            let target = self.target(motion);
            target.min(selection.head)..target.max(selection.head)
        } else {
            selection.range()
        };
        if !range.is_empty() {
            let caret = Selection::caret(range.start);
            self.document.apply(Transaction::replace(range, "").select(caret), EditKind::Deleting);
            self.changed(cx);
        }
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        let range = self.document.selection().range();
        if !range.is_empty() {
            let text = self.document.text().slice(range).to_owned();
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
        let at = self.index_at(event.position);
        let selection = match event.click_count {
            0 | 1 if event.modifiers.shift => Selection::new(self.document.selection().anchor, at),
            0 | 1 => Selection::caret(at),
            2 => {
                let word = self.document.text().word_at(at);
                Selection::new(word.start, word.end)
            }
            _ => Selection::new(0, self.document.text().len()),
        };
        self.document.select(selection);
        cx.notify();
    }

    fn index_at(&self, position: Point<Pixels>) -> usize {
        let x = position.x - self.bounds.left() + self.scroll;
        let index = self.line.as_ref().map_or(0, |line| closest_index(line, x));
        self.document.text().clip(index)
    }

    fn arrange(&mut self, bounds: Bounds<Pixels>, window: &Window, cx: &App) {
        let palette = &self.media.read(cx).palette;
        let text = SharedString::from(self.text().to_owned());
        let run = TextRun {
            len: text.len(),
            font: window.text_style().font(),
            color: color(palette.text),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let line = window.text_system().shape_line(text, px(TEXT_SIZE), &[run], None);
        let caret = line.x_for_index(self.document.selection().head);
        let width = bounds.size.width - px(2.0);
        self.scroll = self.scroll.min(caret).max(caret - width).max(px(0.0));
        self.line = Some(line);
        self.bounds = bounds;
    }

    fn paint(&self, window: &mut Window, cx: &mut App) {
        let Some(line) = &self.line else { return };
        let palette = self.media.read(cx).palette.clone();
        let origin = self.bounds.origin - point(self.scroll, px(0.0));
        let at = |index| origin + point(line.x_for_index(index), px(0.0));
        let selection = self.document.selection();
        if !selection.is_empty() {
            let range = selection.range();
            let end = at(range.end) + point(px(0.0), px(HEIGHT));
            let area = Bounds::from_corners(at(range.start), end);
            window.paint_quad(fill(area, color(palette.selection)));
        }
        // A glyph that can't be drawn is skipped.
        let _ = line.paint(origin, px(HEIGHT), gpui::TextAlign::Left, None, window, cx);
        if self.focus.is_focused(window) && selection.is_empty() {
            let caret = Bounds::new(at(selection.head), size(px(1.5), px(HEIGHT)));
            window.paint_quad(fill(caret, color(palette.accent)));
        }
    }

    fn to_utf16(&self, range: Range<usize>) -> Range<usize> {
        let text = self.document.text();
        text.to_utf16(range.start)..text.to_utf16(range.end)
    }

    fn from_utf16(&self, range: Range<usize>) -> Range<usize> {
        let text = self.document.text();
        text.from_utf16(range.start)..text.from_utf16(range.end)
    }
}

impl EntityInputHandler for Field {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.from_utf16(range);
        adjusted.replace(self.to_utf16(range.clone()));
        Some(self.document.text().slice(range).to_owned())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let selection = self.document.selection();
        let reversed = selection.head < selection.anchor;
        Some(UTF16Selection { range: self.to_utf16(selection.range()), reversed })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.document.composing().map(|range| self.to_utf16(range))
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.document.finish_composition();
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if range.is_none() && self.document.composing().is_some() {
            self.document.commit_composition(text);
            self.changed(cx);
            return;
        }
        if let Some(range) = range {
            let range = self.from_utf16(range);
            self.document.select(Selection::new(range.start, range.end));
        }
        self.insert(text, EditKind::Typing, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range.map(|range| self.from_utf16(range));
        let inserted = Text::new(text);
        let selected =
            selected.map(|range| inserted.from_utf16(range.start)..inserted.from_utf16(range.end));
        self.document.compose(range, text, selected);
        self.changed(cx);
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let range = self.from_utf16(range);
        let x = self.line.as_ref()?.x_for_index(range.start) - self.scroll;
        let origin = self.bounds.origin + point(x, px(0.0));
        Some(Bounds::new(origin, size(px(1.5), px(HEIGHT))))
    }

    fn character_index_for_point(
        &mut self,
        position: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.document.text().to_utf16(self.index_at(position)))
    }
}

impl Render for Field {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = self.media.read(cx).palette.clone();
        let is_focused = self.focus.is_focused(window);
        let (this, painted) = (cx.entity(), cx.entity());
        let content = canvas(
            move |bounds, window, cx| {
                this.update(cx, |field, cx| field.arrange(bounds, window, cx));
            },
            move |bounds, (), window, cx| {
                let focus = painted.read(cx).focus.clone();
                let input = ElementInputHandler::new(bounds, painted.clone());
                window.handle_input(&focus, input, cx);
                let mask = gpui::ContentMask { bounds, ..Default::default() };
                window.with_content_mask(Some(mask), |window| {
                    painted.update(cx, |field, cx| field.paint(window, cx));
                });
            },
        );
        div()
            .id(self.label.clone())
            .role(Role::TextInput)
            .aria_label(self.label.clone())
            .aria_value(self.text().to_owned())
            .key_context("Field")
            .track_focus(&self.focus)
            .cursor_text()
            .relative()
            .w(px(220.0))
            .px_2()
            .py(px(3.0))
            .rounded_md()
            .border_1()
            .border_color(color(if is_focused { palette.accent } else { palette.border }))
            .bg(color(palette.background))
            .on_action(cx.listener(Self::move_caret))
            .on_action(cx.listener(|field, _: &Backspace, _, cx| field.delete(Motion::Left, cx)))
            .on_action(cx.listener(|field, _: &Delete, _, cx| field.delete(Motion::Right, cx)))
            .on_action(cx.listener(|field, _: &DeleteWordLeft, _, cx| {
                field.delete(Motion::WordLeft, cx);
            }))
            .on_action(cx.listener(|field, _: &DeleteWordRight, _, cx| {
                field.delete(Motion::WordRight, cx);
            }))
            .on_action(cx.listener(|field, _: &SelectAll, _, cx| field.select_all_text(cx)))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(|field, _: &Cut, window, cx| {
                field.copy(&Copy, window, cx);
                if !field.document.selection().is_empty() {
                    field.insert("", EditKind::Command, cx);
                }
            }))
            .on_action(cx.listener(|field, _: &Paste, _, cx| {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    field.insert(&text, EditKind::Command, cx);
                }
            }))
            .on_action(cx.listener(|field, _: &Undo, _, cx| {
                field.document.undo();
                field.changed(cx);
            }))
            .on_action(cx.listener(|field, _: &Redo, _, cx| {
                field.document.redo();
                field.changed(cx);
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .child(content.h(px(HEIGHT)).w_full())
            .when(self.text().is_empty(), |field| {
                field.child(
                    div()
                        .absolute()
                        .left(px(10.0))
                        .top(px(4.0))
                        .text_size(px(TEXT_SIZE))
                        .text_color(color(palette.muted))
                        .child(self.label.clone()),
                )
            })
    }
}
