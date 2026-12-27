//! One view of a document: its source, or the formatted text.

use std::{collections::HashMap, ops::Range, path::PathBuf, rc::Rc, time::Duration};

use gpui::{
    App, Bounds, ClipboardItem, Context, Element, ElementId, ElementInputHandler, Entity,
    EntityInputHandler, EventEmitter, FocusHandle, Focusable, GlobalElementId, Hitbox,
    HitboxBehavior, InspectorElementId, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, Role, ScrollWheelEvent, Subscription, Task, UTF16Selection,
    Window, anchored, deferred, div, fill, point, prelude::*, px, quad, relative, size,
};
use plainleaf_app::{
    editing::{self, Mode},
    session::Session,
};
use plainleaf_core::{
    BlockId, BlockKind, DisplayDocument, Document, EditKind, Reveal, Selection, Text, Transaction,
};

use crate::{
    block_layout::{BlockInput, BlockLayout, Control, ViewKind, body_text},
    colors::{color, faded},
    keys::{
        Backspace, Copy, Cut, Delete, DeleteWordLeft, DeleteWordRight, Dismiss, Format, Indent,
        Motion, Move, Newline, Outdent, Paste, Redo, SelectAll, Undo,
    },
    media::Media,
    slash,
};

const TOP: f32 = 28.0;
const BOTTOM: f32 = 96.0;
const SIDE: f32 = 36.0;
/// The widest text column, in multiples of the text size.
const COLUMN: f32 = 47.0;
/// How close the caret may get to the top and bottom.
const MARGIN: f32 = 24.0;
const SCROLLBAR: f32 = 12.0;
const LAYOUTS: usize = 400;
const BLINK: Duration = Duration::from_millis(530);
/// How often to look for work that ran out of time.
const POLL: Duration = Duration::from_millis(500);

#[derive(Clone, Debug, PartialEq)]
pub enum EditorEvent {
    /// The user moved this view.
    Scrolled,
    OpenLink(String),
}

/// The top of the view, as a block and the part of it that's scrolled away.
#[derive(Clone, Copy, Debug, Default, PartialEq, PartialOrd)]
pub struct Position {
    pub block: usize,
    pub fraction: f32,
}

#[derive(Clone, Copy)]
struct Anchor {
    index: usize,
    id: Option<BlockId>,
    /// Pixels between the top of the block and the top of the view.
    offset: f32,
}

#[derive(PartialEq)]
struct LayoutKey {
    reveal: Reveal,
    is_gap: bool,
    first_line: usize,
    width: f32,
    text_size: f32,
}

struct Cached {
    key: LayoutKey,
    layout: Rc<BlockLayout>,
}

#[derive(Clone)]
struct Placed {
    index: usize,
    start: usize,
    end: usize,
    origin: Point<Pixels>,
    layout: Rc<BlockLayout>,
}

#[derive(Clone, Copy, PartialEq)]
enum Unit {
    Character,
    Word,
    Line,
}

struct Drag {
    /// What the first click selected.
    origin: Range<usize>,
    unit: Unit,
    /// The caret keeps its revealed syntax while the mouse is down, so the
    /// text doesn't move under the pointer.
    reveal_at: Option<usize>,
}

struct SlashMenu {
    query: Range<usize>,
    selected: usize,
}

pub struct Editor {
    pub document: Entity<Session>,
    pub media: Entity<Media>,
    pub focus: FocusHandle,
    view: ViewKind,
    text_size: f32,
    anchor: Anchor,
    follow_caret: bool,
    /// Whether the last scroll came from this view.
    leads: bool,
    reported: Position,
    layouts: HashMap<BlockId, Cached>,
    placed: Vec<Placed>,
    bounds: Bounds<Pixels>,
    goal_x: Option<f32>,
    drag: Option<Drag>,
    scrollbar_grab: Option<Pixels>,
    menu: Option<SlashMenu>,
    dismissed_menu: Option<usize>,
    matches: Vec<Range<usize>>,
    caret_on: bool,
    blink: Option<Task<()>>,
    poll: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<EditorEvent> for Editor {}

impl Focusable for Editor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Editor {
    pub fn new(
        document: Entity<Session>,
        media: Entity<Media>,
        view: ViewKind,
        text_size: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        let subscriptions = vec![
            cx.observe(&document, |_, _, cx| cx.notify()),
            cx.observe(&media, |editor, _, cx| {
                editor.layouts.retain(|_, cached| !cached.layout.is_waiting);
                cx.notify();
            }),
            cx.on_focus(&focus, window, |editor, _, cx| editor.restart_blink(cx)),
            cx.on_blur(&focus, window, |editor, _, cx| {
                editor.blink = None;
                editor.menu = None;
                cx.notify();
            }),
        ];
        Self {
            document,
            media,
            focus,
            view,
            text_size,
            anchor: Anchor { index: 0, id: None, offset: -TOP },
            follow_caret: false,
            leads: false,
            reported: Position::default(),
            layouts: HashMap::new(),
            placed: vec![],
            bounds: Bounds::default(),
            goal_x: None,
            drag: None,
            scrollbar_grab: None,
            menu: None,
            dismissed_menu: None,
            matches: vec![],
            caret_on: true,
            blink: None,
            poll: None,
            _subscriptions: subscriptions,
        }
    }

    pub fn view(&self) -> ViewKind {
        self.view
    }

    pub fn set_text_size(&mut self, text_size: f32, cx: &mut Context<Self>) {
        self.text_size = text_size;
        cx.notify();
    }

    /// Forgets all layouts, after the theme or the document's folder changed.
    pub fn restyle(&mut self, cx: &mut Context<Self>) {
        self.layouts.clear();
        cx.notify();
    }

    pub fn set_matches(&mut self, matches: Vec<Range<usize>>, cx: &mut Context<Self>) {
        self.matches = matches;
        cx.notify();
    }

