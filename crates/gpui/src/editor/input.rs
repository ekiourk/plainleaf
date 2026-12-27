//! Text from the keyboard and from input methods.

use super::*;

impl Editor {
    pub(super) fn to_utf16(&self, range: Range<usize>, cx: &App) -> Range<usize> {
        let text = self.text(cx);
        text.to_utf16(range.start)..text.to_utf16(range.end)
    }

    pub(super) fn from_utf16(&self, range: Range<usize>, cx: &App) -> Range<usize> {
        let text = self.text(cx);
        text.from_utf16(range.start)..text.from_utf16(range.end)
    }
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
