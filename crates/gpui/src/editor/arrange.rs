//! Deciding which blocks are on screen and where.

use super::*;

impl Editor {
    pub(super) fn column(&self) -> (f32, f32) {
        let width = f32::from(self.bounds.size.width);
        if self.view == ViewKind::Source {
            return (0.0, (width - SCROLLBAR).max(80.0));
        }
        let side = SIDE.min(width * 0.06);
        let column = (width - 2.0 * side).min(COLUMN * self.text_size).max(80.0);
        (((width - column) / 2.0).max(0.0), column)
    }

    /// Whether a blank line is only the space between two blocks.
    pub(super) fn is_gap(&self, display: &DisplayDocument, index: usize) -> bool {
        let is_blank = |index: usize| display.block(index).kind == BlockKind::Blank;
        self.view != ViewKind::Source
            && index > 0
            && index + 1 < display.len()
            && is_blank(index)
            && !is_blank(index - 1)
            && !is_blank(index + 1)
    }

    /// Follows changes of the document's collapsible sections.
    pub(super) fn update_sections(&mut self, cx: &App) {
        let buffer = &self.document.read(cx).buffer;
        self.sections.update(buffer.display(), buffer.document().text());
    }

    /// Whether a block is in a closed section. Source shows everything.
    pub(super) fn is_hidden(&self, index: usize) -> bool {
        self.view != ViewKind::Source && self.sections.is_hidden(index)
    }

    pub(super) fn layout(
        &mut self,
        index: usize,
        window: &Window,
        cx: &mut App,
    ) -> Rc<BlockLayout> {
        self.update_sections(cx);
        if self.is_hidden(index) {
            return Rc::new(BlockLayout::hidden());
        }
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
            section: self.sections.is_open(index),
            first_line,
            width: self.column().1,
            text_size: self.text_size,
            look: self.media.read(cx).look,
        };
        let frame = self.frame;
        if let Some(cached) = self.layouts.get_mut(&id).filter(|cached| cached.key == key) {
            cached.used = frame;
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
            section: key.section,
            first_line,
            folder: folder.as_deref(),
        };
        let layout =
            Rc::new(self.media.update(cx, |media, _| BlockLayout::new(&input, media, window)));
        self.layouts.insert(id, Cached { key, layout: layout.clone(), used: frame });
        layout
    }

    /// Decides which blocks are on screen and where.
    pub(super) fn arrange(
        &mut self,
        bounds: Bounds<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        self.bounds = bounds;
        let count = self.document.read(cx).buffer.display().len();
        self.placed.clear();
        if count == 0 {
            return;
        }
        self.find_anchor(count, cx);
        if std::mem::take(&mut self.follow_caret) {
            // The caret is never out of sight.
            let head = self.selection(cx).head;
            self.update_sections(cx);
            self.sections.show(self.document.read(cx).buffer.display().block_at(head));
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
        self.trim_layouts();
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
    pub(super) fn find_anchor(&mut self, count: usize, cx: &App) {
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
    pub(super) fn settle_anchor(&mut self, count: usize, window: &Window, cx: &mut Context<Self>) {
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
    pub(super) fn place(&mut self, count: usize, window: &Window, cx: &mut Context<Self>) -> f32 {
        self.placed.clear();
        let height = f32::from(self.bounds.size.height);
        let left = self.column().0;
        let mut top = -self.anchor.offset;
        for index in self.anchor.index..count {
            if top >= height {
                return height;
            }
            let layout = self.layout(index, window, cx);
            if self.is_hidden(index) {
                continue;
            }
            let range = self.document.read(cx).buffer.display().range(index);
            let origin = self.bounds.origin + point(px(left), px(top));
            top += layout.height;
            self.placed.push(Placed { index, start: range.start, end: range.end, origin, layout });
        }
        (top + BOTTOM).min(height)
    }

    pub(super) fn scroll_to_caret(&mut self, window: &Window, cx: &mut Context<Self>) {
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

    /// Drops layouts that this frame and the one before had no use for.
    pub(super) fn trim_layouts(&mut self) {
        let frame = self.frame;
        self.layouts.retain(|_, cached| cached.used + 1 >= frame);
        self.frame += 1;
    }

    /// Checks again later, since work that runs out of time isn't announced.
    pub(super) fn wait_for_media(&mut self, cx: &mut Context<Self>) {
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
}