    pub fn position(&self) -> Position {
        let height = self.placed.first().map_or(0.0, |placed| placed.layout.height);
        let fraction = if height > 0.0 { self.anchor.offset / height } else { 0.0 };
        Position { block: self.anchor.index, fraction }
    }

    /// Follows another view of the same document.
    pub fn set_position(&mut self, position: Position, window: &Window, cx: &mut Context<Self>) {
        let count = self.document.read(cx).buffer.display().len();
        let index = position.block.min(count.saturating_sub(1));
        let height = self.layout(index, window, cx).height;
        let offset =
            if index == 0 && position.fraction <= 0.0 { -TOP } else { position.fraction * height };
        self.anchor = Anchor { index, id: self.block_id(index, cx), offset };
        self.leads = false;
        self.follow_caret = false;
        cx.notify();
    }

    /// Selects a range and scrolls to it.
    pub fn select(&mut self, selection: Selection, window: &Window, cx: &mut Context<Self>) {
        self.document.update(cx, |session, cx| {
            session.buffer.edit(|document| document.select(selection));
            cx.notify();
        });
        self.goal_x = None;
        self.follow(cx);
        window.notify_text_selection_changed(&self.focus);
    }

    /// Scrolls so that `offset` is at the top.
    pub fn scroll_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        let index = self.document.read(cx).buffer.display().block_at(offset);
        self.anchor = Anchor { index, id: self.block_id(index, cx), offset: -TOP / 2.0 };
        self.leads = true;
        self.follow_caret = false;
        cx.notify();
    }

    /// The caret for an offset, in window coordinates. `None` if it's not on
    /// screen.
    pub fn caret_bounds(&self, offset: usize, cx: &App) -> Option<Bounds<Pixels>> {
        let index = self.document.read(cx).buffer.display().block_at(offset);
        let placed = self.placed.iter().find(|placed| placed.index == index)?;
        let caret = placed.layout.caret(offset - placed.start);
        let origin = placed.origin + point(px(caret.x), px(caret.top));
        Some(Bounds::new(origin, size(px(1.5), px(caret.height))))
    }

    pub fn format(&mut self, format: Format, window: &mut Window, cx: &mut Context<Self>) {
        self.change(EditKind::Command, window, cx, |document, view| {
            Some(formatted(format, document, view)?)
        });
    }

    fn mode(&self) -> Mode {
        if self.view == ViewKind::Source { Mode::Source } else { Mode::Visual }
    }

    fn text(&self, cx: &App) -> Text {
        self.document.read(cx).buffer.document().text().clone()
    }

    fn selection(&self, cx: &App) -> Selection {
        self.document.read(cx).buffer.document().selection()
    }

    fn block_id(&self, index: usize, cx: &App) -> Option<BlockId> {
        let display = self.document.read(cx).buffer.display();
        (index < display.len()).then(|| display.id(index))
    }

    /// Plans an edit and applies it. Does nothing in the preview.
    fn change(
        &mut self,
        kind: EditKind,
        window: &mut Window,
        cx: &mut Context<Self>,
        plan: impl FnOnce(&Document, &DisplayDocument) -> Option<Transaction>,
    ) {
        if self.view == ViewKind::Preview {
            return;
        }
        let is_changed = self.document.update(cx, |session, cx| {
            let buffer = &mut session.buffer;
            let Some(transaction) = plan(buffer.document(), buffer.display()) else {
                return false;
            };
            buffer.edit(|document| document.apply(transaction, kind));
            cx.notify();
            true
        });
        if is_changed {
            self.changed(window, cx);
        }
    }

    fn changed(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.follow(cx);
        self.update_menu(cx);
        window.notify_text_input_changed(&self.focus);
    }

    fn follow(&mut self, cx: &mut Context<Self>) {
        self.follow_caret = true;
        self.leads = true;
        self.restart_blink(cx);
    }

