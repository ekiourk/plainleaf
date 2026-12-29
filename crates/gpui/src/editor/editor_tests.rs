use std::{fs, sync::Arc};

use gpui::{Modifiers, ScrollDelta, TestAppContext, VisualTestContext};
use plainleaf_app::{parts::Parts, theme};
use plainleaf_core::Selection;
use plainleaf_markdown::MarkdownParser;
use plainleaf_render::{Figures, HtmlExporter, SyntectHighlighter};

use super::*;
use crate::{keys, shortcuts::Shortcuts};

fn parts() -> Parts {
    Parts {
        parser: Arc::new(|| Box::new(MarkdownParser::default())),
        highlighter: Arc::new(SyntectHighlighter),
        figures: Arc::new(Figures),
        exporter: Arc::new(HtmlExporter),
    }
}

/// A focused editor. `¦` marks the caret.
fn open<'a>(
    cx: &'a mut TestAppContext,
    marked: &str,
    view: ViewKind,
) -> (Entity<Editor>, &'a mut VisualTestContext) {
    let caret = marked.find('¦').expect("the caret is marked");
    let text = marked.replacen('¦', "", 1);
    cx.update(|cx| keys::bind(&Shortcuts::new(&Default::default(), cx), cx));
    let (editor, cx) = cx.add_window_view(|window, cx| {
        let parts = parts();
        let media = cx.new(|cx| {
            Media::new(parts.clone(), cx.svg_renderer(), theme::light(), Arc::new(|| {}))
        });
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("note.md");
        fs::write(&path, &text).unwrap();
        let mut session = Session::open(1, &path, parts.parser, Arc::new(|| {})).unwrap();
        session.buffer.edit(|document| document.select(Selection::caret(caret)));
        let session = cx.new(|_| session);
        let editor = Editor::new(session, media, view, 16.0, window, cx);
        editor.focus.focus(window, cx);
        editor
    });
    cx.run_until_parked();
    (editor, cx)
}

fn visual<'a>(
    cx: &'a mut TestAppContext,
    marked: &str,
) -> (Entity<Editor>, &'a mut VisualTestContext) {
    open(cx, marked, ViewKind::Visual)
}

fn press(keys: &str, cx: &mut VisualTestContext) {
    let secondary = if cfg!(target_os = "macos") { "cmd-" } else { "ctrl-" };
    cx.simulate_keystrokes(&keys.replace("secondary-", secondary));
}

