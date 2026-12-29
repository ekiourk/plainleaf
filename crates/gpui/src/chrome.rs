//! Everything around the text: tabs, toolbars, sidebars and the status bar.

use std::cmp::Ordering;

use gpui::{
    Action, AnyElement, App, ClickEvent, Context, Div, ElementId, EntityId, FontWeight,
    MouseButton, MouseDownEvent, MouseMoveEvent, Role, SharedString, Stateful, Toggled, Window,
    WindowButton, anchored, canvas, deferred, div, point, prelude::*, px, relative, svg,
    uniform_list,
};
use plainleaf_app::{
    editing::Snippet,
    settings::{Appearance, Layout},
};
use plainleaf_core::Palette;

use crate::{
    block_layout::TEXT_FONT,
    colors::color,
    editor::Editor,
    frame,
    keys::*,
    workspace::{FindBar, Workspace},
};

const TEXT_SIZE: f32 = 13.0;
const SIDE: f32 = 230.0;
/// Narrower windows hide the outline.
const OUTLINE_FROM: f32 = 900.0;

impl Workspace {
    pub fn render_window(&self, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let palette = self.store.read(cx).media.read(cx).palette.clone();
        let settings = self.settings(cx).clone();
        let is_wide = f32::from(window.viewport_size().width) >= OUTLINE_FROM;
        let shows_outline = settings.show_outline && is_wide && !self.tab().info.outline.is_empty();
        let tab = self.tab();
        let pane =
            |editor: &gpui::Entity<Editor>| div().flex_1().min_w_0().h_full().child(editor.clone());
        let views = match self.layout {
            Layout::Split => {
                let share = relative(settings.split as f32 / 1000.0);
                let source = div().flex_none().w(share).h_full().child(tab.source.clone());
                let line = color(palette.border);
                div()
                    .child(source)
                    .child(pane(&tab.preview).border_l_1().border_color(line))
                    .child(divider(cx).left(share))
            }
            _ => div().child(pane(self.main_editor())),
        };
        let this = cx.weak_entity();
        let measure = canvas(
            move |bounds, _, cx| {
                // The window is gone if this fails.
                let _ = this.update(cx, |workspace, _| workspace.views = bounds);
            },
            |_, (), _, _| {},
        );
        let views = views.relative().child(measure.absolute().size_full());
        let content = div()
            .relative()
            .flex()
            .flex_col()
            .font_family(TEXT_FONT)
            .text_size(px(TEXT_SIZE))
            .text_color(color(palette.text))
            .bg(color(palette.panel))
            .child(self.render_top(&palette, window, cx))
            .when(self.layout != Layout::Preview, |window| {
                window.child(self.render_format_bar(&palette, cx))
            })
            .children(self.find.as_ref().map(|find| self.render_find(find, &palette, cx)))
            .children(self.render_notice(&palette, cx))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .when(settings.show_sidebar && self.sidebar.root().is_some(), |body| {
                        body.child(self.render_folder(&palette, cx))
                    })
                    .child(views.flex_1().min_w_0().h_full().flex())
                    .when(shows_outline, |body| body.child(self.render_outline(&palette, cx)))
                    .children(self.cover.as_ref().map(|cover| cover.view.clone())),
            )
            .child(self.render_status(&palette, cx))
            .when(self.is_resizing, |window| window.child(resize_area(cx)));
        frame::around(content, &palette, window)
    }

    fn render_top(
        &self,
        palette: &Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let has_own_frame = frame::own_frame(window).is_some();
        let (left, right) = frame::buttons(cx.button_layout(), window);
        let is_maximized = window.is_maximized();
        let mut controls = |buttons: Vec<WindowButton>| {
            let buttons = buttons.into_iter();
            buttons
                .map(|button| window_button(button, is_maximized, palette, cx))
                .collect::<Vec<_>>()
        };
        let (left, right) = (controls(left), controls(right));
        let bar = div()
            .id("top")
            .flex()
            .items_center()
            .gap_1()
            .px_2()
            .h(px(42.0))
            .border_b_1()
            .border_color(color(palette.border));
        let layouts = [
            ("Source", Layout::Source),
            ("Split", Layout::Split),
            ("Preview", Layout::Preview),
            ("Visual", Layout::Visual),
        ];
        let switch: Vec<_> = layouts
            .into_iter()
            .map(|(name, layout)| {
                let is_active = self.layout == layout;
                button(name, self.hint(name, &SetLayout(layout), cx), palette)
                    .aria_toggled(if is_active { Toggled::True } else { Toggled::False })
                    .when(is_active, |button| {
                        button.bg(color(palette.background)).font_weight(FontWeight::SEMIBOLD)
                    })
                    .child(name)
                    .on_click(act(SetLayout(layout)))
            })
            .collect();
        let open = self.hint("Open", &OpenFile, cx);
        let save = self.hint("Save", &Save, cx);
        bar.when(has_own_frame, |bar| self.movable(bar, cx))
            .children(left)
            .child(icon_button("sidebar", "Folder", palette).on_click(act(ToggleSidebar)))
            .child(icon_button("open", open, palette).on_click(act(OpenFile)))
            .child(icon_button("save", save, palette).on_click(act(Save)))
            .child(self.render_tabs(palette, cx))
            // Many tabs still leave a place to grab.
            .when(has_own_frame, |bar| bar.child(div().flex_none().w(px(24.0))))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .p(px(2.0))
                    .rounded_lg()
                    .bg(color(palette.surface))
                    .children(switch),
            )
            .child(icon_button("outline", "Outline", palette).on_click(act(ToggleOutline)))
            .child(self.render_menu(palette, cx))
            .children(right)
    }

    /// Makes the empty part of the top bar work like a title bar.
    fn movable(&self, bar: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        bar.on_mouse_down(
            MouseButton::Left,
            cx.listener(|workspace, event: &MouseDownEvent, window, _| {
                // Buttons and tabs prevent the default.
                if window.default_prevented() {
                    return;
                }
                window.prevent_default();
                if event.click_count == 2 {
                    workspace.grabbed_at = None;
                    window.zoom_window();
                } else {
                    workspace.grabbed_at = Some(event.position);
                }
            }),
        )
        .on_mouse_down(MouseButton::Right, |event, window, cx| {
            cx.stop_propagation();
            window.show_window_menu(event.position);
        })
        .on_mouse_move(cx.listener(|workspace, event: &MouseMoveEvent, window, _| {
            if event.pressed_button != Some(MouseButton::Left) {
                workspace.grabbed_at = None;
            }
            // A shaky double click doesn't move the window.
            if workspace.grabbed_at.is_some_and(|at| (event.position - at).magnitude() > 3.0) {
                workspace.grabbed_at = None;
                window.start_window_move();
            }
        }))
    }

    fn render_tabs(&self, palette: &Palette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let this = cx.entity_id();
        let last = self.tabs.len() - 1;
        let move_to = |index| {
            cx.listener(move |workspace, dragged: &DraggedTab, _, cx| {
                if dragged.workspace == cx.entity_id() {
                    workspace.move_tab(dragged.index, index, cx);
                }
            })
        };
        let drop_at_end = move_to(last);
        let tabs = self.tabs.iter().enumerate().map(|(index, tab)| {
            let session = tab.session.read(cx);
            let title = SharedString::from(session.title());
            let is_dirty = session.is_dirty();
            let is_active = index == self.active;
            let label = if is_dirty { format!("{title}, unsaved") } else { title.to_string() };
            let dragged = DraggedTab { workspace: this, index, title: title.clone() };
            let (accent, tip) = (color(palette.accent), palette.clone());
            div()
                .id(("tab", index))
                .debug_selector(|| format!("tab-{index}"))
                .role(Role::Tab)
                .aria_label(label)
                .aria_selected(is_active)
                .group("tab")
                .flex()
                .flex_none()
                .items_center()
                .gap_1()
                .h(px(28.0))
                .max_w(px(200.0))
                .pl_3()
                .pr_1()
                .rounded_md()
                .cursor_pointer()
                .text_color(color(if is_active { palette.text } else { palette.muted }))
                .when(is_active, |tab| tab.bg(color(palette.background)))
                .child(div().truncate().child(title))
                .when(is_dirty, |tab| {
                    tab.child(div().size(px(6.0)).rounded_full().bg(color(palette.accent)))
                })
                .child(
                    icon_button("close", "Close tab", palette)
                        .id(("close", index))
                        .size(px(20.0))
                        .on_click(cx.listener(move |workspace, _, window, cx| {
                            cx.stop_propagation();
                            workspace.close_tab(index, window, cx);
                        })),
                )
                // Dragging a tab doesn't move the window.
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                .on_click(cx.listener(move |workspace, _, window, cx| {
                    workspace.activate(index, window, cx);
                }))
                .on_aux_click(cx.listener(move |workspace, event: &ClickEvent, window, cx| {
                    if event.is_middle_click() {
                        workspace.close_tab(index, window, cx);
                    }
                }))
                .on_drag(dragged, move |dragged, _, _, cx| {
                    let (text, palette) = (dragged.title.clone(), tip.clone());
                    cx.new(|_| Tip { text, palette })
                })
                // A line shows on which side the tab will land.
                .drag_over::<DraggedTab>(move |tab, dragged, _, _| {
                    let tab = tab.border_color(accent);
                    match dragged.index.cmp(&index) {
                        _ if dragged.workspace != this => tab,
                        Ordering::Less => tab.border_r_2(),
                        Ordering::Greater => tab.border_l_2(),
                        Ordering::Equal => tab,
                    }
                })
                .on_drop(move_to(index))
        });
        div()
            .id("tabs")
            .role(Role::TabList)
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap_1()
            .px_1()
            .overflow_x_scroll()
            .children(tabs)
            .on_drop(drop_at_end)
            .child(icon_button("plus", "New document", palette).on_click(act(NewTab)))
    }

    /// A name with the action's shortcut.
    fn hint(&self, name: &str, action: &dyn Action, cx: &App) -> String {
        match self.store.read(cx).shortcuts.hint(action) {
            Some(keys) => format!("{name} ({keys})"),
            None => name.to_owned(),
        }
    }

    fn render_menu(&self, palette: &Palette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let settings = self.settings(cx);
        let shortcuts = self.store.read(cx).shortcuts.clone();
        let tick = |is_on: bool, name: &str| {
            if is_on { format!("✓ {name}") } else { name.to_owned() }
        };
        let appearance = |name, value| {
            (tick(settings.appearance == value, name), Some(SetAppearance(value).boxed_clone()))
        };
        let line = || (String::new(), None);
        let mut items: Vec<MenuRow> = vec![
            ("New window".into(), Some(Box::new(NewWindow))),
            ("Open folder…".into(), Some(Box::new(OpenFolder))),
            ("Reopen closed tab".into(), Some(Box::new(ReopenTab))),
            ("Save as…".into(), Some(Box::new(SaveAs))),
            ("Export as HTML…".into(), Some(Box::new(ExportHtml))),
            line(),
            ("Find".into(), Some(Box::new(Find))),
            ("Find and replace".into(), Some(Box::new(Replace))),
            line(),
            appearance("System theme", Appearance::System),
            appearance("Light theme", Appearance::Light),
            appearance("Dark theme", Appearance::Dark),
            ("Larger text".into(), Some(Box::new(LargerText))),
            ("Smaller text".into(), Some(Box::new(SmallerText))),
            (
                tick(settings.load_remote_images, "Load images from the web"),
                Some(Box::new(ToggleRemoteImages)),
            ),
        ];
        items.push(("Settings…".into(), Some(Box::new(OpenSettings))));
        if !settings.recent_files.is_empty() {
            items.push(line());
        }
        for path in &settings.recent_files {
            let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy();
            items.push((name.into_owned(), Some(Box::new(OpenRecent(path.clone())))));
        }
        let rows = items.into_iter().enumerate().map(|(index, (name, action))| {
            let Some(action) = action else {
                let line = div().h(px(1.0)).my_1().bg(color(palette.border));
                return line.into_any_element();
            };
            let keys = shortcuts.hint(&*action);
            div()
                .id(("menu-item", index))
                .role(Role::MenuItem)
                .aria_label(name.clone())
                .flex()
                .justify_between()
                .gap_4()
                .px_3()
                .py_1()
                .rounded_md()
                .cursor_pointer()
                .hover(|row| row.bg(color(palette.selection)))
                .child(div().truncate().child(name))
                .children(
                    keys.map(|keys| div().flex_none().text_color(color(palette.muted)).child(keys)),
                )
                .on_click(cx.listener(move |workspace, _, window, cx| {
                    workspace.shows_menu = false;
                    window.dispatch_action(action.boxed_clone(), cx);
                    cx.notify();
                }))
                .into_any_element()
        });
        let list = div()
            .id("menu")
            .role(Role::Menu)
            .occlude()
            .w(px(270.0))
            .p_1()
            .rounded_lg()
            .border_1()
            .border_color(color(palette.border))
            .bg(color(palette.panel))
            .shadow_lg()
            .children(rows)
            .on_mouse_down_out(cx.listener(|workspace, _, _, cx| {
                workspace.shows_menu = false;
                cx.notify();
            }));
        let more = if self.shows_menu {
            // The hint would cover the menu.
            div()
                .id("more")
                .p(px(5.0))
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                .child(icon("more", palette))
        } else {
            icon_button("more", "More", palette)
        };
        div()
            .child(more.on_click(cx.listener(|workspace, _, _, cx| {
                workspace.shows_menu = !workspace.shows_menu;
                cx.notify();
            })))
            .when(self.shows_menu, |more| {
                let popup = anchored()
                    .snap_to_window_with_margin(px(8.0))
                    .offset(point(px(0.0), px(4.0)))
                    .child(list);
                more.child(deferred(popup))
            })
    }

    fn render_format_bar(&self, palette: &Palette, cx: &App) -> impl IntoElement + use<> {
        let editor = self.main_editor().clone();
        let run = move |format: Format| {
            let editor = editor.clone();
            move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
                editor.update(cx, |editor, cx| {
                    editor.focus.clone().focus(window, cx);
                    editor.format(format, window, cx);
                });
            }
        };
        let text = |label: &'static str, name: &'static str, format| {
            button(name, self.hint(name, &format, cx), palette)
                .min_w(px(28.0))
                .justify_center()
                .child(label)
                .on_click(run(format))
        };
        let icon = |file, name: &'static str, format| {
            icon_button(file, self.hint(name, &format, cx), palette).on_click(run(format))
        };
        let gap = || div().w(px(1.0)).h(px(16.0)).mx_1().bg(color(palette.border));
        div()
            .id("format")
            .role(Role::Toolbar)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.0))
            .px_2()
            .h(px(36.0))
            .border_b_1()
            .border_color(color(palette.border))
            .child(text("H1", "Heading 1", Format::Heading(1)))
            .child(text("H2", "Heading 2", Format::Heading(2)))
            .child(text("H3", "Heading 3", Format::Heading(3)))
            .child(gap())
            .child(text("B", "Bold", Format::Bold).font_weight(FontWeight::SEMIBOLD))
            .child(text("I", "Italic", Format::Italic).italic())
            .child(text("S", "Strikethrough", Format::Strike).line_through())
            .child(text("H", "Highlight", Format::Highlight).child(
                div().absolute().bottom(px(4.0)).w(px(12.0)).h(px(2.0)).bg(color(palette.warning)),
            ))
            .child(icon("code", "Inline code", Format::Code))
            .child(icon("link", "Link", Format::Link))
            .child(gap())
            .child(icon("bullets", "Bullet list", Format::BulletList))
            .child(text("1.", "Numbered list", Format::NumberedList))
            .child(icon("tasks", "Task list", Format::TaskList))
            .child(icon("quote", "Quote", Format::Quote))
            .child(gap())
            .child(text("{ }", "Code block", Format::Insert(Snippet::Code)))
            .child(icon("table", "Table", Format::Insert(Snippet::Table { columns: 3, rows: 2 })))
            .child(icon("diagram", "Diagram", Format::Insert(Snippet::Mermaid)))
            .child(text("∑", "Math", Format::Insert(Snippet::Math)))
    }

    fn render_find(
        &self,
        find: &FindBar,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let selection = self.tab().session.read(cx).buffer.document().selection().range();
        let current = find.matches.iter().position(|found| *found == selection);
        let count = match (&find.error, current) {
            (Some(error), _) => error.clone(),
            (None, Some(current)) => format!("{} of {}", current + 1, find.matches.len()),
            (None, None) => format!("{} found", find.matches.len()),
        };
        let toggle = |label: &'static str, name: &'static str, is_on: bool| {
            button(name, name, palette)
                .aria_toggled(if is_on { Toggled::True } else { Toggled::False })
                .when(is_on, |button| button.bg(color(palette.selection)))
                .child(label)
        };
        let case = toggle("Aa", "Match case", find.case_sensitive).on_click(cx.listener(
            |workspace, _, window, cx| {
                workspace.change_find(|f| f.case_sensitive = !f.case_sensitive, window, cx);
            },
        ));
        let regex = toggle(".*", "Regular expression", find.regex).on_click(cx.listener(
            |workspace, _, window, cx| {
                workspace.change_find(|find| find.regex = !find.regex, window, cx);
            },
        ));
        div()
            .id("find")
            .role(Role::Search)
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .px_2()
            .py_1()
            .border_b_1()
            .border_color(color(palette.border))
            .child(find.query.clone())
            .child(case)
            .child(regex)
            .child(icon_button("up", "Previous match", palette).on_click(act(FindPrevious)))
            .child(icon_button("down", "Next match", palette).on_click(act(FindNext)))
            .child(div().min_w(px(70.0)).text_color(color(palette.muted)).child(count))
            .when(find.replaces, |bar| {
                bar.child(find.replacement.clone())
                    .child(
                        button("replace-one", "Replace this match", palette)
                            .child("Replace")
                            .on_click(cx.listener(|workspace, _, window, cx| {
                                workspace.replace_one(window, cx);
                            })),
                    )
                    .child(
                        button("replace-all", "Replace all matches", palette)
                            .child("All")
                            .on_click(cx.listener(|workspace, _, window, cx| {
                                workspace.replace_all(window, cx);
                            })),
                    )
            })
            .child(div().flex_1())
            .child(icon_button("close", "Close", palette).on_click(act(Dismiss)))
    }

    fn render_notice(
        &self,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let notice = self.notice.clone()?;
        Some(
            div()
                .id("notice")
                .role(Role::Status)
                .aria_label(notice.clone())
                .flex()
                .flex_none()
                .items_center()
                .justify_between()
                .px_3()
                .py_1()
                .bg(color(palette.surface))
                .border_b_1()
                .border_color(color(palette.border))
                .child(div().min_w_0().child(notice))
                .child(icon_button("close", "Hide message", palette).on_click(cx.listener(
                    |workspace, _, _, cx| {
                        workspace.notice = None;
                        cx.notify();
                    },
                ))),
        )
    }

    fn render_folder(&self, palette: &Palette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let name = self.sidebar.root().and_then(|root| root.file_name());
        let name = name.map_or_else(|| "Folder".into(), |name| name.to_string_lossy().into_owned());
        let rows = uniform_list(
            "files",
            self.sidebar.rows().len(),
            cx.processor(|workspace, range: std::ops::Range<usize>, _, cx| {
                range.map(|index| workspace.render_file(index, cx)).collect()
            }),
        );
        side_panel("folder", Role::Navigation, palette)
            .border_r_1()
            .child(panel_title(name, palette))
            .child(rows.flex_1().min_h_0())
    }

    fn render_file(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.store.read(cx).media.read(cx).palette.clone();
        // The folder may have shrunk since the list was laid out.
        let Some(row) = self.sidebar.rows().get(index).cloned() else {
            return div().into_any_element();
        };
        let is_open = self.tab().session.read(cx).path() == Some(row.path.as_path());
        let file = match (row.is_folder, row.is_open) {
            (true, true) => "down",
            (true, false) => "right",
            _ => "file",
        };
        let (path, is_folder) = (row.path, row.is_folder);
        div()
            .id(("file", index))
            .role(Role::TreeItem)
            .aria_label(row.name.clone())
            .aria_level(row.depth + 1)
            .aria_selected(is_open)
            .flex()
            .items_center()
            .gap_1()
            .h(px(26.0))
            .pl(px(8.0 + 14.0 * row.depth as f32))
            .pr_2()
            .rounded_md()
            .cursor_pointer()
            .when(is_open, |item| item.bg(color(palette.selection)))
            .hover(|item| item.bg(color(palette.surface)))
            .child(icon(file, &palette))
            .child(div().truncate().child(row.name))
            .on_click(cx.listener(move |workspace, _, window, cx| {
                if is_folder {
                    workspace.sidebar.toggle(&path);
                    cx.notify();
                } else {
                    workspace.open_paths(std::slice::from_ref(&path), window, cx);
                }
            }))
            .into_any_element()
    }

    fn render_outline(
        &self,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let rows = uniform_list(
            "headings",
            self.tab().info.outline.len(),
            cx.processor(|workspace, range: std::ops::Range<usize>, _, cx| {
                range.map(|index| workspace.render_heading(index, cx)).collect()
            }),
        );
        side_panel("outline", Role::Navigation, palette)
            .border_l_1()
            .child(panel_title("Outline".into(), palette))
            .child(rows.flex_1().min_h_0())
    }

    fn render_heading(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.store.read(cx).media.read(cx).palette.clone();
        let outline = &self.tab().info.outline;
        let Some(heading) = outline.get(index).cloned() else { return div().into_any_element() };
        let top = outline.iter().map(|heading| heading.level).min().unwrap_or(1);
        let depth = heading.level - top;
        div()
            .id(("heading", index))
            .role(Role::Link)
            .aria_label(heading.title.clone())
            .flex()
            .items_center()
            .h(px(26.0))
            .pl(px(8.0 + 12.0 * f32::from(depth)))
            .pr_2()
            .rounded_md()
            .cursor_pointer()
            .text_color(color(if depth == 0 { palette.text } else { palette.muted }))
            .hover(|item| item.bg(color(palette.surface)))
            .child(div().truncate().child(heading.title))
            .on_click(cx.listener(move |workspace, _, _, cx| workspace.go_to(heading.offset, cx)))
            .into_any_element()
    }

    fn render_status(&self, palette: &Palette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let session = self.tab().session.read(cx);
        let document = session.buffer.document();
        let head = document.selection().head;
        let line = document.text().line_at(head);
        let start = document.text().line_start(line);
        let column = document.text().slice(start..head).chars().count();
        let state = match (session.path(), session.is_dirty()) {
            (_, true) => "Unsaved changes",
            (Some(_), false) => "Saved",
            (None, false) => "",
        };
        let statistics = &self.tab().info.statistics;
        let words = match statistics.words {
            1 => "1 word".to_owned(),
            count => format!("{count} words"),
        };
        div()
            .id("status")
            .role(Role::Status)
            .flex()
            .flex_none()
            .items_center()
            .gap_4()
            .px_3()
            .h(px(26.0))
            .border_t_1()
            .border_color(color(palette.border))
            .text_size(px(12.0))
            .text_color(color(palette.muted))
            .child(state)
            .child(div().flex_1())
            .child(words)
            .child(format!("{} min read", statistics.minutes))
            .child(format!("Line {}, column {}", line + 1, column + 1))
    }
}

