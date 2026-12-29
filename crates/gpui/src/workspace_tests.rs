use std::{fs, path::Path, sync::Arc, time::Duration};

use gpui::{
    Action, Decorations, Modifiers, MouseButton, TestAppContext, Tiling, VisualTestContext, point,
    px,
};
use plainleaf_app::{
    parts::Parts,
    settings::{Appearance, Settings},
};
use plainleaf_core::Selection;
use plainleaf_markdown::MarkdownParser;
use plainleaf_render::{Figures, HtmlExporter, SyntectHighlighter};
use tempfile::TempDir;

use super::*;
use crate::{keys, media::Media, store::Folders};

fn parts() -> Parts {
    Parts {
        parser: Arc::new(|| Box::new(MarkdownParser::default())),
        highlighter: Arc::new(SyntectHighlighter),
        figures: Arc::new(Figures),
        exporter: Arc::new(HtmlExporter),
    }
}

struct Files {
    dir: TempDir,
    /// The app's own files.
    app: TempDir,
}

impl Files {
    fn new() -> Self {
        Self { dir: TempDir::new().unwrap(), app: TempDir::new().unwrap() }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().canonicalize().unwrap().join(name)
    }

    fn write(&self, name: &str, text: impl AsRef<[u8]>) -> PathBuf {
        fs::write(self.path(name), text).unwrap();
        self.path(name)
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.path(name)).unwrap()
    }

    fn folders(&self) -> Folders {
        let app = self.app.path();
        Folders { config: app.join("config"), state: app.join("state") }
    }
}

/// Starts the app with one window.
fn start<'a>(
    cx: &'a mut TestAppContext,
    files: &Files,
    open: &[&Path],
) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let paths: Vec<_> = open.iter().map(|path| path.to_path_buf()).collect();
    let folders = files.folders();
    cx.update(|cx| {
        Store::install(parts(), folders, cx);
        keys::bind(&Store::global(cx).read(cx).shortcuts.clone(), cx);
        // Real threads may not wake the test, so nothing is told when a
        // picture is ready.
        let media = Store::global(cx).read(cx).media.clone();
        media.update(cx, |media, cx| {
            let palette = media.palette.clone();
            *media = Media::new(parts(), cx.svg_renderer(), palette, Arc::new(|| {}));
        });
    });
    let (workspace, cx) = cx.add_window_view(Workspace::new);
    cx.update(|window, cx| {
        workspace.update(cx, |workspace, cx| workspace.open_paths(&paths, window, cx));
    });
    cx.run_until_parked();
    (workspace, cx)
}

fn act(action: impl Action, cx: &mut VisualTestContext) {
    cx.dispatch_action(action);
    cx.run_until_parked();
}

