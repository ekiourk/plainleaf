//! Questions shown inside the window, for systems without their own dialogs.

use gpui::{
    App, Context, EventEmitter, FocusHandle, Focusable, FontWeight, KeyDownEvent, PromptButton,
    PromptHandle, PromptResponse, RenderablePromptHandle, Role, Tiling, Window, div, prelude::*,
    px,
};
use plainleaf_core::Palette;

use crate::{
    block_layout::TEXT_FONT,
    colors::{color, faded},
    frame,
    store::Store,
};

pub fn install(cx: &mut App) {
    // macOS and Windows have native dialogs.
    if cfg!(target_os = "linux") {
        cx.set_prompt_builder(|_, question, detail, answers, handle, window, cx| {
            show(question, detail, answers, handle, window, cx)
        });
    }
}

fn show(
    question: &str,
    detail: Option<&str>,
    answers: &[PromptButton],
    handle: PromptHandle,
    window: &mut Window,
    cx: &mut App,
) -> RenderablePromptHandle {
    let palette = Store::global(cx).read(cx).media.read(cx).palette.clone();
    let dialog = cx.new(|cx| Dialog {
        question: question.to_owned(),
        detail: detail.unwrap_or_default().to_owned(),
        answers: answers.to_vec(),
        palette,
        focus: cx.focus_handle(),
    });
    handle.with_view(dialog, window, cx)
}

/// Enter gives the first answer and Escape the last one.
struct Dialog {
    question: String,
    detail: String,
    answers: Vec<PromptButton>,
    palette: Palette,
    focus: FocusHandle,
}

impl EventEmitter<PromptResponse> for Dialog {}

impl Focusable for Dialog {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Dialog {
    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "enter" => cx.emit(PromptResponse(0)),
            "escape" => cx.emit(PromptResponse(self.answers.len() - 1)),
            _ => {}
        }
        cx.stop_propagation();
    }
}

impl Render for Dialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = &self.palette;
        let answers = self.answers.iter().enumerate().map(|(index, answer)| {
            let is_first = index == 0;
            let (fill, text) = if is_first {
                (palette.accent, palette.background)
            } else {
                (palette.surface, palette.text)
            };
            div()
                .id(index)
                .role(Role::Button)
                .aria_label(answer.label().clone())
                .px_3()
                .py(px(5.0))
                .rounded_md()
                .cursor_pointer()
                .bg(color(fill))
                .text_color(color(text))
                .child(answer.label().clone())
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.stop_propagation();
                    cx.emit(PromptResponse(index));
                }))
        });
        let dialog = div()
            .id("dialog")
            .role(Role::AlertDialog)
            .aria_label(self.question.clone())
            .aria_description(self.detail.clone())
            .w(px(420.0))
            .p_4()
            .flex()
            .flex_col()
            .gap_2()
            .rounded_lg()
            .border_1()
            .border_color(color(palette.border))
            .bg(color(palette.panel))
            .shadow_lg()
            .child(div().font_weight(FontWeight::SEMIBOLD).child(self.question.clone()))
            .child(div().text_color(color(palette.muted)).child(self.detail.clone()))
            // The main answer sits in the corner.
            .child(div().mt_2().flex().flex_row_reverse().gap_2().children(answers));
        let tiling = frame::own_frame(window).unwrap_or(Tiling::tiled());
        let shade = div()
            .size_full()
            .occlude()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .flex()
            .items_center()
            .justify_center()
            .font_family(TEXT_FONT)
            .text_size(px(13.0))
            .text_color(color(palette.text))
            .bg(faded(palette.muted, 0.4))
            .child(dialog);
        // The shadow around the window stays clear.
        frame::margins(div().size_full(), tiling).child(frame::rounded(shade, tiling))
    }
}
