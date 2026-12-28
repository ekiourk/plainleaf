//! One view of a document: its source, or the formatted text.

mod arrange;
mod commands;
mod element;
mod input;
mod language_menu;
mod menu;
mod mouse;
mod movement;

use std::{collections::HashMap, ops::Range, path::PathBuf, rc::Rc, time::Duration};

use gpui::{
    App, Bounds, ClipboardItem, Context, Element, ElementId, ElementInputHandler, Entity,
    EntityInputHandler, EventEmitter, FocusHandle, Focusable, GlobalElementId, Hitbox,
    HitboxBehavior, InspectorElementId, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, Role, ScrollEvent, Subscription, Task, UTF16Selection, Window,
    anchored, deferred, div, fill, point, prelude::*, px, quad, relative, size,
};
use plainleaf_app::{
    editing::{self, Mode},
    sections::Sections,
    session::Session,
};
use plainleaf_core::{
    BlockId, BlockKind, DisplayDocument, Document, EditKind, Projection, Reveal, Selection, Text,
    Transaction,
};

use crate::{
    block_layout::{BlockInput, BlockLayout, Control, ViewKind, body_text},
    colors::{color, faded},
    keys::{
        Backspace, Copy, Cut, Delete, DeleteWordLeft, DeleteWordRight, Dismiss, Format, Indent,
        Motion, Move, Newline, Outdent, Paste, Redo, SelectAll, Undo,
    },
    media::{Media, Picture},
    slash,
};

use commands::formatted;
use element::EditorElement;
use language_menu::LanguageMenu;

const TOP: f32 = 28.0;
const BOTTOM: f32 = 96.0;
const SIDE: f32 = 36.0;
/// The widest text column, in multiples of the text size.
const COLUMN: f32 = 47.0;
/// How close the caret may get to the top and bottom.
const MARGIN: f32 = 24.0;
const SCROLLBAR: f32 = 12.0;
const BLINK: Duration = Duration::from_millis(530);
/// How often to look for work that ran out of time.
const POLL: Duration = Duration::from_millis(500);

pub enum EditorEvent {
    /// The user moved this view.
    Scrolled,
    OpenLink(String),
    ShowPicture(Picture),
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
    section: Option<bool>,
    first_line: usize,
    width: f32,
    text_size: f32,
    look: u64,
}

struct Cached {
    key: LayoutKey,
    layout: Rc<BlockLayout>,
    /// The last frame that needed it.
    used: u64,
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
    frame: u64,
    sections: Sections,
    placed: Vec<Placed>,
    bounds: Bounds<Pixels>,
    goal_x: Option<f32>,
    drag: Option<Drag>,
    scrollbar_grab: Option<Pixels>,
    menu: Option<SlashMenu>,
    dismissed_menu: Option<usize>,
    languages: Option<LanguageMenu>,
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
            frame: 0,
            sections: Sections::default(),
            placed: vec![],
            bounds: Bounds::default(),
            goal_x: None,
            drag: None,
            scrollbar_grab: None,
            menu: None,
            dismissed_menu: None,
            languages: None,
            matches: vec![],
            caret_on: true,
            blink: None,
            poll: None,
            _subscriptions: subscriptions,
        }
    }

    pub fn set_text_size(&mut self, text_size: f32, cx: &mut Context<Self>) {
        self.text_size = text_size;
        cx.notify();
    }

    /// Forgets all layouts, after the document's folder changed.
    pub fn restyle(&mut self, cx: &mut Context<Self>) {
        self.layouts.clear();
        cx.notify();
    }

    pub fn set_matches(&mut self, matches: Vec<Range<usize>>, cx: &mut Context<Self>) {
        self.matches = matches;
        cx.notify();
    }

    /// Where the first picture on screen is.
    #[cfg(test)]
    pub fn first_picture(&self) -> Option<Bounds<Pixels>> {
        let areas = |placed: &Placed| {
            let area = placed.layout.picture_areas().into_iter().next()?;
            Some(Bounds::new(placed.origin + area.origin, area.size))
        };
        self.placed.iter().find_map(areas)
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
        self.update_sections(cx);
        self.sections.show(index);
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
            formatted(format, document, view)
        });
    }

    /// The caret's block, for screen readers.
    fn text_at_caret(&self, cx: &App) -> String {
        let buffer = &self.document.read(cx).buffer;
        let index = buffer.display().block_at(buffer.document().selection().head);
        let source = buffer.document().text().slice(buffer.display().range(index));
        if self.view == ViewKind::Source {
            return source.trim_end().to_owned();
        }
        Projection::new(buffer.display().block(index), source, &Reveal::Nothing).text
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
            .aria_value(self.text_at_caret(cx))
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
            .children(self.render_languages(cx))
    }
}

#[cfg(test)]
#[path = "editor_tests.rs"]
mod tests;