fn titles(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<String> {
    workspace.read_with(cx, |workspace, cx| {
        workspace.tabs.iter().map(|tab| tab.session.read(cx).title()).collect()
    })
}

fn text(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> String {
    workspace.read_with(cx, |workspace, cx| {
        workspace.tab().session.read(cx).buffer.document().text().as_str().to_owned()
    })
}

fn is_dirty(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> bool {
    workspace.read_with(cx, |workspace, cx| workspace.tab().session.read(cx).is_dirty())
}

#[gpui::test]
fn a_new_window_has_an_untitled_document_ready_for_typing(cx: &mut TestAppContext) {
    let files = Files::new();
    let (workspace, cx) = start(cx, &files, &[]);
    cx.simulate_input("hi");
    assert_eq!(titles(&workspace, cx), ["Untitled"]);
    assert_eq!(text(&workspace, cx), "hi");
}

#[gpui::test]
fn an_opened_file_replaces_an_unused_document(cx: &mut TestAppContext) {
    let files = Files::new();
    let note = files.write("note.md", "text");
    let (workspace, cx) = start(cx, &files, &[&note]);
    assert_eq!(titles(&workspace, cx), ["note.md"]);
}

#[gpui::test]
fn opening_a_file_twice_shows_the_tab_it_has(cx: &mut TestAppContext) {
    let files = Files::new();
    let (a, b) = (files.write("a.md", "a"), files.write("b.md", "b"));
    let (workspace, cx) = start(cx, &files, &[&a, &b, &a]);
    assert_eq!(titles(&workspace, cx), ["a.md", "b.md"]);
    assert_eq!(text(&workspace, cx), "a");
}

#[gpui::test]
fn a_file_that_is_not_text_is_refused_with_a_message(cx: &mut TestAppContext) {
    let files = Files::new();
    let image = files.write("image.md", [0xff, 0xfe, 0x00]);
    let (workspace, cx) = start(cx, &files, &[&image]);
    assert_eq!(titles(&workspace, cx), ["Untitled"]);
    let notice = workspace.read_with(cx, |workspace, _| workspace.notice.clone());
    assert!(notice.unwrap().contains("image.md"));
}

#[gpui::test]
fn saving_writes_the_file(cx: &mut TestAppContext) {
    let files = Files::new();
    let note = files.write("note.md", "b");
    let (workspace, cx) = start(cx, &files, &[&note]);
    cx.simulate_input("a");
    assert_eq!(files.read("note.md"), "b");
    act(Save, cx);
    assert_eq!(files.read("note.md"), "ab");
    assert!(!is_dirty(&workspace, cx));
}

#[gpui::test]
fn saving_an_untitled_document_asks_where(cx: &mut TestAppContext) {
    let files = Files::new();
    let (workspace, cx) = start(cx, &files, &[]);
    cx.simulate_input("a");
    act(Save, cx);
    let target = files.path("new.md");
    cx.simulate_new_path_selection(|_| Some(target));
    cx.run_until_parked();
    assert_eq!(files.read("new.md"), "a");
    assert_eq!(titles(&workspace, cx), ["new.md"]);
}

#[gpui::test]
fn saving_over_someone_elses_change_asks_first(cx: &mut TestAppContext) {
    let files = Files::new();
    let note = files.write("note.md", "b");
    let (_, cx) = start(cx, &files, &[&note]);
    cx.simulate_input("a");
    files.write("note.md", "theirs");
    act(Save, cx);
    assert_eq!(files.read("note.md"), "theirs");
    cx.simulate_prompt_answer("Overwrite");
    cx.run_until_parked();
    assert_eq!(files.read("note.md"), "ab");
}

#[gpui::test]
fn a_conflict_can_be_solved_by_reloading(cx: &mut TestAppContext) {
    let files = Files::new();
    let note = files.write("note.md", "b");
    let (workspace, cx) = start(cx, &files, &[&note]);
    cx.simulate_input("a");
    files.write("note.md", "theirs");
    act(Save, cx);
    cx.simulate_prompt_answer("Reload");
    cx.run_until_parked();
    assert_eq!(text(&workspace, cx), "theirs");
}

#[gpui::test]
fn closing_a_clean_tab_needs_no_answer(cx: &mut TestAppContext) {
    let files = Files::new();
    let (a, b) = (files.write("a.md", "a"), files.write("b.md", "b"));
    let (workspace, cx) = start(cx, &files, &[&a, &b]);
    act(CloseTab, cx);
    assert_eq!(titles(&workspace, cx), ["a.md"]);
}

#[gpui::test]
fn closing_unsaved_work_can_be_cancelled(cx: &mut TestAppContext) {
    let files = Files::new();
    let (workspace, cx) = start(cx, &files, &[]);
    cx.simulate_input("a");
    act(CloseTab, cx);
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    assert_eq!(text(&workspace, cx), "a");
}

#[gpui::test]
fn closing_unsaved_work_can_save_it(cx: &mut TestAppContext) {
    let files = Files::new();
    let (a, b) = (files.write("a.md", ""), files.write("b.md", ""));
    let (workspace, cx) = start(cx, &files, &[&a, &b]);
    cx.simulate_input("new");
    act(CloseTab, cx);
    cx.simulate_prompt_answer("Save");
    cx.run_until_parked();
    assert_eq!(files.read("b.md"), "new");
    assert_eq!(titles(&workspace, cx), ["a.md"]);
}

#[gpui::test]
fn the_window_stays_open_until_unsaved_work_is_settled(cx: &mut TestAppContext) {
    let files = Files::new();
    let (_, cx) = start(cx, &files, &[]);
    cx.simulate_input("a");
    assert!(!cx.simulate_close());
    cx.run_until_parked();
    assert!(cx.has_pending_prompt());
}

#[gpui::test]
fn unsaved_work_survives_a_crash(cx: &mut TestAppContext) {
    let files = Files::new();
    let (_, cx) = start(cx, &files, &[]);
    cx.simulate_input("precious");
    cx.executor().advance_clock(Duration::from_secs(2));
    cx.run_until_parked();
    let texts = cx.update(|_, cx| {
        Store::global(cx).update(cx, |store, _| store.finish_drafts());
        Store::install(parts(), files.folders(), cx);
        let restored = Store::global(cx).update(cx, |store, cx| store.restore(cx));
        let text = |session: &Entity<Session>| {
            session.read(cx).buffer.document().text().as_str().to_owned()
        };
        restored.iter().map(text).collect::<Vec<_>>()
    });
    assert_eq!(texts, ["precious"]);
}

#[gpui::test]
fn saved_work_leaves_no_recovery_copy(cx: &mut TestAppContext) {
    let files = Files::new();
    let note = files.write("note.md", "");
    let (_, cx) = start(cx, &files, &[&note]);
    cx.simulate_input("a");
    cx.executor().advance_clock(Duration::from_secs(2));
    act(Save, cx);
    cx.executor().advance_clock(Duration::from_secs(2));
    cx.run_until_parked();
    let count = cx.update(|_, cx| {
        Store::global(cx).update(cx, |store, _| store.finish_drafts());
        Store::install(parts(), files.folders(), cx);
        Store::global(cx).update(cx, |store, cx| store.restore(cx)).len()
    });
    assert_eq!(count, 0);
}

#[gpui::test]
fn a_clean_document_follows_its_file(cx: &mut TestAppContext) {
    let files = Files::new();
    let note = files.write("note.md", "old");
    let (workspace, cx) = start(cx, &files, &[&note]);
    files.write("note.md", "new");
    cx.update(|window, cx| {
        workspace.update(cx, |workspace, cx| workspace.check_files(window, cx));
    });
    assert_eq!(text(&workspace, cx), "new");
}

#[gpui::test]
fn the_split_views_scroll_together(cx: &mut TestAppContext) {
    let files = Files::new();
    let note = files.write("note.md", "A paragraph.\n\n".repeat(500));
    let (workspace, cx) = start(cx, &files, &[&note]);
    act(SetLayout(Layout::Split), cx);
    cx.update(|_, cx| {
        let editor = workspace.read(cx).tab().source.clone();
        editor.update(cx, |editor, cx| editor.scroll_to(1400, cx));
    });
    cx.run_until_parked();
    let blocks = workspace.read_with(cx, |workspace, cx| {
        let tab = workspace.tab();
        (tab.source.read(cx).position().block, tab.preview.read(cx).position().block)
    });
    assert!(blocks.0 > 100);
    assert_eq!(blocks.0, blocks.1);
}

#[gpui::test]
fn finding_selects_the_next_match(cx: &mut TestAppContext) {
    let files = Files::new();
    let note = files.write("note.md", "one two one");
    let (workspace, cx) = start(cx, &files, &[&note]);
    act(Find, cx);
    cx.simulate_input("one");
    act(FindNext, cx);
    let selection = workspace.read_with(cx, |workspace, cx| {
        workspace.tab().session.read(cx).buffer.document().selection()
    });
    assert_eq!(selection, Selection::new(8, 11));
}

#[gpui::test]
fn replacing_all_is_one_undo_step(cx: &mut TestAppContext) {
    let files = Files::new();
    let note = files.write("note.md", "one two one");
    let (workspace, cx) = start(cx, &files, &[&note]);
    act(Replace, cx);
    cx.simulate_input("one");
    cx.update(|window, cx| {
        workspace.update(cx, |workspace, cx| {
            workspace.set_replacement("1", cx);
            workspace.replace_all(window, cx);
        });
    });
    assert_eq!(text(&workspace, cx), "1 two 1");
    act(Dismiss, cx);
    act(Undo, cx);
    assert_eq!(text(&workspace, cx), "one two one");
}

#[gpui::test]
fn the_outline_and_word_count_follow_the_text(cx: &mut TestAppContext) {
    let files = Files::new();
    let note = files.write("note.md", "# Title\n\nthree more words");
    let (workspace, cx) = start(cx, &files, &[&note]);
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    workspace.read_with(cx, |workspace, _| {
        let info = &workspace.tab().info;
        assert_eq!(info.outline[0].title, "Title");
        assert_eq!(info.statistics.words, 4);
    });
}

#[gpui::test]
fn the_sidebar_lists_the_opened_folder(cx: &mut TestAppContext) {
    let files = Files::new();
    files.write("a.md", "");
    fs::create_dir(files.path("sub")).unwrap();
    files.write("sub/b.md", "");
    let (workspace, cx) = start(cx, &files, &[]);
    cx.update(|_, cx| {
        workspace.update(cx, |workspace, cx| {
            workspace.show_folder(files.path(""), cx);
            workspace.sidebar.toggle(&files.path("sub"));
        });
    });
    let names = workspace.read_with(cx, |workspace, _| {
        workspace.sidebar.rows().iter().map(|row| (row.depth, row.name.clone())).collect::<Vec<_>>()
    });
    let expected = [(0, "sub"), (1, "b.md"), (0, "a.md")];
    assert_eq!(names, expected.map(|(depth, name)| (depth, name.to_owned())));
}

#[gpui::test]
fn exporting_writes_a_page(cx: &mut TestAppContext) {
    let files = Files::new();
    let note = files.write("note.md", "# Title");
    let (_, cx) = start(cx, &files, &[&note]);
    act(ExportHtml, cx);
    let target = files.path("note.html");
    cx.simulate_new_path_selection(|_| Some(target));
    cx.run_until_parked();
    let page = files.read("note.html");
    assert!(page.contains("<h1 id=\"title\">Title"), "{page}");
}

#[gpui::test]
fn a_link_to_a_heading_scrolls_there(cx: &mut TestAppContext) {
    let files = Files::new();
    let source = format!("{}# Far away\n\n{}", "text\n\n".repeat(200), "text\n\n".repeat(200));
    let note = files.write("note.md", source);
    let (workspace, cx) = start(cx, &files, &[&note]);
    cx.update(|window, cx| {
        workspace.update(cx, |workspace, cx| workspace.open_link("#far-away", window, cx));
    });
    cx.run_until_parked();
    let block =
        workspace.read_with(cx, |workspace, cx| workspace.main_editor().read(cx).position().block);
    assert!((398..=400).contains(&block), "block {block}");
}

#[gpui::test]
fn a_link_to_another_document_opens_it(cx: &mut TestAppContext) {
    let files = Files::new();
    files.write("other note.md", "b");
    let note = files.write("note.md", "a");
    let (workspace, cx) = start(cx, &files, &[&note]);
    cx.update(|window, cx| {
        workspace.update(cx, |workspace, cx| workspace.open_link("other%20note.md", window, cx));
    });
    assert_eq!(titles(&workspace, cx), ["note.md", "other note.md"]);
}

#[gpui::test]
fn a_web_link_opens_in_the_browser(cx: &mut TestAppContext) {
    let files = Files::new();
    let (workspace, cx) = start(cx, &files, &[]);
    cx.update(|window, cx| {
        workspace.update(cx, |workspace, cx| workspace.open_link("https://a.b", window, cx));
    });
    assert_eq!(cx.opened_url().as_deref(), Some("https://a.b"));
}

#[gpui::test]
fn choices_are_kept_for_the_next_launch(cx: &mut TestAppContext) {
    let files = Files::new();
    let (_, cx) = start(cx, &files, &[]);
    act(SetLayout(Layout::Source), cx);
    act(LargerText, cx);
    let settings = cx.update(|_, cx| {
        Store::install(parts(), files.folders(), cx);
        Store::global(cx).read(cx).settings.clone()
    });
    assert_eq!((settings.layout, settings.text_size), (Layout::Source, 17));
}

#[gpui::test]
fn work_that_another_window_still_shows_can_be_closed_without_asking(cx: &mut TestAppContext) {
    let files = Files::new();
    let note = files.write("note.md", "");
    let (workspace, cx) = start(cx, &files, &[&note]);
    cx.simulate_input("a");
    cx.update(|_, cx| crate::open_window(vec![note.clone()], cx));
    cx.run_until_parked();
    act(CloseTab, cx);
    assert!(!cx.has_pending_prompt());
    assert_eq!(titles(&workspace, cx), ["Untitled"]);
}

#[cfg(target_os = "linux")]
#[gpui::test]
fn escape_cancels_a_question_and_enter_accepts_it(cx: &mut TestAppContext) {
    let files = Files::new();
    let note = files.write("note.md", "b");
    let (workspace, cx) = start(cx, &files, &[&note]);
    cx.update(|_, cx| crate::dialog::install(cx));
    cx.simulate_input("a");
    act(CloseTab, cx);
    cx.simulate_keystrokes("escape");
    assert_eq!(titles(&workspace, cx), ["note.md"]);
    act(CloseTab, cx);
    cx.simulate_keystrokes("enter");
    assert_eq!(files.read("note.md"), "ab");
    assert_eq!(titles(&workspace, cx), ["Untitled"]);
}

/// Makes the desktop leave the window's frame to the app, as GNOME does.
fn draw_own_frame(tiling: Tiling, cx: &mut VisualTestContext) {
    let window = cx.update(|window, _| window.window_handle());
    cx.simulate_window_decorations_change(window, Decorations::Client { tiling });
    cx.run_until_parked();
}

#[gpui::test]
fn a_desktop_that_draws_the_frame_gets_no_second_one(cx: &mut TestAppContext) {
    let files = Files::new();
    let (_, cx) = start(cx, &files, &[]);
    assert_eq!(cx.debug_bounds("window-close"), None);
    assert_eq!(cx.debug_bounds("window-content").unwrap().origin, point(px(0.0), px(0.0)));
}

#[gpui::test]
fn the_window_draws_its_own_buttons_when_the_desktop_does_not(cx: &mut TestAppContext) {
    let files = Files::new();
    let (_, cx) = start(cx, &files, &[]);
    draw_own_frame(Tiling::default(), cx);
    let left = |name, cx: &mut VisualTestContext| cx.debug_bounds(name).unwrap().left();
    assert!(left("window-minimize", cx) < left("window-maximize", cx));
    assert!(left("window-maximize", cx) < left("window-close", cx));
}

#[gpui::test]
fn an_own_frame_leaves_room_for_the_resize_edges(cx: &mut TestAppContext) {
    let files = Files::new();
    let (_, cx) = start(cx, &files, &[]);
    draw_own_frame(Tiling::default(), cx);
    assert_eq!(cx.debug_bounds("window-content").unwrap().origin, point(px(10.0), px(10.0)));
}

#[gpui::test]
fn a_maximized_window_fills_the_screen(cx: &mut TestAppContext) {
    let files = Files::new();
    let (_, cx) = start(cx, &files, &[]);
    draw_own_frame(Tiling::tiled(), cx);
    let size = cx.update(|window, _| window.viewport_size());
    assert_eq!(cx.debug_bounds("window-content").unwrap().size, size);
}

#[gpui::test]
fn the_close_button_asks_about_unsaved_work(cx: &mut TestAppContext) {
    let files = Files::new();
    let (_, cx) = start(cx, &files, &[]);
    draw_own_frame(Tiling::default(), cx);
    cx.simulate_input("a");
    let button = cx.debug_bounds("window-close").unwrap().center();
    cx.simulate_click(button, Modifiers::none());
    cx.run_until_parked();
    assert!(cx.has_pending_prompt());
}

#[gpui::test]
fn the_close_button_closes_a_saved_window(cx: &mut TestAppContext) {
    let files = Files::new();
    let (_, cx) = start(cx, &files, &[]);
    draw_own_frame(Tiling::default(), cx);
    let button = cx.debug_bounds("window-close").unwrap().center();
    cx.simulate_click(button, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 0);
}

fn active(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> String {
    workspace.read_with(cx, |workspace, cx| workspace.tab().session.read(cx).title())
}

fn activate(workspace: &Entity<Workspace>, index: usize, cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        workspace.update(cx, |workspace, cx| workspace.activate(index, window, cx));
    });
    cx.run_until_parked();
}

/// Presses at one point, moves in steps, and lets go at another.
fn drag(from: Point<Pixels>, to: Point<Pixels>, cx: &mut VisualTestContext) {
    let button = MouseButton::Left;
    cx.simulate_mouse_down(from, button, Modifiers::none());
    for step in 1..=4 {
        let at = from + (to - from) * (step as f32 / 4.0);
        cx.simulate_mouse_move(at, button, Modifiers::none());
        cx.run_until_parked();
    }
    cx.simulate_mouse_up(to, button, Modifiers::none());
    cx.run_until_parked();
}

fn three_tabs<'a>(
    cx: &'a mut TestAppContext,
    files: &Files,
) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let [a, b, c] = ["a", "b", "c"].map(|name| files.write(&format!("{name}.md"), name));
    start(cx, files, &[&a, &b, &c])
}