    fn restart_blink(&mut self, cx: &mut Context<Self>) {
        self.caret_on = true;
        self.blink = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(BLINK).await;
                let blinked = this.update(cx, |editor, cx| {
                    editor.caret_on = !editor.caret_on;
                    cx.notify();
                });
                if blinked.is_err() {
                    return;
                }
            }
        }));
        cx.notify();
    }

    // Layout

    fn column(&self) -> (f32, f32) {
        let width = f32::from(self.bounds.size.width);
        if self.view == ViewKind::Source {
            return (0.0, (width - SCROLLBAR).max(80.0));
        }
        let side = SIDE.min(width * 0.06);
        let column = (width - 2.0 * side).min(COLUMN * self.text_size).max(80.0);
        (((width - column) / 2.0).max(0.0), column)
    }

    /// Whether a blank line is only the space between two blocks.
    fn is_gap(&self, display: &DisplayDocument, index: usize) -> bool {
        let is_blank = |index: usize| display.block(index).kind == BlockKind::Blank;
        self.view != ViewKind::Source
            && index > 0
            && index + 1 < display.len()
            && is_blank(index)
            && !is_blank(index - 1)
            && !is_blank(index + 1)
    }

    fn layout(&mut self, index: usize, window: &Window, cx: &mut App) -> Rc<BlockLayout> {
        let session = self.document.read(cx);
        let display = session.buffer.display();
        let text = session.buffer.document().text().clone();
        let head = session.buffer.document().selection().head;
        let folder: Option<PathBuf> =
            session.path().and_then(|path| path.parent()).map(PathBuf::from);
        let block = display.block(index).clone();
        let range = display.range(index);
        let id = display.id(index);

        let reveal_at = match &self.drag {
            Some(drag) => drag.reveal_at,
            None => (self.focus.is_focused(window)).then_some(head),
        };
        let reveal = match reveal_at {
            Some(at) if self.view == ViewKind::Visual && display.block_at(at) == index => {
                Reveal::Touching(at - range.start..at - range.start)
            }
            _ => Reveal::Nothing,
        };
        let first_line = if self.view == ViewKind::Source { text.line_at(range.start) } else { 0 };
        let key = LayoutKey {
            reveal: reveal.clone(),
            is_gap: self.is_gap(display, index),
            first_line,
            width: self.column().1,
            text_size: self.text_size,
        };
        if let Some(cached) = self.layouts.get(&id).filter(|cached| cached.key == key) {
            return cached.layout.clone();
        }
        let input = BlockInput {
            block: &block,
            source: text.slice(range),
            view: self.view,
            reveal,
            width: key.width,
            text_size: key.text_size,
            is_gap: key.is_gap,
            first_line,
            folder: folder.as_deref(),
        };
        let layout =
            Rc::new(self.media.update(cx, |media, _| BlockLayout::new(&input, media, window)));
        self.layouts.insert(id, Cached { key, layout: layout.clone() });
        layout
    }

    /// Decides which blocks are on screen and where.
    fn arrange(&mut self, bounds: Bounds<Pixels>, window: &Window, cx: &mut Context<Self>) {
        self.bounds = bounds;
        let count = self.document.read(cx).buffer.display().len();
        self.placed.clear();
        if count == 0 {
            return;
        }
        self.find_anchor(count, cx);
        if std::mem::take(&mut self.follow_caret) {
            self.scroll_to_caret(window, cx);
        }
        self.settle_anchor(count, window, cx);
        let bottom = self.place(count, window, cx);
        let missing = f32::from(bounds.size.height) - bottom;
        let is_at_top = self.anchor.index == 0 && self.anchor.offset <= -TOP;
        if missing > 0.0 && !is_at_top {
            self.anchor.offset -= missing;
            self.settle_anchor(count, window, cx);
            self.place(count, window, cx);
        }
        self.anchor.id = self.block_id(self.anchor.index, cx);
        self.trim_layouts(cx);
        self.wait_for_media(cx);

        let position = self.position();
        if position != self.reported {
            self.reported = position;
            if self.leads {
                cx.emit(EditorEvent::Scrolled);
            }
        }
    }

    /// Finds the anchored block again after blocks were added or removed.
    fn find_anchor(&mut self, count: usize, cx: &App) {
        let display = self.document.read(cx).buffer.display();
        let index = self.anchor.index.min(count - 1);
        if let Some(id) = self.anchor.id
            && display.id(index) != id
            && let Some(found) = (0..count).find(|&index| display.id(index) == id)
        {
            self.anchor.index = found;
        } else {
            self.anchor.index = index;
        }
    }

    /// Moves the anchor to the block at the top of the view.
    fn settle_anchor(&mut self, count: usize, window: &Window, cx: &mut Context<Self>) {
        while self.anchor.offset < 0.0 && self.anchor.index > 0 {
            self.anchor.index -= 1;
            self.anchor.offset += self.layout(self.anchor.index, window, cx).height;
        }
        self.anchor.offset = self.anchor.offset.max(-TOP);
        while self.anchor.index + 1 < count {
            let height = self.layout(self.anchor.index, window, cx).height;
            if self.anchor.offset < height {
                break;
            }
            self.anchor.offset -= height;
            self.anchor.index += 1;
        }
    }

    /// Places blocks from the anchor down. Returns where the content ends if
    /// the last block fits, or the end of the view.
    fn place(&mut self, count: usize, window: &Window, cx: &mut Context<Self>) -> f32 {
        self.placed.clear();
        let height = f32::from(self.bounds.size.height);
        let left = self.column().0;
        let mut top = -self.anchor.offset;
        for index in self.anchor.index..count {
            if top >= height {
                return height;
            }
            let layout = self.layout(index, window, cx);
            let range = self.document.read(cx).buffer.display().range(index);
            let origin = self.bounds.origin + point(px(left), px(top));
            top += layout.height;
            self.placed.push(Placed { index, start: range.start, end: range.end, origin, layout });
        }
        (top + BOTTOM).min(height)
    }

    fn scroll_to_caret(&mut self, window: &Window, cx: &mut Context<Self>) {
        let head = self.selection(cx).head;
        let display = self.document.read(cx).buffer.display();
        let index = display.block_at(head);
        let start = display.range(index).start;
        let height = f32::from(self.bounds.size.height);
        let caret = self.layout(index, window, cx).caret(head - start);
        let margin = MARGIN.min(height / 4.0);

        let mut top = -self.anchor.offset;
        for above in self.anchor.index..index {
            if top > height {
                break;
            }
            top += self.layout(above, window, cx).height;
        }
        let is_near = index >= self.anchor.index && top <= height;
        let offset = if is_near {
            if top + caret.top < margin {
                caret.top - margin
            } else if top + caret.top + caret.height > height - margin {
                caret.top + caret.height + margin - height
            } else {
                return;
            }
        } else if index < self.anchor.index && self.anchor.index - index < 5 {
            caret.top - margin
        } else {
            caret.top - height / 2.0
        };
        self.anchor = Anchor { index, id: None, offset };
    }

    fn trim_layouts(&mut self, cx: &App) {
        if self.layouts.len() <= LAYOUTS {
            return;
        }
        let display = self.document.read(cx).buffer.display();
        let ids: Vec<_> = self.placed.iter().map(|placed| display.id(placed.index)).collect();
        self.layouts.retain(|id, _| ids.contains(id));
    }

    /// Checks again later, since work that runs out of time isn't announced.
    fn wait_for_media(&mut self, cx: &mut Context<Self>) {
        if self.poll.is_some() || !self.placed.iter().any(|placed| placed.layout.is_waiting) {
            return;
        }
        self.poll = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(POLL).await;
            // The editor may have been closed meanwhile.
            let _ = this.update(cx, |editor, cx| {
                editor.poll = None;
                editor.layouts.retain(|_, cached| !cached.layout.is_waiting);
                cx.notify();
            });
        }));
    }

    // Movement

    /// Moves an offset out of places the caret can't enter.
    fn stop(&self, offset: usize, forward: bool, cx: &App) -> usize {
        if self.view == ViewKind::Source {
            return offset;
        }
        let session = self.document.read(cx);
        let (display, text) = (session.buffer.display(), session.buffer.document().text());
        let at = display.caret_stop(offset, forward);
        let index = display.block_at(at);
        if !self.is_gap(display, index) {
            return at;
        }
        let range = display.range(index);
        let beyond = if forward { range.end } else { text.prev_grapheme(range.start) };
        display.caret_stop(beyond, forward)
    }

    fn target(&mut self, motion: Motion, window: &Window, cx: &mut Context<Self>) -> usize {
        let text = self.text(cx);
        let selection = self.selection(cx);
        let head = selection.head;
        match motion {
            Motion::Left => self.stop(text.prev_grapheme(head), false, cx),
            Motion::Right => self.stop(text.next_grapheme(head), true, cx),
            Motion::WordLeft => self.stop(text.prev_word(head), false, cx),
            Motion::WordRight => self.stop(text.next_word(head), true, cx),
            Motion::Up => self.vertical(head, false, window, cx),
            Motion::Down => self.vertical(head, true, window, cx),
            Motion::PageUp => self.page(head, false, window, cx),
            Motion::PageDown => self.page(head, true, window, cx),
            Motion::DocumentStart => self.stop(0, true, cx),
            Motion::DocumentEnd => self.stop(text.len(), false, cx),
            Motion::LineStart | Motion::LineEnd => {
                let display = self.document.read(cx).buffer.display();
                let index = display.block_at(head);
                let start = display.range(index).start;
                let line = self.layout(index, window, cx).line_bounds(head - start);
                let Some(line) = line else { return head };
                if motion == Motion::LineStart {
                    self.stop(start + line.start, true, cx)
                } else {
                    self.stop(start + line.end, false, cx)
                }
            }
        }
    }

    fn vertical(
        &mut self,
        head: usize,
        down: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> usize {
        let display = self.document.read(cx).buffer.display();
        let count = display.len();
        let mut index = display.block_at(head);
        let start = display.range(index).start;
        let layout = self.layout(index, window, cx);
        let x = *self.goal_x.get_or_insert(layout.caret(head - start).x);
        if let Some(at) = layout.beside(head - start, x, down) {
            return self.stop(start + at, down, cx);
        }
        loop {
            index = match (down, index) {
                (true, index) if index + 1 < count => index + 1,
                (true, _) => return self.text(cx).len(),
                (false, 0) => return self.stop(0, true, cx),
                (false, index) => index - 1,
            };
            if self.is_gap(self.document.read(cx).buffer.display(), index) {
                continue;
            }
            if let Some(at) = self.layout(index, window, cx).entry(x, down) {
                let start = self.document.read(cx).buffer.display().range(index).start;
                return self.stop(start + at, down, cx);
            }
        }
    }

    /// Moves by about one screen.
    fn page(&mut self, head: usize, down: bool, window: &Window, cx: &mut Context<Self>) -> usize {
        let line = self.text_size * 1.6;
        let distance = (f32::from(self.bounds.size.height) - 2.0 * line).max(line);
        let steps = (distance / line) as usize;
        self.anchor.offset += if down { distance } else { -distance };
        (0..steps).fold(head, |at, _| self.vertical(at, down, window, cx))
    }

    fn move_caret(&mut self, action: &Move, window: &mut Window, cx: &mut Context<Self>) {
        if self.move_in_menu(action.motion, cx) {
            return;
        }
        let selection = self.selection(cx);
        let is_vertical =
            matches!(action.motion, Motion::Up | Motion::Down | Motion::PageUp | Motion::PageDown);
        let at = match action.motion {
            // An arrow first closes the selection on its side.
            Motion::Left if !action.extend && !selection.is_empty() => selection.range().start,
            Motion::Right if !action.extend && !selection.is_empty() => selection.range().end,
            motion => self.target(motion, window, cx),
        };
        let anchor = if action.extend { selection.anchor } else { at };
        let goal = self.goal_x;
        self.select(Selection::new(anchor, at), window, cx);
        self.goal_x = goal.filter(|_| is_vertical);
        self.update_menu(cx);
    }

    fn select_all(&mut self, _: &SelectAll, window: &mut Window, cx: &mut Context<Self>) {
        let end = self.text(cx).len();
        self.document.update(cx, |session, cx| {
            session.buffer.edit(|document| document.select(Selection::new(0, end)));
            cx.notify();
        });
        window.notify_text_selection_changed(&self.focus);
    }

    // Editing

    fn newline(&mut self, _: &Newline, window: &mut Window, cx: &mut Context<Self>) {
        if self.accept_menu(window, cx) {
            return;
        }
        let mode = self.mode();
        self.change(EditKind::Command, window, cx, |document, view| {
            Some(editing::newline(document, view, mode))
        });
    }

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        let mode = self.mode();
        self.change(EditKind::Deleting, window, cx, |document, view| {
            editing::delete_backward(document, view, mode)
        });
    }

    fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        let mode = self.mode();
        self.change(EditKind::Deleting, window, cx, |document, view| {
            editing::delete_forward(document, view, mode)
        });
    }

    fn delete_word(&mut self, motion: Motion, window: &mut Window, cx: &mut Context<Self>) {
        let selection = self.selection(cx);
        let range = if selection.is_empty() {
            let target = self.target(motion, window, cx);
            target.min(selection.head)..target.max(selection.head)
        } else {
            selection.range()
        };
        self.change(EditKind::Deleting, window, cx, |_, _| {
            (!range.is_empty()).then(|| {
                let caret = Selection::caret(range.start);
                Transaction::replace(range, "").select(caret)
            })
        });
    }

    fn indent(&mut self, _: &Indent, window: &mut Window, cx: &mut Context<Self>) {
        if self.accept_menu(window, cx) {
            return;
        }
        self.change(EditKind::Command, window, cx, editing::indent);
    }

    fn outdent(&mut self, _: &Outdent, window: &mut Window, cx: &mut Context<Self>) {
        self.change(EditKind::Command, window, cx, editing::outdent);
    }

    fn undo(&mut self, _: &Undo, window: &mut Window, cx: &mut Context<Self>) {
        self.travel(Document::undo, window, cx);
    }

    fn redo(&mut self, _: &Redo, window: &mut Window, cx: &mut Context<Self>) {
        self.travel(Document::redo, window, cx);
    }

    fn travel(
        &mut self,
        step: fn(&mut Document) -> bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.view == ViewKind::Preview {
            return;
        }
        self.document.update(cx, |session, cx| {
            session.buffer.edit(step);
            cx.notify();
        });
        self.changed(window, cx);
        self.menu = None;
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        let range = self.selection(cx).range();
        if !range.is_empty() {
            let text = self.text(cx).slice(range).to_owned();
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        self.copy(&Copy, window, cx);
        self.change(EditKind::Command, window, cx, |document, _| {
            let range = document.selection().range();
            let caret = Selection::caret(range.start);
            (!range.is_empty()).then(|| Transaction::replace(range, "").select(caret))
        });
    }

    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else { return };
        self.insert(&text, EditKind::Command, window, cx);
    }

    /// Inserts text, with the line endings the document uses.
    fn insert(
        &mut self,
        insert: &str,
        kind: EditKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mode = self.mode();
        self.change(kind, window, cx, |document, view| {
            let ending = editing::line_ending(document.text());
            let insert = insert.replace("\r\n", "\n").replace('\n', ending);
            Some(editing::type_text(document, view, &insert, mode))
        });
    }

    // The block menu

    fn update_menu(&mut self, cx: &App) {
        let session = self.document.read(cx);
        let document = session.buffer.document();
        let query = editing::slash_query(document).filter(|query| {
            self.view != ViewKind::Preview
                && self.dismissed_menu != Some(query.start)
                && !slash::matching(document.text().slice(query.start + 1..query.end)).is_empty()
        });
        self.menu = query.map(|query| SlashMenu { query, selected: 0 });
        if self.menu.is_none() && editing::slash_query(document).is_none() {
            self.dismissed_menu = None;
        }
    }

    fn menu_items(&self, cx: &App) -> Vec<(&'static str, Format)> {
        let Some(menu) = &self.menu else { return vec![] };
        let text = self.text(cx);
        slash::matching(text.slice(menu.query.start + 1..menu.query.end))
    }

    fn move_in_menu(&mut self, motion: Motion, cx: &mut Context<Self>) -> bool {
        let count = self.menu_items(cx).len();
        let Some(menu) = &mut self.menu else { return false };
        let step = match motion {
            Motion::Down => 1,
            Motion::Up => count - 1,
            _ => return false,
        };
        menu.selected = (menu.selected + step) % count;
        cx.notify();
        true
    }

    fn accept_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let items = self.menu_items(cx);
        let Some(menu) = self.menu.take() else { return false };
        let format = items[menu.selected].1;
        self.change(EditKind::Command, window, cx, |_, _| {
            let caret = Selection::caret(menu.query.start);
            Some(Transaction::replace(menu.query, "").select(caret))
        });
        self.change(EditKind::Joined, window, cx, |document, view| {
            formatted(format, document, view)
        });
        true
    }

    fn dismiss(&mut self, _: &Dismiss, _: &mut Window, cx: &mut Context<Self>) {
        match self.menu.take() {
            Some(menu) => {
                self.dismissed_menu = Some(menu.query.start);
                cx.notify();
            }
            None => cx.propagate(),
        }
    }

    fn render_menu(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let menu = self.menu.as_ref()?;
        let caret = self.caret_bounds(menu.query.start, cx)?;
        let palette = self.media.read(cx).palette.clone();
        let items = self.menu_items(cx).into_iter().enumerate().map(|(index, (name, _))| {
            let is_selected = index == menu.selected;
            div()
                .id(("block", index))
                .role(Role::MenuItem)
                .aria_label(name)
                .aria_selected(is_selected)
                .px_3()
                .py_1()
                .rounded_md()
                .when(is_selected, |item| item.bg(color(palette.selection)))
                .hover(|style| style.bg(color(palette.selection)))
                .child(name)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |editor, _, window, cx| {
                        cx.stop_propagation();
                        if let Some(menu) = &mut editor.menu {
                            menu.selected = index;
                        }
                        editor.accept_menu(window, cx);
                    }),
                )
        });
        let list = div()
            .id("block-menu")
            .role(Role::Menu)
            .occlude()
            .w(px(200.0))
            .max_h(px(280.0))
            .overflow_y_scroll()
            .p_1()
            .rounded_lg()
            .border_1()
            .border_color(color(palette.border))
            .bg(color(palette.panel))
            .text_color(color(palette.text))
            .text_size(px(13.0))
            .shadow_lg()
            .children(items);
        let position = caret.bottom_left() + point(px(0.0), px(6.0));
        Some(deferred(
            anchored().position(position).snap_to_window_with_margin(px(8.0)).child(list),
        ))
    }

    // The mouse

    fn offset_at(&self, position: Point<Pixels>, cx: &App) -> Option<usize> {
        let below = self.placed.partition_point(|placed| placed.origin.y <= position.y);
        let placed = self.placed.get(below.saturating_sub(1))?;
        let at = placed.layout.offset_at(position - placed.origin)?;
        Some(self.stop(placed.start + at, true, cx))
    }

    fn unit_at(&self, offset: usize, unit: Unit, cx: &App) -> Range<usize> {
        let text = self.text(cx);
        match unit {
            Unit::Character => offset..offset,
            Unit::Word => text.word_at(offset),
            Unit::Line => text.line_range(text.line_at(offset)),
        }
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let was_focused = self.focus.is_focused(window);
        self.focus.focus(window, cx);
        if event.position.x >= self.bounds.right() - px(SCROLLBAR)
            && let Some(thumb) = self.thumb(cx)
        {
            let grab = event.position.y - thumb.origin.y;
            let is_on_thumb = grab >= px(0.0) && grab <= thumb.size.height;
            self.scrollbar_grab = Some(if is_on_thumb { grab } else { thumb.size.height / 2.0 });
            self.drag_scrollbar(event.position.y, cx);
            return;
        }
        if self.click_control(event.position, window, cx) {
            return;
        }
        if (self.view == ViewKind::Preview || event.modifiers.secondary(cx))
            && let Some(link) = self.link_at(event.position)
        {
            cx.emit(EditorEvent::OpenLink(link));
            return;
        }
        let Some(offset) = self.offset_at(event.position, cx) else { return };
        let unit = match event.click_count {
            0 | 1 => Unit::Character,
            2 => Unit::Word,
            _ => Unit::Line,
        };
        let selection = self.selection(cx);
        let origin = if event.modifiers.shift && unit == Unit::Character {
            selection.anchor..selection.anchor
        } else {
            self.unit_at(offset, unit, cx)
        };
        self.drag = Some(Drag { origin, unit, reveal_at: was_focused.then_some(selection.head) });
        self.menu = None;
        self.drag_to(offset, window, cx);
    }

    fn drag_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        let Some(drag) = &self.drag else { return };
        let (origin, unit) = (drag.origin.clone(), drag.unit);
        let reached = self.unit_at(offset, unit, cx);
        let selection = if offset < origin.start {
            Selection::new(origin.end, reached.start)
        } else {
            Selection::new(origin.start, reached.end.max(origin.end))
        };
        self.select(selection, window, cx);
        self.follow_caret = false;
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, window: &Window, cx: &mut Context<Self>) {
        if self.scrollbar_grab.is_some() {
            self.drag_scrollbar(event.position.y, cx);
            return;
        }
        if self.drag.is_none() {
            return;
        }
        let above = f32::from(self.bounds.top() - event.position.y).max(0.0);
        let below = f32::from(event.position.y - self.bounds.bottom()).max(0.0);
        self.anchor.offset += below - above;
        if let Some(offset) = self.offset_at(event.position, cx) {
            self.drag_to(offset, window, cx);
        }
    }

    fn mouse_up(&mut self, cx: &mut Context<Self>) {
        self.scrollbar_grab = None;
        if self.drag.take().is_some() {
            cx.notify();
        }
    }

    /// Ticks a task or copies a code block.
    fn click_control(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let found = self.placed.iter().find_map(|placed| {
            let at = position - placed.origin;
            let mut controls = placed.layout.controls.iter();
            let (_, control) = controls.find(|(area, _)| area.contains(&at))?;
            Some((placed.index, *control))
        });
        let Some((index, control)) = found else { return false };
        match control {
            Control::Task { .. } => {
                self.document.update(cx, |session, cx| {
                    let buffer = &mut session.buffer;
                    let toggled = editing::toggle_task(buffer.document(), buffer.display(), index);
                    if let Some(transaction) = toggled {
                        buffer.edit(|document| document.apply(transaction, EditKind::Command));
                        cx.notify();
                    }
                });
                window.notify_text_input_changed(&self.focus);
            }
            Control::Copy => {
                let buffer = &self.document.read(cx).buffer;
                let source = buffer.document().text().slice(buffer.display().range(index));
                if let Some(code) = body_text(buffer.display().block(index), source) {
                    cx.write_to_clipboard(ClipboardItem::new_string(code));
                }
            }
        }
        true
    }

    fn link_at(&self, position: Point<Pixels>) -> Option<String> {
        self.placed
            .iter()
            .find_map(|placed| placed.layout.link_at(position - placed.origin))
            .map(|link| link.to_string())
    }

    fn scroll(&mut self, event: &ScrollWheelEvent, cx: &mut Context<Self>) {
        let delta = event.delta.pixel_delta(px(self.text_size * 1.6));
        self.anchor.offset -= f32::from(delta.y);
        self.leads = true;
        self.follow_caret = false;
        cx.notify();
    }

    /// The share of the text above and on the screen. Text length stands in
    /// for height, which isn't known for blocks that were never shown.
    fn visible_part(&self, cx: &App) -> Option<(f32, f32)> {
        let (first, last) = (self.placed.first()?, self.placed.last()?);
        let length = self.document.read(cx).buffer.document().text().len().max(1) as f32;
        let share = |placed: &Placed, y: f32| {
            let part = (y / placed.layout.height.max(1.0)).clamp(0.0, 1.0);
            (placed.start as f32 + part * (placed.end - placed.start) as f32) / length
        };
        let top = share(first, self.anchor.offset);
        let bottom = share(last, f32::from(self.bounds.bottom() - last.origin.y));
        Some((top, bottom))
    }

    fn thumb(&self, cx: &App) -> Option<Bounds<Pixels>> {
        let (top, bottom) = self.visible_part(cx)?;
        let shown = bottom - top;
        if shown >= 0.999 {
            return None;
        }
        let track = f32::from(self.bounds.size.height);
        let length = (track * shown).max(32.0).min(track);
        let start = (track - length) * (top / (1.0 - shown)).min(1.0);
        let left = self.bounds.right() - px(SCROLLBAR - 3.0);
        let origin = point(left, self.bounds.top() + px(start));
        Some(Bounds::new(origin, size(px(SCROLLBAR - 6.0), px(length))))
    }

    fn drag_scrollbar(&mut self, y: Pixels, cx: &mut Context<Self>) {
        let (Some(grab), Some(thumb), Some((top, bottom))) =
            (self.scrollbar_grab, self.thumb(cx), self.visible_part(cx))
        else {
            return;
        };
        let room = f32::from(self.bounds.size.height - thumb.size.height).max(1.0);
        let part = (f32::from(y - grab - self.bounds.top()) / room).clamp(0.0, 1.0);
        let session = self.document.read(cx);
        let display = session.buffer.display();
        let length = session.buffer.document().text().len() as f32;
        let at = part * (1.0 - (bottom - top)) * length;
        let index = display.block_at(at as usize);
        let range = display.range(index);
        let height = self.layouts.get(&display.id(index)).map_or(0.0, |c| c.layout.height);
        let inside = (at - range.start as f32) / range.len().max(1) as f32;
        let offset = if part == 0.0 { -TOP } else { inside * height };
        self.anchor = Anchor { index, id: Some(display.id(index)), offset };
        self.leads = true;
        self.follow_caret = false;
        cx.notify();
    }

    // Painting

    fn paint(&self, window: &mut Window, cx: &mut App) {
        let palette = self.media.read(cx).palette.clone();
        let session = self.document.read(cx);
        let document = session.buffer.document();
        let selection = document.selection();
        let composing = document.composing();
        window.paint_quad(fill(self.bounds, color(palette.background)));
        for placed in &self.placed {
            for shape in &placed.layout.shapes {
                let bounds = Bounds::new(placed.origin + shape.bounds.origin, shape.bounds.size);
                window.paint_quad(quad(
                    bounds,
                    px(shape.radius),
                    shape.fill.unwrap_or_default(),
                    px(if shape.border.is_some() { 1.0 } else { 0.0 }),
                    shape.border.unwrap_or_default(),
                    Default::default(),
                ));
            }
            let first = self.matches.partition_point(|found| found.end <= placed.start);
            let found = self.matches[first..].iter().take_while(|m| m.start < placed.end);
            for range in found {
                self.paint_range(placed, range, faded(palette.warning, 0.35), window);
            }
            self.paint_range(placed, &selection.range(), color(palette.selection), window);
        }
        for placed in &self.placed {
            placed.layout.paint_content(placed.origin, self.bounds, window, cx);
            if let Some(range) = &composing {
                for area in areas(placed, range) {
                    let line = Bounds::from_corners(
                        point(area.left(), area.bottom() - px(3.0)),
                        point(area.right(), area.bottom() - px(1.5)),
                    );
                    window.paint_quad(fill(line, color(palette.accent)));
                }
            }
        }
        let shows_caret = self.caret_on
            && self.view != ViewKind::Preview
            && self.focus.is_focused(window)
            && selection.is_empty();
        if shows_caret && let Some(caret) = self.caret_bounds(selection.head, cx) {
            window.paint_quad(fill(caret, color(palette.accent)));
        }
        if let Some(thumb) = self.thumb(cx) {
            let tone = faded(palette.muted, if self.scrollbar_grab.is_some() { 0.7 } else { 0.35 });
            window.paint_quad(fill(thumb, tone).corner_radii(px(3.0)));
        }
    }

    fn paint_range(
        &self,
        placed: &Placed,
        range: &Range<usize>,
        tone: gpui::Hsla,
        window: &mut Window,
    ) {
        for area in areas(placed, range) {
            window.paint_quad(fill(area, tone));
        }
    }

    fn to_utf16(&self, range: Range<usize>, cx: &App) -> Range<usize> {
        let text = self.text(cx);
        text.to_utf16(range.start)..text.to_utf16(range.end)
    }

    fn from_utf16(&self, range: Range<usize>, cx: &App) -> Range<usize> {
        let text = self.text(cx);
        text.from_utf16(range.start)..text.from_utf16(range.end)
    }
}

