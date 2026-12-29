//! The settings, shown over the text.

use gpui::{
    AnyElement, App, Context, Div, Entity, EventEmitter, FocusHandle, Focusable, FontWeight,
    Keystroke, Role, SharedString, Stateful, Subscription, Toggled, Window, div, prelude::*, px,
};
use plainleaf_app::settings::Appearance;
use plainleaf_core::Palette;

use crate::{
    chrome::{act, button, icon_button},
    colors::color,
    keys::*,
    shortcuts::{Command, Shortcuts},
    store::Store,
    workspace::CloseCover,
};

const WIDTH: f32 = 620.0;

pub struct SettingsScreen {
    store: Entity<Store>,
    /// The command that waits for its new shortcut.
    recording: Option<Recording>,
    /// Why a command didn't get the shortcut.
    problem: Option<(&'static str, String)>,
    focus: FocusHandle,
    _subscription: Subscription,
}

struct Recording {
    id: &'static str,
    _keys: Subscription,
}

impl EventEmitter<CloseCover> for SettingsScreen {}

impl Focusable for SettingsScreen {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl SettingsScreen {
    pub fn new(store: Entity<Store>, cx: &mut Context<Self>) -> Self {
        Self {
            _subscription: cx.observe(&store, |_, _, cx| cx.notify()),
            store,
            recording: None,
            problem: None,
            focus: cx.focus_handle(),
        }
    }

    /// Takes the next keys as the command's shortcut, whatever they do now.
    fn record(&mut self, id: &'static str, window: &Window, cx: &mut Context<Self>) {
        let (this, own_window) = (cx.weak_entity(), window.window_handle());
        let keys = cx.intercept_keystrokes(move |event, window, cx| {
            if window.window_handle() != own_window {
                return;
            }
            cx.stop_propagation();
            // The screen is gone if this fails.
            let _ = this.update(cx, |screen, cx| screen.pressed(&event.keystroke, cx));
        });
        self.recording = Some(Recording { id, _keys: keys });
        self.problem = None;
        cx.notify();
    }

    fn pressed(&mut self, keys: &Keystroke, cx: &mut Context<Self>) {
        let Some(Recording { id, .. }) = self.recording else { return };
        if keys.is_modifier_key() {
            return;
        }
        let shortcuts = self.store.read(cx).shortcuts.clone();
        let is_plain = keys.modifiers.number_of_modifiers() == 0;
        self.problem = None;
        let chosen = match keys.key.as_str() {
            "escape" if is_plain => None,
            "backspace" | "delete" if is_plain => Some(String::new()),
            _ => {
                if let Some(problem) = shortcuts.problem(id, keys, cx) {
                    self.problem = Some((id, problem));
                    cx.notify();
                    return;
                }
                Some(shortcuts.write(keys))
            }
        };
        self.recording = None;
        if let Some(chosen) = chosen {
            self.store.update(cx, |store, cx| {
                store.change_shortcuts(cx, |shortcuts| {
                    shortcuts.insert(id.to_owned(), chosen);
                });
            });
        }
        cx.notify();
    }

    fn reset(&mut self, id: &'static str, cx: &mut Context<Self>) {
        self.recording = None;
        let problem = self.store.read(cx).shortcuts.reset_problem(id, cx);
        if problem.is_none() {
            self.store.update(cx, |store, cx| {
                store.change_shortcuts(cx, |shortcuts| {
                    shortcuts.remove(id);
                });
            });
        }
        self.problem = problem.map(|problem| (id, problem));
        cx.notify();
    }

    fn reset_all(&mut self, cx: &mut Context<Self>) {
        self.recording = None;
        self.problem = None;
        self.store
            .update(cx, |store, cx| store.change_shortcuts(cx, |shortcuts| shortcuts.clear()));
        cx.notify();
    }

    fn render_general(&self, palette: &Palette, cx: &App) -> Vec<AnyElement> {
        let settings = &self.store.read(cx).settings;
        let themes = [
            ("System", Appearance::System),
            ("Light", Appearance::Light),
            ("Dark", Appearance::Dark),
        ];
        let themes = themes.into_iter().map(|(name, value)| {
            let is_active = settings.appearance == value;
            let id = SharedString::from(format!("theme-{name}"));
            button(id.clone(), format!("{name} theme"), palette)
                .debug_selector(move || id.to_string())
                .aria_toggled(toggled(is_active))
                .when(is_active, |button| {
                    button.bg(color(palette.selection)).font_weight(FontWeight::SEMIBOLD)
                })
                .child(name)
                .on_click(act(SetAppearance(value)))
        });
        let size = div()
            .flex()
            .items_center()
            .gap_1()
            .child(
                button("text-smaller", "Smaller text", palette)
                    .child("−")
                    .on_click(act(SmallerText)),
            )
            .child(div().w(px(24.0)).flex().justify_center().child(settings.text_size.to_string()))
            .child(
                button("text-larger", "Larger text", palette)
                    .debug_selector(|| "text-larger".into())
                    .child("+")
                    .on_click(act(LargerText)),
            );
        let numbers = switch("line-numbers", "Line numbers", settings.show_line_numbers, palette)
            .on_click(act(ToggleLineNumbers));
        let images = switch(
            "remote-images",
            "Load images from the web",
            settings.load_remote_images,
            palette,
        )
        .on_click(act(ToggleRemoteImages));
        vec![
            title("General", palette).into_any_element(),
            row("Theme", "", palette)
                .child(div().flex().gap_1().children(themes))
                .into_any_element(),
            row("Text size", "", palette).child(size).into_any_element(),
            row("Line numbers", "Beside the text in Source and Split.", palette)
                .child(numbers)
                .into_any_element(),
            row(
                "Load images from the web",
                "The website that holds an image can see that you opened the document.",
                palette,
            )
            .child(images)
            .into_any_element(),
        ]
    }