#[gpui::test]
fn reopening_brings_a_closed_tab_back_to_its_place(cx: &mut TestAppContext) {
    let files = Files::new();
    let (workspace, cx) = three_tabs(cx, &files);
    activate(&workspace, 0, cx);
    act(CloseTab, cx);
    assert_eq!(titles(&workspace, cx), ["b.md", "c.md"]);
    act(ReopenTab, cx);
    assert_eq!(titles(&workspace, cx), ["a.md", "b.md", "c.md"]);
    assert_eq!(active(&workspace, cx), "a.md");
}

#[gpui::test]
fn reopening_twice_brings_back_two_tabs(cx: &mut TestAppContext) {
    let files = Files::new();
    let (workspace, cx) = three_tabs(cx, &files);
    act(CloseTab, cx);
    act(CloseTab, cx);
    act(ReopenTab, cx);
    act(ReopenTab, cx);
    assert_eq!(titles(&workspace, cx), ["a.md", "b.md", "c.md"]);
}

#[gpui::test]
fn reopening_brings_back_work_that_was_not_saved(cx: &mut TestAppContext) {
    let files = Files::new();
    let (workspace, cx) = start(cx, &files, &[]);
    cx.simulate_input("precious");
    act(CloseTab, cx);
    cx.simulate_prompt_answer("Don’t Save");
    cx.run_until_parked();
    assert_eq!(text(&workspace, cx), "");
    act(ReopenTab, cx);
    assert_eq!(text(&workspace, cx), "precious");
    assert!(is_dirty(&workspace, cx));
}

