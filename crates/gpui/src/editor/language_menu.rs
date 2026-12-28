//! The list of languages for a code block.

use gpui::{ScrollStrategy, UniformListScrollHandle, uniform_list};
use plainleaf_core::Language;

use super::*;
use crate::{
    field::{Field, FieldChanged},
    keys::FindNext,
    languages::matching,
};

const ROW: f32 = 26.0;
const ROWS: usize = 9;

pub(super) struct LanguageMenu {
    block: BlockId,
    position: Point<Pixels>,
    query: Entity<Field>,
    all: Vec<Language>,
    found: Vec<Language>,
    selected: usize,
    scroll: UniformListScrollHandle,
    _subscription: Subscription,
}

impl Editor {
    /// Opens the list for a block, with its corner at `position`.
    pub(super) fn open_languages(
        &mut self,
        index: usize,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(block) = self.block_id(index, cx) else { return };
        let all = self.media.read(cx).languages();
        let query = cx.new(|cx| Field::new("Language", self.media.clone(), cx));
        query.focus_handle(cx).focus(window, cx);
        let subscription = cx.subscribe(&query, |editor, query, _: &FieldChanged, cx| {
            if let Some(menu) = &mut editor.languages {
                menu.found = matching(&menu.all, query.read(cx).text());
                menu.selected = 0;
                menu.scroll.scroll_to_item(0, ScrollStrategy::Top);
                cx.notify();
            }
        });
        self.languages = Some(LanguageMenu {
            block,
            position,
            query,
            found: matching(&all, ""),
            all,
            selected: 0,
            scroll: UniformListScrollHandle::new(),
            _subscription: subscription,
        });
        cx.notify();
    }

    fn close_languages(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.languages.take().is_some() {
            self.focus.focus(window, cx);
            cx.notify();
        }
    }

    fn choose_language(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = &self.languages else { return };
        let (block, selected) = (menu.block, menu.selected);
        let chosen = menu.found.get(selected).map(|language| language.tags[0].clone());
        self.close_languages(window, cx);
        let Some(tag) = chosen else { return };
        self.document.update(cx, |session, cx| {
            let buffer = &mut session.buffer;
            let display = buffer.display();
            // The block is gone if something else changed the document.
            let index = (0..display.len()).find(|&index| display.id(index) == block);
            let change = index
                .and_then(|index| editing::set_language(buffer.document(), display, index, &tag));
            if let Some(transaction) = change {
                buffer.edit(|document| document.apply(transaction, EditKind::Command));
                cx.notify();
            }
        });
        window.notify_text_input_changed(&self.focus);
    }

    fn move_in_languages(&mut self, motion: Motion, cx: &mut Context<Self>) -> bool {
        let Some(menu) = &mut self.languages else { return false };
        let last = menu.found.len().saturating_sub(1);
        menu.selected = match motion {
            Motion::Down => (menu.selected + 1).min(last),
            Motion::Up => menu.selected.saturating_sub(1),
            Motion::PageDown => (menu.selected + ROWS).min(last),
            Motion::PageUp => menu.selected.saturating_sub(ROWS),
            _ => return false,
        };
        menu.scroll.scroll_to_item(menu.selected, ScrollStrategy::Nearest);
        cx.notify();
        true
    }

    pub(super) fn render_languages(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let menu = self.languages.as_ref()?;
        let palette = self.media.read(cx).palette.clone();
        let rows = uniform_list(
            "language-rows",
            menu.found.len(),
            cx.processor(|editor, range: Range<usize>, _, cx| {
                range.map(|index| editor.render_language(index, cx)).collect()
            }),
        );
        let height = px(ROW * menu.found.len().min(ROWS) as f32);
        let list = div()
            .id("languages")
            .debug_selector(|| "languages".into())
            .role(Role::Menu)
            .aria_label("Languages")
            .occlude()
            .w(px(240.0))
            .p_1()
            .flex()
            .flex_col()
            .gap_1()
            .rounded_lg()
            .border_1()
            .border_color(color(palette.border))
            .bg(color(palette.panel))
            .text_color(color(palette.text))
            .text_size(px(13.0))
            .shadow_lg()
            .child(menu.query.clone())
            .child(rows.h(height).track_scroll(&menu.scroll))
            .when(menu.found.is_empty(), |list| {
                let none = div().px_3().py_1().text_color(color(palette.muted));
                list.child(none.child("No language found"))
            })
            .capture_action(cx.listener(|editor, action: &Move, _, cx| {
                if editor.move_in_languages(action.motion, cx) {
                    cx.stop_propagation();
                }
            }))
            .on_action(cx.listener(|editor, _: &FindNext, window, cx| {
                editor.choose_language(window, cx);
            }))
            .on_action(cx.listener(|editor, _: &Dismiss, window, cx| {
                editor.close_languages(window, cx);
            }))
            // Commands for the text wait until the list is closed.
            .on_action(|_: &Format, _, _| {})
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down_out(cx.listener(|editor, _, window, cx| {
                editor.close_languages(window, cx);
            }));
        let popup = anchored().position(menu.position).snap_to_window_with_margin(px(8.0));
        Some(deferred(popup.child(list)))
    }

    fn render_language(&self, index: usize, cx: &mut Context<Self>) -> gpui::AnyElement {
        let palette = self.media.read(cx).palette.clone();
        let row = self
            .languages
            .as_ref()
            .and_then(|menu| Some((menu.found.get(index)?.name.clone(), index == menu.selected)));
        let Some((name, is_selected)) = row else { return div().into_any_element() };
        div()
            .id(("language", index))
            .role(Role::MenuItem)
            .aria_label(name.clone())
            .aria_selected(is_selected)
            .flex()
            .items_center()
            .w_full()
            .h(px(ROW))
            .px_3()
            .rounded_md()
            .cursor_pointer()
            .when(is_selected, |item| item.bg(color(palette.selection)))
            .hover(|style| style.bg(color(palette.selection)))
            .child(div().truncate().child(name))
            .on_click(cx.listener(move |editor, _, window, cx| {
                if let Some(menu) = &mut editor.languages {
                    menu.selected = index;
                }
                editor.choose_language(window, cx);
            }))
            .into_any_element()
    }
}