/// The parts of a source range inside a block, in window coordinates.
fn areas(placed: &Placed, range: &Range<usize>) -> Vec<Bounds<Pixels>> {
    let (start, end) = (range.start.max(placed.start), range.end.min(placed.end));
    if start >= end {
        return vec![];
    }
    let areas = placed.layout.selection(start - placed.start..end - placed.start);
    areas.into_iter().map(|area| Bounds::new(placed.origin + area.origin, area.size)).collect()
}

fn formatted(format: Format, document: &Document, view: &DisplayDocument) -> Option<Transaction> {
    Some(match format {
        Format::Bold => editing::toggle_wrap(document, "**"),
        Format::Italic => editing::toggle_wrap(document, "*"),
        Format::Strike => editing::toggle_wrap(document, "~~"),
        Format::Code => editing::toggle_wrap(document, "`"),
        Format::Highlight => editing::toggle_wrap(document, "=="),
        Format::Link => editing::link(document),
        Format::Heading(level) => editing::set_heading(document, view, level),
        Format::BulletList => editing::toggle_list(document, "- "),
        Format::NumberedList => editing::toggle_list(document, "1. "),
        Format::TaskList => editing::toggle_list(document, "- [ ] "),
        Format::Quote => editing::toggle_quote(document),
        Format::Table => return editing::format_table(document, view),
        Format::Insert(snippet) => editing::insert_block(document, &snippet),
    })
}