    fn render_shortcuts(&self, palette: &Palette, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let shortcuts = self.store.read(cx).shortcuts.clone();
        let reset = shortcuts.commands.iter().any(|command| command.is_changed).then(|| {
            button("reset-all", "Use all the usual shortcuts again", palette)
                .text_color(color(palette.accent))
                .child("Reset all")
                .on_click(cx.listener(|screen, _, _, cx| screen.reset_all(cx)))
        });
        let help =
            "Click a shortcut, then press the new keys. Backspace removes it, Escape keeps it.";
        let mut all = vec![
            title("Shortcuts", palette)
                .flex()
                .justify_between()
                .items_center()
                .children(reset)
                .into_any_element(),
            div().text_color(color(palette.muted)).child(help).into_any_element(),
        ];
        let mut group = "";
        for command in &shortcuts.commands {
            if command.group != group {
                group = command.group;
                let name = div().pt_4().pb_1().text_color(color(palette.muted)).child(group);
                all.push(name.into_any_element());
            }
            all.push(self.render_shortcut(command, &shortcuts, palette, cx));
        }
        all
    }

    fn render_shortcut(
        &self,
        command: &Command,
        shortcuts: &Shortcuts,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = command.id;
        let is_recording = self.recording.as_ref().is_some_and(|recording| recording.id == id);
        let label = match shortcuts.label(command) {
            _ if is_recording => "Press the keys…".to_owned(),
            none if none.is_empty() => "None".to_owned(),
            keys => keys,
        };
        let name = SharedString::from(format!("shortcut-{id}"));
        let border = if is_recording { palette.accent } else { palette.border };
        let keys = button(name.clone(), format!("{}: {label}", command.name), palette)
            .debug_selector(move || name.to_string())
            .min_w(px(130.0))
            .justify_center()
            .border_1()
            .border_color(color(border))
            .child(label)
            .on_click(cx.listener(move |screen, _, window, cx| screen.record(id, window, cx)));
        let reset = command.is_changed.then(|| {
            let name = SharedString::from(format!("reset-{id}"));
            button(name.clone(), format!("Reset “{}”", command.name), palette)
                .debug_selector(move || name.to_string())
                .text_color(color(palette.accent))
                .child("Reset")
                .on_click(cx.listener(move |screen, _, _, cx| screen.reset(id, cx)))
        });
        let problem = self.problem.as_ref().filter(|(of, _)| *of == id).map(|(_, problem)| {
            div()
                .id("shortcut-problem")
                .debug_selector(|| "shortcut-problem".into())
                .role(Role::Alert)
                .pb_1()
                .flex()
                .justify_end()
                .text_color(color(palette.caution))
                .child(problem.clone())
        });
        div()
            .child(
                row(command.name, "", palette)
                    .child(div().flex().items_center().gap_1().children(reset).child(keys)),
            )
            .children(problem)
            .into_any_element()
    }
}

impl Render for SettingsScreen {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = self.store.read(cx).media.read(cx).palette.clone();
        let close = icon_button("close", "Close settings", &palette)
            .id("close-settings")
            .on_click(cx.listener(|_, _, _, cx| cx.emit(CloseCover)));
        let heading = div()
            .flex()
            .items_center()
            .justify_between()
            .child(div().text_size(px(22.0)).font_weight(FontWeight::SEMIBOLD).child("Settings"))
            .child(close);
        let content = div()
            .w_full()
            .max_w(px(WIDTH))
            .mx_auto()
            .px_4()
            .py_6()
            .child(heading)
            .children(self.render_general(&palette, cx))
            .children(self.render_shortcuts(&palette, cx));
        div()
            .id("settings")
            .debug_selector(|| "settings".into())
            .role(Role::Dialog)
            .aria_label("Settings")
            .key_context("Cover")
            .track_focus(&self.focus)
            .absolute()
            .size_full()
            .occlude()
            .overflow_y_scroll()
            .bg(color(palette.background))
            .child(content)
            .on_action(cx.listener(|_, _: &Dismiss, _, cx| cx.emit(CloseCover)))
    }
}

fn title(name: &'static str, palette: &Palette) -> Div {
    div()
        .mt_6()
        .mb_2()
        .pb_1()
        .border_b_1()
        .border_color(color(palette.border))
        .child(div().text_size(px(15.0)).font_weight(FontWeight::SEMIBOLD).child(name))
}

/// A setting's name and what it means. The control goes to the right.
fn row(name: &'static str, help: &'static str, palette: &Palette) -> Div {
    let help = (!help.is_empty()).then(|| div().text_color(color(palette.muted)).child(help));
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_4()
        .min_h(px(34.0))
        .py_1()
        .child(div().min_w_0().child(name).children(help))
}

fn switch(id: &'static str, name: &'static str, is_on: bool, palette: &Palette) -> Stateful<Div> {
    let track = if is_on { palette.accent } else { palette.muted };
    button(id, name, palette)
        .debug_selector(|| id.into())
        .role(Role::Switch)
        .aria_toggled(toggled(is_on))
        .child(
            div()
                .flex()
                .w(px(32.0))
                .h(px(18.0))
                .p(px(2.0))
                .rounded_full()
                .bg(color(track))
                .when(is_on, |track| track.justify_end())
                .child(div().size(px(14.0)).rounded_full().bg(color(palette.background))),
        )
}

fn toggled(is_on: bool) -> Toggled {
    if is_on { Toggled::True } else { Toggled::False }
}
