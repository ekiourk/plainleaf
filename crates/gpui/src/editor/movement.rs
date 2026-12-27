//! Moving the caret.

use super::*;

impl Editor {
    /// Moves an offset out of places the caret can't enter.
    pub(super) fn stop(&self, offset: usize, forward: bool, cx: &App) -> usize {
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

    pub(super) fn target(
        &mut self,
        motion: Motion,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> usize {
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

    pub(super) fn vertical(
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
    pub(super) fn page(
        &mut self,
        head: usize,
        down: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> usize {
        let line = self.text_size * 1.6;
        let distance = (f32::from(self.bounds.size.height) - 2.0 * line).max(line);
        let steps = (distance / line) as usize;
        self.anchor.offset += if down { distance } else { -distance };
        (0..steps).fold(head, |at, _| self.vertical(at, down, window, cx))
    }

    pub(super) fn move_caret(
        &mut self,
        action: &Move,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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

    pub(super) fn select_all(
        &mut self,
        _: &SelectAll,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let end = self.text(cx).len();
        self.document.update(cx, |session, cx| {
            session.buffer.edit(|document| document.select(Selection::new(0, end)));
            cx.notify();
        });
        window.notify_text_selection_changed(&self.focus);
    }
}