/// A UTF-16 range inside `text`, in bytes.
fn relative_bytes(text: &str, range: Range<usize>) -> Range<usize> {
    let text = Text::new(text);
    text.from_utf16(range.start)..text.from_utf16(range.end)
}

impl EntityInputHandler for Editor {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.from_utf16(range, cx);
        adjusted.replace(self.to_utf16(range.clone(), cx));
        Some(self.text(cx).slice(range).to_owned())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let selection = self.selection(cx);
        Some(UTF16Selection {
            range: self.to_utf16(selection.range(), cx),
            reversed: selection.head < selection.anchor,
        })
    }

    fn marked_text_range(&self, _: &mut Window, cx: &mut Context<Self>) -> Option<Range<usize>> {
        let range = self.document.read(cx).buffer.document().composing()?;
        Some(self.to_utf16(range, cx))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.document.update(cx, |session, cx| {
            session.buffer.edit(Document::finish_composition);
            cx.notify();
        });
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.view == ViewKind::Preview {
            return;
        }
        let range = range.map(|range| self.from_utf16(range, cx));
        let is_composing = self.document.read(cx).buffer.document().composing().is_some();
        if is_composing && range.is_none() {
            self.document.update(cx, |session, cx| {
                session.buffer.edit(|document| document.commit_composition(text));
                cx.notify();
            });
            self.changed(window, cx);
            return;
        }
        if let Some(range) = range {
            let selection = Selection::new(range.start, range.end);
            self.document.update(cx, |session, _| {
                session.buffer.edit(|document| document.select(selection));
            });
        }
        self.insert(text, EditKind::Typing, window, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.view == ViewKind::Preview {
            return;
        }
        let range = range.map(|range| self.from_utf16(range, cx));
        let selected = selected.map(|selected| relative_bytes(text, selected));
        self.document.update(cx, |session, cx| {
            session.buffer.edit(|document| document.compose(range, text, selected));
            cx.notify();
        });
        self.changed(window, cx);
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let range = self.from_utf16(range, cx);
        self.caret_bounds(range.start, cx)
    }

    fn character_index_for_point(
        &mut self,
        position: Point<Pixels>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<usize> {
        let offset = self.offset_at(position, cx)?;
        Some(self.text(cx).to_utf16(offset))
    }

    fn accepts_text_input(&self, _: &mut Window, _: &mut Context<Self>) -> bool {
        self.view != ViewKind::Preview
    }
}

impl Render for Editor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (role, label) = match self.view {
            ViewKind::Source => (Role::MultilineTextInput, "Markdown source"),
            ViewKind::Visual => (Role::MultilineTextInput, "Document"),
            ViewKind::Preview => (Role::Document, "Preview"),
        };
        div()
            .id("editor")
            .role(role)
            .aria_label(label)
            .key_context("Editor")
            .track_focus(&self.focus)
            .size_full()
            .on_action(cx.listener(Self::move_caret))
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(|editor, _: &DeleteWordLeft, window, cx| {
                editor.delete_word(Motion::WordLeft, window, cx);
            }))
            .on_action(cx.listener(|editor, _: &DeleteWordRight, window, cx| {
                editor.delete_word(Motion::WordRight, window, cx);
            }))
            .on_action(cx.listener(Self::newline))
            .on_action(cx.listener(Self::indent))
            .on_action(cx.listener(Self::outdent))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::undo))
            .on_action(cx.listener(Self::redo))
            .on_action(cx.listener(Self::dismiss))
            .on_action(cx.listener(|editor, format: &Format, window, cx| {
                editor.format(*format, window, cx);
            }))
            .child(EditorElement { editor: cx.entity() })
            .children(self.render_menu(cx))
    }
}