#[gpui::test]
fn work_that_was_given_up_does_not_return_at_the_next_launch(cx: &mut TestAppContext) {
    let files = Files::new();
    let (_, cx) = start(cx, &files, &[]);
    cx.simulate_input("a");
    act(CloseTab, cx);
    cx.simulate_prompt_answer("Don’t Save");
    cx.run_until_parked();
    let count = cx.update(|_, cx| {
        Store::global(cx).update(cx, |store, cx| {
            store.keep_drafts(cx);
            store.finish_drafts();
        });
        Store::install(parts(), files.folders(), cx);
        Store::global(cx).update(cx, |store, cx| store.restore(cx)).len()
    });
    assert_eq!(count, 0);
}

#[gpui::test]
fn a_deleted_file_cannot_be_reopened(cx: &mut TestAppContext) {
    let files = Files::new();
    let (workspace, cx) = three_tabs(cx, &files);
    act(CloseTab, cx);
    fs::remove_file(files.path("c.md")).unwrap();
    act(ReopenTab, cx);
    assert_eq!(titles(&workspace, cx), ["a.md", "b.md"]);
    let notice = workspace.read_with(cx, |workspace, _| workspace.notice.clone());
    assert!(notice.unwrap().contains("c.md"));
}

#[gpui::test]
fn work_reopened_beside_its_open_file_leaves_that_file_alone(cx: &mut TestAppContext) {
    let files = Files::new();
    let note = files.write("note.md", "b");
    let (workspace, cx) = start(cx, &files, &[&note]);
    cx.simulate_input("a");
    act(CloseTab, cx);
    cx.simulate_prompt_answer("Don’t Save");
    cx.run_until_parked();
    cx.update(|window, cx| {
        workspace.update(cx, |workspace, cx| workspace.open_paths(&[note], window, cx));
    });
    act(ReopenTab, cx);
    assert_eq!(titles(&workspace, cx), ["Untitled", "note.md"]);
    assert_eq!(text(&workspace, cx), "ab");
}