/// A name and what to do. Without an action it's a line.
type MenuRow = (String, Option<Box<dyn Action>>);

/// The edge between the halves of the split view.
fn divider(cx: &mut Context<Workspace>) -> Stateful<Div> {
    let wide = px(9.0);
    div()
        .id("divider")
        .debug_selector(|| "divider".into())
        .absolute()
        .ml(-wide / 2.0)
        .w(wide)
        .h_full()
        .occlude()
        .cursor_col_resize()
        .on_mouse_down(MouseButton::Left, cx.listener(grab_divider))
}

fn grab_divider(
    workspace: &mut Workspace,
    event: &MouseDownEvent,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    window.prevent_default();
    cx.stop_propagation();
    if event.click_count == 2 {
        workspace.is_resizing = false;
        workspace.center_divider(cx);
    } else {
        workspace.is_resizing = true;
    }
    cx.notify();
}

/// Covers the window during a resize, so nothing else reacts to the mouse.
fn resize_area(cx: &mut Context<Workspace>) -> impl IntoElement + use<> {
    div()
        .id("resize")
        .absolute()
        .size_full()
        .occlude()
        .cursor_col_resize()
        // The second press of a double click can come before this is gone.
        .on_mouse_down(MouseButton::Left, cx.listener(grab_divider))
        .on_mouse_move(cx.listener(|workspace, event: &MouseMoveEvent, _, cx| {
            if event.pressed_button == Some(MouseButton::Left) {
                workspace.drag_divider(event.position.x, cx);
            } else {
                // The button was released outside the window.
                workspace.drop_divider(cx);
            }
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|workspace, _, _, cx| workspace.drop_divider(cx)),
        )
}

/// A tab on its way to another place.
struct DraggedTab {
    workspace: EntityId,
    index: usize,
    title: SharedString,
}

/// Runs an action where the keyboard focus is.
pub fn act(action: impl Action) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static {
    move |_, window, cx| window.dispatch_action(action.boxed_clone(), cx)
}

pub fn icon(name: &str, palette: &Palette) -> impl IntoElement + use<> {
    svg()
        .path(format!("icons/{name}.svg"))
        .flex_none()
        .size(px(16.0))
        .text_color(color(palette.muted))
}

pub fn button(
    id: impl Into<ElementId>,
    hint: impl Into<SharedString>,
    palette: &Palette,
) -> Stateful<Div> {
    let hint = hint.into();
    let (tone, shown, tip) = (color(palette.surface), hint.clone(), palette.clone());
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(hint)
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .h(px(26.0))
        .px_2()
        .rounded_md()
        .cursor_pointer()
        .hover(move |button| button.bg(tone))
        // The text keeps the focus.
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .tooltip(move |_, cx| cx.new(|_| Tip { text: shown.clone(), palette: tip.clone() }).into())
}

pub fn icon_button(
    file: &'static str,
    hint: impl Into<SharedString>,
    palette: &Palette,
) -> Stateful<Div> {
    button(file, hint, palette).px(px(5.0)).child(icon(file, palette))
}

fn window_button(
    kind: WindowButton,
    is_maximized: bool,
    palette: &Palette,
    cx: &mut Context<Workspace>,
) -> Stateful<Div> {
    let (file, hint) = match kind {
        WindowButton::Minimize => ("minimize", "Minimize"),
        WindowButton::Maximize if is_maximized => ("restore", "Restore"),
        WindowButton::Maximize => ("maximize", "Maximize"),
        WindowButton::Close => ("close", "Close window"),
    };
    button(("window-button", kind as usize), hint, palette)
        .px(px(5.0))
        .child(icon(file, palette))
        .debug_selector(|| format!("window-{}", kind.id()))
        .on_click(cx.listener(move |workspace, _, window, cx| match kind {
            WindowButton::Minimize => window.minimize_window(),
            WindowButton::Maximize => window.zoom_window(),
            WindowButton::Close => workspace.close_window(window, cx),
        }))
}

fn side_panel(id: &'static str, role: Role, palette: &Palette) -> Stateful<Div> {
    div()
        .id(id)
        .role(role)
        .flex()
        .flex_col()
        .flex_none()
        .w(px(SIDE))
        .h_full()
        .px_2()
        .border_color(color(palette.border))
}

fn panel_title(title: String, palette: &Palette) -> impl IntoElement + use<> {
    div()
        .flex_none()
        .px_2()
        .pt_3()
        .pb_1()
        .truncate()
        .text_size(px(12.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(color(palette.muted))
        .child(title)
}

struct Tip {
    text: SharedString,
    palette: Palette,
}

impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_2()
            .py_1()
            .rounded_md()
            .border_1()
            .border_color(color(self.palette.border))
            .bg(color(self.palette.panel))
            .text_color(color(self.palette.text))
            .text_size(px(12.0))
            .font_family(TEXT_FONT)
            .child(self.text.clone())
    }
}
