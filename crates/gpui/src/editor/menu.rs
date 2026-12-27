//! The menu of blocks that opens after typing `/`.

use super::*;

impl Editor {
    pub(super) fn update_menu(&mut self, cx: &App) {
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

    pub(super) fn menu_items(&self, cx: &App) -> Vec<(&'static str, Format)> {
        let Some(menu) = &self.menu else { return vec![] };
        let text = self.text(cx);
        slash::matching(text.slice(menu.query.start + 1..menu.query.end))
    }

    pub(super) fn move_in_menu(&mut self, motion: Motion, cx: &mut Context<Self>) -> bool {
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

    pub(super) fn accept_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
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

    pub(super) fn dismiss(&mut self, _: &Dismiss, _: &mut Window, cx: &mut Context<Self>) {
        match self.menu.take() {
            Some(menu) => {
                self.dismissed_menu = Some(menu.query.start);
                cx.notify();
            }
            None => cx.propagate(),
        }
    }

    pub(super) fn render_menu(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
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
}