#[gpui::test]
fn dragging_a_tab_moves_it_and_keeps_the_shown_document(cx: &mut TestAppContext) {
    let files = Files::new();
    let (workspace, cx) = three_tabs(cx, &files);
    activate(&workspace, 1, cx);
    let place = |name, cx: &mut VisualTestContext| cx.debug_bounds(name).unwrap().center();
    let (first, last) = (place("tab-0", cx), place("tab-2", cx));
    drag(first, last, cx);
    assert_eq!(titles(&workspace, cx), ["b.md", "c.md", "a.md"]);
    assert_eq!(active(&workspace, cx), "b.md");
    drag(last, first, cx);
    assert_eq!(titles(&workspace, cx), ["a.md", "b.md", "c.md"]);
    assert_eq!(active(&workspace, cx), "b.md");
}

#[gpui::test]
fn a_middle_click_closes_a_tab(cx: &mut TestAppContext) {
    let files = Files::new();
    let (workspace, cx) = three_tabs(cx, &files);
    let first = cx.debug_bounds("tab-0").unwrap().center();
    cx.simulate_mouse_down(first, MouseButton::Middle, Modifiers::none());
    cx.simulate_mouse_up(first, MouseButton::Middle, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(titles(&workspace, cx), ["b.md", "c.md"]);
}

/// The widths of the two halves of the split view.
fn split_widths(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> (f32, f32) {
    let divider = cx.debug_bounds("divider").unwrap().center().x;
    let views = workspace.read_with(cx, |workspace, _| workspace.views);
    ((divider - views.left()).into(), (views.right() - divider).into())
}

#[gpui::test]
fn dragging_the_divider_resizes_the_split_view_and_is_kept(cx: &mut TestAppContext) {
    let files = Files::new();
    let (workspace, cx) = start(cx, &files, &[]);
    act(SetLayout(Layout::Split), cx);
    let (left, right) = split_widths(&workspace, cx);
    assert!((left - right).abs() < 2.0, "{left} and {right}");
    let from = cx.debug_bounds("divider").unwrap().center();
    drag(from, from - point(px(left / 2.0), px(0.0)), cx);
    let (left, right) = split_widths(&workspace, cx);
    assert!((left * 3.0 - right).abs() < 6.0, "{left} and {right}");
    let kept = cx.update(|_, cx| {
        Store::install(parts(), files.folders(), cx);
        Store::global(cx).read(cx).settings.split
    });
    assert!((248..=252).contains(&kept), "{kept}");
}

#[gpui::test]
fn the_divider_leaves_room_for_both_views(cx: &mut TestAppContext) {
    let files = Files::new();
    let (workspace, cx) = start(cx, &files, &[]);
    act(SetLayout(Layout::Split), cx);
    let from = cx.debug_bounds("divider").unwrap().center();
    drag(from, point(px(1.0), from.y), cx);
    let (left, right) = split_widths(&workspace, cx);
    assert!((left / (left + right) - 0.2).abs() < 0.01, "{left} and {right}");
}

#[gpui::test]
fn a_double_click_on_the_divider_makes_both_views_equal(cx: &mut TestAppContext) {
    let files = Files::new();
    let (workspace, cx) = start(cx, &files, &[]);
    act(SetLayout(Layout::Split), cx);
    let from = cx.debug_bounds("divider").unwrap().center();
    drag(from, from + point(px(100.0), px(0.0)), cx);
    let at = cx.debug_bounds("divider").unwrap().center();
    cx.simulate_event(gpui::MouseDownEvent {
        position: at,
        button: MouseButton::Left,
        click_count: 2,
        ..Default::default()
    });
    cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    let (left, right) = split_widths(&workspace, cx);
    assert!((left - right).abs() < 2.0, "{left} and {right}");
}

/// Waits until a picture is drawn and returns its middle. Pictures are
/// prepared on real threads.
fn picture(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Point<Pixels> {
    for _ in 0..1000 {
        cx.run_until_parked();
        cx.update(|_, cx| {
            Store::global(cx).read(cx).media.clone().update(cx, |_, cx| cx.notify());
        });
        cx.run_until_parked();
        let found = workspace
            .read_with(cx, |workspace, cx| workspace.main_editor().read(cx).first_picture());
        if let Some(bounds) = found {
            return bounds.center();
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("no picture was drawn");
}

fn note_with_picture(files: &Files) -> PathBuf {
    image::RgbaImage::from_pixel(60, 40, image::Rgba([200, 0, 0, 255]))
        .save(files.path("red.png"))
        .unwrap();
    files.write("note.md", "text\n\n![](red.png)")
}

fn shows_viewer(cx: &mut VisualTestContext) -> bool {
    cx.debug_bounds("viewer").is_some()
}

#[gpui::test]
fn a_click_on_a_picture_in_the_preview_enlarges_it_until_escape(cx: &mut TestAppContext) {
    let files = Files::new();
    let note = note_with_picture(&files);
    let (workspace, cx) = start(cx, &files, &[&note]);
    act(SetLayout(Layout::Preview), cx);
    let at = picture(&workspace, cx);
    cx.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
    assert!(shows_viewer(cx));
    cx.simulate_keystrokes("escape");
    assert!(!shows_viewer(cx));
}

#[gpui::test]
fn a_click_closes_an_enlarged_picture_but_moving_it_does_not(cx: &mut TestAppContext) {
    let files = Files::new();
    let note = note_with_picture(&files);
    let (workspace, cx) = start(cx, &files, &[&note]);
    act(SetLayout(Layout::Preview), cx);
    let at = picture(&workspace, cx);
    cx.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
    drag(at, at + point(px(80.0), px(0.0)), cx);
    assert!(shows_viewer(cx));
    cx.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
    assert!(!shows_viewer(cx));
}

#[gpui::test]
fn in_visual_a_picture_opens_with_the_same_click_as_a_link(cx: &mut TestAppContext) {
    let files = Files::new();
    let note = note_with_picture(&files);
    let (workspace, cx) = start(cx, &files, &[&note]);
    let at = picture(&workspace, cx);
    let modifiers = cx.update(|_, cx| Modifiers::secondary_key(cx));
    cx.simulate_click(at, modifiers);
    cx.run_until_parked();
    assert!(shows_viewer(cx));
    // The document can't be changed behind the picture.
    cx.simulate_input("x");
    cx.simulate_keystrokes("escape");
    assert_eq!(text(&workspace, cx), "text\n\n![](red.png)");
    cx.simulate_input("x");
    assert_eq!(text(&workspace, cx), "xtext\n\n![](red.png)");
    let at = picture(&workspace, cx);
    cx.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
    assert!(!shows_viewer(cx));
}

#[gpui::test]
fn a_diagram_can_be_enlarged(cx: &mut TestAppContext) {
    let files = Files::new();
    let note = files.write("note.md", "```mermaid\nflowchart LR\n  A --> B\n```");
    let (workspace, cx) = start(cx, &files, &[&note]);
    act(SetLayout(Layout::Preview), cx);
    let at = picture(&workspace, cx);
    cx.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
    assert!(shows_viewer(cx));
}

#[gpui::test]
fn math_is_not_a_picture_to_enlarge(cx: &mut TestAppContext) {
    let files = Files::new();
    let note = files.write("note.md", "$$\na+b\n$$");
    let (workspace, cx) = start(cx, &files, &[&note]);
    act(SetLayout(Layout::Preview), cx);
    let at = picture(&workspace, cx);
    cx.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
    assert!(!shows_viewer(cx));
}

#[gpui::test]
fn showing_another_tab_closes_an_enlarged_picture(cx: &mut TestAppContext) {
    let files = Files::new();
    let (note, other) = (note_with_picture(&files), files.write("b.md", "b"));
    let (workspace, cx) = start(cx, &files, &[&other, &note]);
    act(SetLayout(Layout::Preview), cx);
    let at = picture(&workspace, cx);
    cx.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
    assert!(shows_viewer(cx));
    act(NextTab, cx);
    assert_eq!(active(&workspace, cx), "b.md");
    assert!(!shows_viewer(cx));
}

#[gpui::test]
fn a_second_press_during_a_resize_makes_both_views_equal(cx: &mut TestAppContext) {
    let files = Files::new();
    let (workspace, cx) = start(cx, &files, &[]);
    act(SetLayout(Layout::Split), cx);
    let from = cx.debug_bounds("divider").unwrap().center();
    drag(from, from + point(px(100.0), px(0.0)), cx);
    let at = cx.debug_bounds("divider").unwrap().center();
    // On a slow computer the first press is still shown during the second.
    cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    cx.simulate_event(gpui::MouseDownEvent {
        position: at,
        button: MouseButton::Left,
        click_count: 2,
        ..Default::default()
    });
    cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    let (left, right) = split_widths(&workspace, cx);
    assert!((left - right).abs() < 2.0, "{left} and {right}");
}

fn shows_settings(cx: &mut VisualTestContext) -> bool {
    cx.debug_bounds("settings").is_some()
}

/// Clicks something in the settings.
fn click(name: &'static str, cx: &mut VisualTestContext) {
    let at = cx.debug_bounds(name).unwrap_or_else(|| panic!("{name} is on screen")).center();
    cx.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
}

fn kept_settings(files: &Files) -> Settings {
    Settings::load(&files.folders().config.join("settings.json"))
}

#[gpui::test]
fn the_settings_cover_the_text_until_escape(cx: &mut TestAppContext) {
    let files = Files::new();
    let (workspace, cx) = start(cx, &files, &[]);
    act(OpenSettings, cx);
    assert!(shows_settings(cx));
    cx.simulate_input("x");
    cx.simulate_keystrokes("escape");
    assert!(!shows_settings(cx));
    assert_eq!(text(&workspace, cx), "");
    cx.simulate_input("x");
    assert_eq!(text(&workspace, cx), "x");
}

#[gpui::test]
fn the_same_command_closes_the_settings(cx: &mut TestAppContext) {
    let files = Files::new();
    let (_, cx) = start(cx, &files, &[]);
    act(OpenSettings, cx);
    act(OpenSettings, cx);
    assert!(!shows_settings(cx));
}

#[gpui::test]
fn settings_are_changed_with_a_click_and_kept(cx: &mut TestAppContext) {
    let files = Files::new();
    let (_, cx) = start(cx, &files, &[]);
    act(OpenSettings, cx);
    for name in ["theme-Dark", "text-larger", "line-numbers", "remote-images"] {
        click(name, cx);
    }
    assert!(shows_settings(cx));
    let kept = kept_settings(&files);
    assert_eq!(kept.appearance, Appearance::Dark);
    assert_eq!(kept.text_size, 17);
    assert!(!kept.show_line_numbers);
    assert!(kept.load_remote_images);
}

#[gpui::test]
fn a_shortcut_can_be_changed_by_pressing_it(cx: &mut TestAppContext) {
    let files = Files::new();
    let (workspace, cx) = start(cx, &files, &[]);
    act(OpenSettings, cx);
    click("shortcut-new-tab", cx);
    cx.simulate_keystrokes("ctrl-shift-y");
    assert_eq!(kept_settings(&files).shortcuts["new-tab"], "ctrl-shift-y");
    assert_eq!(titles(&workspace, cx).len(), 1);
    cx.simulate_keystrokes("escape");
    cx.simulate_input("a");
    cx.simulate_keystrokes("ctrl-shift-y");
    assert_eq!(titles(&workspace, cx).len(), 2);
    // The usual key does nothing now.
    cx.simulate_input("b");
    cx.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-n" } else { "ctrl-n" });
    assert_eq!(titles(&workspace, cx).len(), 2);
}

#[gpui::test]
fn a_shortcut_that_is_taken_is_refused_until_another_is_pressed(cx: &mut TestAppContext) {
    let files = Files::new();
    let (_, cx) = start(cx, &files, &[]);
    act(OpenSettings, cx);
    click("shortcut-new-tab", cx);
    cx.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-s" } else { "ctrl-s" });
    assert!(cx.debug_bounds("shortcut-problem").is_some());
    assert!(kept_settings(&files).shortcuts.is_empty());
    cx.simulate_keystrokes("f5");
    assert!(cx.debug_bounds("shortcut-problem").is_none());
    assert_eq!(kept_settings(&files).shortcuts["new-tab"], "f5");
}

#[gpui::test]
fn escape_stops_waiting_for_a_shortcut_and_keeps_the_settings_open(cx: &mut TestAppContext) {
    let files = Files::new();
    let (_, cx) = start(cx, &files, &[]);
    act(OpenSettings, cx);
    click("shortcut-new-tab", cx);
    cx.simulate_keystrokes("escape");
    assert!(shows_settings(cx));
    cx.simulate_keystrokes("f5");
    assert!(kept_settings(&files).shortcuts.is_empty());
}

#[gpui::test]
fn a_shortcut_can_be_removed_and_reset(cx: &mut TestAppContext) {
    let files = Files::new();
    let (_, cx) = start(cx, &files, &[]);
    act(OpenSettings, cx);
    click("shortcut-new-tab", cx);
    cx.simulate_keystrokes("backspace");
    assert_eq!(kept_settings(&files).shortcuts["new-tab"], "");
    click("reset-new-tab", cx);
    assert!(kept_settings(&files).shortcuts.is_empty());
}
