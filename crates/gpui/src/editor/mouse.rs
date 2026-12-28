//! Clicks, dragging, and scrolling.

use super::*;

impl Editor {
    pub(super) fn offset_at(&self, position: Point<Pixels>, cx: &App) -> Option<usize> {
        let below = self.placed.partition_point(|placed| placed.origin.y <= position.y);
        let placed = self.placed.get(below.saturating_sub(1))?;
        let at = placed.layout.offset_at(position - placed.origin)?;
        Some(self.stop(placed.start + at, true, cx))
    }

    pub(super) fn unit_at(&self, offset: usize, unit: Unit, cx: &App) -> Range<usize> {
        let text = self.text(cx);
        match unit {
            Unit::Character => offset..offset,
            Unit::Word => text.word_at(offset),
            Unit::Line => text.line_range(text.line_at(offset)),
        }
    }

    pub(super) fn mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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
        if self.view == ViewKind::Preview || event.modifiers.secondary(cx) {
            let link = self.link_at(event.position).map(EditorEvent::OpenLink);
            let opened =
                link.or_else(|| self.picture_at(event.position).map(EditorEvent::ShowPicture));
            if let Some(opened) = opened {
                // Whatever opens may take the focus.
                window.prevent_default();
                cx.emit(opened);
                return;
            }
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

    pub(super) fn drag_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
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

    pub(super) fn mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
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

    pub(super) fn mouse_up(&mut self, cx: &mut Context<Self>) {
        self.scrollbar_grab = None;
        if self.drag.take().is_some() {
            cx.notify();
        }
    }

    /// Runs the control at a point, if there is one.
    pub(super) fn click_control(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((index, control, area)) = self.control_at(position) else { return false };
        if control == Control::Section
            && self.view == ViewKind::Preview
            && self.link_at(position).is_some()
        {
            return false;
        }
        match control {
            Control::Section => self.toggle_section(index, window, cx),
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
            Control::Language => {
                self.open_languages(index, area.bottom_left(), window, cx);
                // The list has the focus now, and the click must not take it.
                window.prevent_default();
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

    /// The control at a point, with its block and its area in the window.
    pub(super) fn control_at(
        &self,
        position: Point<Pixels>,
    ) -> Option<(usize, Control, Bounds<Pixels>)> {
        self.placed.iter().find_map(|placed| {
            let at = position - placed.origin;
            let mut controls = placed.layout.controls.iter();
            let (area, control) = controls.find(|(area, _)| area.contains(&at))?;
            Some((placed.index, *control, Bounds::new(placed.origin + area.origin, area.size)))
        })
    }

    fn toggle_section(&mut self, index: usize, window: &Window, cx: &mut Context<Self>) {
        self.sections.toggle(index);
        let buffer = &self.document.read(cx).buffer;
        let head = buffer.document().selection().head;
        if self.is_hidden(buffer.display().block_at(head)) {
            let summary = buffer.display().range(index);
            let line = buffer.document().text().line_at(summary.end - 1);
            let end = buffer.document().text().line_range(line).end;
            self.select(Selection::caret(end), window, cx);
        }
        self.leads = true;
        cx.notify();
    }

    pub(super) fn link_at(&self, position: Point<Pixels>) -> Option<String> {
        self.placed
            .iter()
            .find_map(|placed| placed.layout.link_at(position - placed.origin))
            .map(|link| link.to_string())
    }

    pub(super) fn picture_at(&self, position: Point<Pixels>) -> Option<Picture> {
        self.placed.iter().find_map(|placed| placed.layout.picture_at(position - placed.origin))
    }

    pub(super) fn scroll(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        let delta = event.delta.pixel_delta(px(self.text_size * 1.6));
        self.anchor.offset -= f32::from(delta.y);
        self.leads = true;
        self.follow_caret = false;
        cx.notify();
    }

    /// The share of the text above and on the screen. Text length stands in
    /// for height, which isn't known for blocks that were never shown.
    pub(super) fn visible_part(&self, cx: &App) -> Option<(f32, f32)> {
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

    pub(super) fn thumb(&self, cx: &App) -> Option<Bounds<Pixels>> {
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

    pub(super) fn drag_scrollbar(&mut self, y: Pixels, cx: &mut Context<Self>) {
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
}