/// Lays out and paints the visible part of an editor.
struct EditorElement {
    editor: Entity<Editor>,
}

impl Element for EditorElement {
    type RequestLayoutState = ();
    type PrepaintState = Hitbox;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = gpui::Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = relative(1.0).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Hitbox {
        self.editor.update(cx, |editor, cx| editor.arrange(bounds, window, cx));
        window.insert_hitbox(bounds, HitboxBehavior::Normal)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        hitbox: &mut Hitbox,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus = self.editor.read(cx).focus.clone();
        window.handle_input(&focus, ElementInputHandler::new(bounds, self.editor.clone()), cx);

        let at = window.mouse_position();
        let editor = self.editor.read(cx);
        let is_pointer = editor.view == ViewKind::Preview && editor.link_at(at).is_some();
        let is_bar = at.x >= bounds.right() - px(SCROLLBAR);
        let cursor = match (is_bar, is_pointer) {
            (true, _) => gpui::CursorStyle::Arrow,
            (_, true) => gpui::CursorStyle::PointingHand,
            _ => gpui::CursorStyle::IBeam,
        };
        window.set_cursor_style(cursor, hitbox);

        let mask = gpui::ContentMask { bounds, ..Default::default() };
        window.with_content_mask(Some(mask), |window| {
            self.editor.update(cx, |editor, cx| editor.paint(window, cx));
        });
        self.listen(hitbox, window);
    }
}

impl EditorElement {
    fn listen(&self, hitbox: &Hitbox, window: &mut Window) {
        let (editor, area) = (self.editor.clone(), hitbox.clone());
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            let is_ours = phase.bubble() && event.button == MouseButton::Left;
            if is_ours && area.is_hovered(window) {
                editor.update(cx, |editor, cx| editor.mouse_down(event, window, cx));
            }
        });
        let editor = self.editor.clone();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if phase.bubble() && event.dragging() {
                editor.update(cx, |editor, cx| editor.mouse_move(event, window, cx));
            }
        });
        let editor = self.editor.clone();
        window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
            if phase.bubble() {
                editor.update(cx, |editor, cx| editor.mouse_up(cx));
            }
        });
        let (editor, area) = (self.editor.clone(), hitbox.clone());
        window.on_mouse_event(move |event: &ScrollWheelEvent, phase, window, cx| {
            if phase.bubble() && area.should_handle_scroll(window) {
                editor.update(cx, |editor, cx| editor.scroll(event, cx));
            }
        });
    }
}

#[cfg(test)]
#[path = "editor_tests.rs"]
mod tests;
