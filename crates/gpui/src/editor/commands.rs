//! Commands that change the text.

use super::*;

impl Editor {
    pub(super) fn newline(&mut self, _: &Newline, window: &mut Window, cx: &mut Context<Self>) {
        if self.accept_menu(window, cx) {
            return;
        }
        let mode = self.mode();
        self.change(EditKind::Command, window, cx, |document, view| {
            Some(editing::newline(document, view, mode))
        });
    }

    pub(super) fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        let mode = self.mode();
        self.change(EditKind::Deleting, window, cx, |document, view| {
            editing::delete_backward(document, view, mode)
        });
    }

    pub(super) fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        let mode = self.mode();
        self.change(EditKind::Deleting, window, cx, |document, view| {
            editing::delete_forward(document, view, mode)
        });
    }

    pub(super) fn delete_word(
        &mut self,
        motion: Motion,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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

    pub(super) fn indent(&mut self, _: &Indent, window: &mut Window, cx: &mut Context<Self>) {
        if self.accept_menu(window, cx) {
            return;
        }
        self.change(EditKind::Command, window, cx, editing::indent);
    }

    pub(super) fn outdent(&mut self, _: &Outdent, window: &mut Window, cx: &mut Context<Self>) {
        self.change(EditKind::Command, window, cx, editing::outdent);
    }

    pub(super) fn undo(&mut self, _: &Undo, window: &mut Window, cx: &mut Context<Self>) {
        self.travel(Document::undo, window, cx);
    }

    pub(super) fn redo(&mut self, _: &Redo, window: &mut Window, cx: &mut Context<Self>) {
        self.travel(Document::redo, window, cx);
    }

    pub(super) fn travel(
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

    pub(super) fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        let range = self.selection(cx).range();
        if !range.is_empty() {
            let text = self.text(cx).slice(range).to_owned();
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    pub(super) fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        self.copy(&Copy, window, cx);
        self.change(EditKind::Command, window, cx, |document, _| {
            let range = document.selection().range();
            let caret = Selection::caret(range.start);
            (!range.is_empty()).then(|| Transaction::replace(range, "").select(caret))
        });
    }

    pub(super) fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else { return };
        self.insert(&text, EditKind::Command, window, cx);
    }

    /// Inserts text, with the line endings the document uses.
    pub(super) fn insert(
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
}

pub(super) fn formatted(
    format: Format,
    document: &Document,
    view: &DisplayDocument,
) -> Option<Transaction> {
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