/// The text with `¦` at the caret, or around the selection.
fn shown(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> String {
    editor.read_with(cx, |editor, cx| {
        let document = editor.document.read(cx).buffer.document();
        let range = document.selection().range();
        let mut text = document.text().as_str().to_owned();
        text.insert(range.end, '¦');
        if !range.is_empty() {
            text.insert(range.start, '¦');
        }
        text
    })
}

/// Where the caret would be for an offset, in the window.
fn point_at(editor: &Entity<Editor>, offset: usize, cx: &mut VisualTestContext) -> Point<Pixels> {
    let bounds = cx.update(|_, cx| editor.update(cx, |editor, cx| editor.caret_bounds(offset, cx)));
    bounds.expect("the offset is on screen").center()
}

fn long_document() -> String {
    format!("¦{}", "A paragraph.\n\n".repeat(20_000))
}

#[gpui::test]
fn typing_inserts_at_the_caret(cx: &mut TestAppContext) {
    let (editor, cx) = visual(cx, "ab¦d");
    cx.simulate_input("c");
    assert_eq!(shown(&editor, cx), "abc¦d");
}

#[gpui::test]
fn enter_starts_a_new_paragraph_in_visual(cx: &mut TestAppContext) {
    let (editor, cx) = visual(cx, "one¦");
    press("enter", cx);
    cx.simulate_input("two");
    assert_eq!(shown(&editor, cx), "one\n\ntwo¦");
}

#[gpui::test]
fn enter_starts_a_new_line_in_source(cx: &mut TestAppContext) {
    let (editor, cx) = open(cx, "one¦", ViewKind::Source);
    press("enter", cx);
    assert_eq!(shown(&editor, cx), "one\n¦");
}

#[gpui::test]
fn backspace_deletes_a_whole_character(cx: &mut TestAppContext) {
    let (editor, cx) = visual(cx, "a👩‍👩‍👧¦");
    press("backspace", cx);
    assert_eq!(shown(&editor, cx), "a¦");
}

#[gpui::test]
fn undo_and_redo_restore_text_and_caret(cx: &mut TestAppContext) {
    let (editor, cx) = visual(cx, "a¦c");
    cx.simulate_input("b");
    press("secondary-z", cx);
    assert_eq!(shown(&editor, cx), "a¦c");
    press("secondary-shift-z", cx);
    assert_eq!(shown(&editor, cx), "ab¦c");
}

#[gpui::test]
fn the_right_arrow_crosses_a_paragraph_gap(cx: &mut TestAppContext) {
    let (editor, cx) = visual(cx, "one¦\n\ntwo");
    press("right", cx);
    assert_eq!(shown(&editor, cx), "one\n\n¦two");
}

#[gpui::test]
fn the_left_arrow_crosses_a_paragraph_gap(cx: &mut TestAppContext) {
    let (editor, cx) = visual(cx, "one\n\n¦two");
    press("left", cx);
    assert_eq!(shown(&editor, cx), "one¦\n\ntwo");
}

#[gpui::test]
fn the_down_arrow_keeps_its_column_across_short_lines(cx: &mut TestAppContext) {
    let (editor, cx) = open(cx, "abcd¦\nx\nabcdef", ViewKind::Source);
    press("down down", cx);
    assert_eq!(shown(&editor, cx), "abcd\nx\nabcd¦ef");
}

#[gpui::test]
fn the_up_arrow_on_the_first_line_goes_to_the_start(cx: &mut TestAppContext) {
    let (editor, cx) = visual(cx, "abc¦d");
    press("up", cx);
    assert_eq!(shown(&editor, cx), "¦abcd");
}

#[gpui::test]
fn shift_and_an_arrow_select(cx: &mut TestAppContext) {
    let (editor, cx) = visual(cx, "ab¦cd");
    press("shift-right shift-right", cx);
    assert_eq!(shown(&editor, cx), "ab¦cd¦");
}

#[gpui::test]
fn home_and_end_stay_on_the_line(cx: &mut TestAppContext) {
    let (editor, cx) = open(cx, "ab\ncd¦ef\ngh", ViewKind::Source);
    press("home", cx);
    assert_eq!(shown(&editor, cx), "ab\n¦cdef\ngh");
    press("end", cx);
    assert_eq!(shown(&editor, cx), "ab\ncdef¦\ngh");
}

#[gpui::test]
fn copying_and_pasting_keeps_the_markdown(cx: &mut TestAppContext) {
    let (editor, cx) = visual(cx, "¦**a**");
    press("secondary-a secondary-c end secondary-v", cx);
    assert_eq!(shown(&editor, cx), "**a****a**¦");
}

#[gpui::test]
fn pasted_lines_take_the_documents_line_ending(cx: &mut TestAppContext) {
    let (editor, cx) = open(cx, "a\r\n¦", ViewKind::Source);
    cx.write_to_clipboard(ClipboardItem::new_string("b\nc".into()));
    press("secondary-v", cx);
    assert_eq!(shown(&editor, cx), "a\r\nb\r\nc¦");
}

#[gpui::test]
fn the_bold_shortcut_wraps_the_selection(cx: &mut TestAppContext) {
    let (editor, cx) = visual(cx, "¦word");
    press("secondary-a secondary-b", cx);
    assert_eq!(shown(&editor, cx), "**¦word¦**");
}

#[gpui::test]
fn clicking_places_the_caret(cx: &mut TestAppContext) {
    let (editor, cx) = visual(cx, "¦one\n\ntwo **bold** end");
    let target = point_at(&editor, 20, cx);
    cx.simulate_click(target, Modifiers::none());
    assert_eq!(shown(&editor, cx), "one\n\ntwo **bold** en¦d");
}

#[gpui::test]
fn dragging_selects(cx: &mut TestAppContext) {
    let (editor, cx) = visual(cx, "one two¦");
    let (from, to) = (point_at(&editor, 1, cx), point_at(&editor, 5, cx));
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    assert_eq!(shown(&editor, cx), "o¦ne t¦wo");
}

#[gpui::test]
fn clicking_beside_a_marker_does_not_select(cx: &mut TestAppContext) {
    let (editor, cx) = visual(cx, "¦one **two** three");
    let target = point_at(&editor, 8, cx);
    cx.simulate_mouse_down(target, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(target, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(target, MouseButton::Left, Modifiers::none());
    assert_eq!(shown(&editor, cx), "one **tw¦o** three");
}

#[gpui::test]
fn a_double_click_selects_a_word(cx: &mut TestAppContext) {
    let (editor, cx) = visual(cx, "¦one two three");
    let position = point_at(&editor, 5, cx);
    cx.simulate_event(MouseDownEvent {
        button: MouseButton::Left,
        position,
        click_count: 2,
        ..Default::default()
    });
    assert_eq!(shown(&editor, cx), "one ¦two¦ three");
}

#[gpui::test]
fn clicking_a_task_box_checks_it(cx: &mut TestAppContext) {
    let (editor, cx) = visual(cx, "¦text\n\n- [ ] task");
    let text = point_at(&editor, 12, cx);
    cx.simulate_click(point(text.x - px(16.0), text.y), Modifiers::none());
    assert_eq!(shown(&editor, cx), "¦text\n\n- [x] task");
}

#[gpui::test]
fn the_preview_cannot_be_typed_in(cx: &mut TestAppContext) {
    let (editor, cx) = open(cx, "a¦", ViewKind::Preview);
    cx.simulate_input("b");
    press("enter backspace", cx);
    assert_eq!(shown(&editor, cx), "a¦");
}

#[gpui::test]
fn input_method_text_is_provisional_until_committed(cx: &mut TestAppContext) {
    let (editor, cx) = visual(cx, "a¦");
    let compose = |editor: &mut Editor, text: &str, window: &mut Window, cx: &mut Context<_>| {
        editor.replace_and_mark_text_in_range(None, text, None, window, cx);
    };
    cx.update(|window, cx| {
        editor.update(cx, |editor, cx| {
            compose(editor, "に", window, cx);
            compose(editor, "にほ", window, cx);
            assert_eq!(editor.marked_text_range(window, cx), Some(1..3));
            editor.replace_text_in_range(None, "日本", window, cx);
            assert_eq!(editor.marked_text_range(window, cx), None);
        });
    });
    assert_eq!(shown(&editor, cx), "a日本¦");
    press("secondary-z", cx);
    assert_eq!(shown(&editor, cx), "a¦");
}

#[gpui::test]
fn only_blocks_near_the_screen_are_laid_out(cx: &mut TestAppContext) {
    let (editor, cx) = visual(cx, &long_document());
    let count = editor.read_with(cx, |editor, _| editor.layouts.len());
    assert!(count > 0 && count < 200, "{count} blocks were laid out");
}

#[gpui::test]
fn the_caret_is_scrolled_into_view(cx: &mut TestAppContext) {
    let (editor, cx) = visual(cx, &long_document());
    press("secondary-end", cx);
    let end = long_document().len() - '¦'.len_utf8();
    let caret = point_at(&editor, end, cx);
    let height = cx.update(|window, _| window.viewport_size().height);
    assert!(caret.y > px(0.0) && caret.y < height);
}

#[gpui::test]
fn scrolling_stops_at_both_ends(cx: &mut TestAppContext) {
    let (editor, cx) = visual(cx, &long_document());
    let start = editor.read_with(cx, |editor, _| editor.position());
    let scroll = |lines: f32, cx: &mut VisualTestContext| {
        cx.simulate_event(ScrollEvent {
            position: point(px(300.0), px(300.0)),
            delta: ScrollDelta::Lines(point(0.0, lines)),
            ..Default::default()
        });
    };
    scroll(-100.0, cx);
    assert!(editor.read_with(cx, |editor, _| editor.position()) > start);
    scroll(500.0, cx);
    assert_eq!(editor.read_with(cx, |editor, _| editor.position()), start);
}

#[gpui::test]
fn a_slash_opens_the_block_menu_and_enter_inserts(cx: &mut TestAppContext) {
    let (editor, cx) = visual(cx, "¦");
    cx.simulate_input("/quo");
    press("enter", cx);
    assert_eq!(shown(&editor, cx), "> ¦");
    press("secondary-z", cx);
    assert_eq!(shown(&editor, cx), "/quo¦");
}

#[gpui::test]
fn escape_closes_the_block_menu(cx: &mut TestAppContext) {
    let (editor, cx) = open(cx, "¦", ViewKind::Source);
    cx.simulate_input("/quo");
    press("escape enter", cx);
    assert_eq!(shown(&editor, cx), "/quo\n¦");
}

#[gpui::test]
fn two_views_share_the_text(cx: &mut TestAppContext) {
    let (editor, cx) = visual(cx, "a¦");
    let other = cx.update(|window, cx| {
        let (document, media) =
            editor.read_with(cx, |editor, _| (editor.document.clone(), editor.media.clone()));
        cx.new(|cx| Editor::new(document, media, ViewKind::Source, 16.0, window, cx))
    });
    cx.simulate_input("b");
    assert_eq!(shown(&other, cx), "ab¦");
}

#[gpui::test]
fn screen_readers_get_the_text_without_markdown_syntax(cx: &mut TestAppContext) {
    let (editor, cx) = visual(cx, "one\n\ntwo **bo¦ld**\n\nthree");
    let text = editor.read_with(cx, |editor, cx| editor.text_at_caret(cx));
    assert_eq!(text, "two bold");
}

#[gpui::test]
fn outdated_layouts_are_dropped_while_typing(cx: &mut TestAppContext) {
    let (editor, cx) = visual(cx, "a¦");
    cx.simulate_input("bcdefghijklmnop");
    let count = editor.read_with(cx, |editor, _| editor.layouts.len());
    assert!(count <= 2, "{count} layouts are kept");
}

const SECTION: &str = "a¦\n\n<details>\n<summary>More</summary>\n\nhidden\n\n</details>\n\nafter";

fn is_on_screen(editor: &Entity<Editor>, text: &str, cx: &mut VisualTestContext) -> bool {
    editor.read_with(cx, |editor, cx| {
        let offset = editor.text(cx).as_str().find(text).unwrap();
        editor.caret_bounds(offset, cx).is_some()
    })
}

/// Clicks on the arrow of the first section.
fn click_arrow(editor: &Entity<Editor>, cx: &mut VisualTestContext) {
    let arrow = editor.read_with(cx, |editor, _| {
        editor.placed.iter().find_map(|placed| {
            let mut controls = placed.layout.controls.iter();
            let (area, _) = controls.find(|(_, control)| *control == Control::Section)?;
            Some(placed.origin + area.origin + point(px(4.0), px(8.0)))
        })
    });
    cx.simulate_click(arrow.expect("a section is on screen"), Modifiers::none());
    cx.run_until_parked();
}

#[gpui::test]
fn a_collapsible_section_opens_and_closes_with_a_click(cx: &mut TestAppContext) {
    for view in [ViewKind::Visual, ViewKind::Preview] {
        let (editor, cx) = open(cx, SECTION, view);
        assert!(!is_on_screen(&editor, "hidden", cx));
        assert!(is_on_screen(&editor, "after", cx));
        click_arrow(&editor, cx);
        assert!(is_on_screen(&editor, "hidden", cx));
        click_arrow(&editor, cx);
        assert!(!is_on_screen(&editor, "hidden", cx));
    }
}

#[gpui::test]
fn the_whole_summary_opens_a_section_in_the_preview(cx: &mut TestAppContext) {
    let (editor, cx) = open(cx, SECTION, ViewKind::Preview);
    let summary = point_at(&editor, SECTION.replace('¦', "").find("More").unwrap() + 2, cx);
    cx.simulate_click(summary, Modifiers::none());
    assert!(is_on_screen(&editor, "hidden", cx));
}

#[gpui::test]
fn source_never_hides_a_section(cx: &mut TestAppContext) {
    let (editor, cx) = open(cx, SECTION, ViewKind::Source);
    assert!(is_on_screen(&editor, "hidden", cx));
}

#[gpui::test]
fn folding_does_not_change_the_document(cx: &mut TestAppContext) {
    let (editor, cx) = visual(cx, SECTION);
    click_arrow(&editor, cx);
    assert_eq!(shown(&editor, cx), SECTION);
    assert!(!editor.read_with(cx, |editor, cx| editor.document.read(cx).is_dirty()));
}

#[gpui::test]
fn the_caret_passes_a_closed_section(cx: &mut TestAppContext) {
    let (editor, cx) = visual(cx, &SECTION.replace("a¦", "¦a"));
    press("down down", cx);
    cx.simulate_input("x");
    assert!(shown(&editor, cx).contains("x¦after"), "{}", shown(&editor, cx));
    assert!(!is_on_screen(&editor, "hidden", cx));
}

#[gpui::test]
fn a_section_opens_when_the_caret_is_sent_into_it(cx: &mut TestAppContext) {
    let (editor, cx) = visual(cx, SECTION);
    let at = SECTION.replace('¦', "").find("hidden").unwrap();
    cx.update(|window, cx| {
        editor.update(cx, |editor, cx| editor.select(Selection::caret(at), window, cx));
    });
    cx.run_until_parked();
    assert!(is_on_screen(&editor, "hidden", cx));
}

#[gpui::test]
fn going_to_a_heading_in_a_closed_section_opens_it(cx: &mut TestAppContext) {
    let (editor, cx) = open(cx, SECTION, ViewKind::Preview);
    let at = SECTION.replace('¦', "").find("hidden").unwrap();
    cx.update(|_, cx| editor.update(cx, |editor, cx| editor.scroll_to(at, cx)));
    cx.run_until_parked();
    assert!(is_on_screen(&editor, "hidden", cx));
}

#[gpui::test]
fn closing_a_section_takes_the_caret_out_of_it(cx: &mut TestAppContext) {
    let marked = SECTION.replace('¦', "").replace("hidden", "hid¦den");
    let (editor, cx) = visual(cx, &marked);
    press("right", cx);
    click_arrow(&editor, cx);
    assert!(!is_on_screen(&editor, "hidden", cx));
    assert!(shown(&editor, cx).contains("</summary>¦"));
}

/// Clicks the first control of a kind.
fn click_control(editor: &Entity<Editor>, wanted: Control, cx: &mut VisualTestContext) {
    let at = editor.read_with(cx, |editor, _| {
        editor.placed.iter().find_map(|placed| {
            let mut controls = placed.layout.controls.iter();
            let (area, _) = controls.find(|(_, control)| *control == wanted)?;
            Some(placed.origin + area.center())
        })
    });
    cx.simulate_click(at.expect("the control is on screen"), Modifiers::none());
    cx.run_until_parked();
}

#[gpui::test]
fn a_language_can_be_chosen_from_the_list(cx: &mut TestAppContext) {
    let (editor, cx) = visual(cx, "¦a\n\n```\nlet b;\n```");
    click_control(&editor, Control::Language, cx);
    assert!(cx.debug_bounds("languages").is_some());
    cx.simulate_input("rus");
    press("enter", cx);
    assert_eq!(shown(&editor, cx), "¦a\n\n```rust\nlet b;\n```");
    assert!(cx.debug_bounds("languages").is_none());
    // Typing goes to the document again.
    cx.simulate_input("x");
    assert_eq!(shown(&editor, cx), "x¦a\n\n```rust\nlet b;\n```");
}

#[gpui::test]
fn choosing_a_language_is_one_undo_step(cx: &mut TestAppContext) {
    let (editor, cx) = visual(cx, "¦a\n\n```js\nb\n```");
    click_control(&editor, Control::Language, cx);
    cx.simulate_input("rust");
    press("enter", cx);
    press("secondary-z", cx);
    assert_eq!(shown(&editor, cx), "¦a\n\n```js\nb\n```");
}

#[gpui::test]
fn the_arrow_keys_move_through_the_languages(cx: &mut TestAppContext) {
    let (editor, cx) = visual(cx, "¦a\n\n```js\nb\n```");
    click_control(&editor, Control::Language, cx);
    press("down up", cx);
    press("enter", cx);
    // Plain text is the first choice.
    assert_eq!(shown(&editor, cx), "¦a\n\n```\nb\n```");
}

#[gpui::test]
fn escape_closes_the_languages_and_changes_nothing(cx: &mut TestAppContext) {
    let (editor, cx) = visual(cx, "¦a\n\n```js\nb\n```");
    click_control(&editor, Control::Language, cx);
    cx.simulate_input("rust");
    press("escape", cx);
    assert!(cx.debug_bounds("languages").is_none());
    assert_eq!(shown(&editor, cx), "¦a\n\n```js\nb\n```");
    cx.simulate_input("x");
    assert_eq!(shown(&editor, cx), "x¦a\n\n```js\nb\n```");
}

#[gpui::test]
fn a_query_without_matches_changes_nothing(cx: &mut TestAppContext) {
    let (editor, cx) = visual(cx, "¦a\n\n```js\nb\n```");
    click_control(&editor, Control::Language, cx);
    cx.simulate_input("nonsense");
    press("down enter", cx);
    assert_eq!(shown(&editor, cx), "¦a\n\n```js\nb\n```");
}

#[gpui::test]
fn the_preview_offers_no_languages(cx: &mut TestAppContext) {
    let (editor, cx) = open(cx, "¦a\n\n```js\nb\n```", ViewKind::Preview);
    let offers = editor.read_with(cx, |editor, _| {
        let mut controls = editor.placed.iter().flat_map(|placed| &placed.layout.controls);
        controls.any(|(_, control)| *control == Control::Language)
    });
    assert!(!offers);
}
