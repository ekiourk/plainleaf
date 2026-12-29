use std::sync::Arc;

use gpui::TestAppContext;
use plainleaf_app::{parts::Parts, theme};
use plainleaf_core::{DisplayDocument, Parser, Text};
use plainleaf_markdown::MarkdownParser;
use plainleaf_render::{Figures, HtmlExporter, SyntectHighlighter};

use super::*;

const WIDTH: f32 = 400.0;

fn parts() -> Parts {
    Parts {
        parser: Arc::new(|| Box::new(MarkdownParser::default())),
        highlighter: Arc::new(SyntectHighlighter),
        figures: Arc::new(Figures),
        exporter: Arc::new(HtmlExporter),
    }
}

/// Lays out the first block of `source`.
fn layout(cx: &mut TestAppContext, source: &str, view: ViewKind, reveal: Reveal) -> BlockLayout {
    let display =
        DisplayDocument::new(MarkdownParser::default().update(&Text::new(source), &[]).blocks);
    cx.add_empty_window().update(|window, cx| {
        let mut media = Media::new(parts(), cx.svg_renderer(), theme::light(), Arc::new(|| {}));
        let input = BlockInput {
            block: display.block(0),
            source: &source[display.range(0)],
            view,
            reveal,
            width: WIDTH,
            text_size: 16.0,
            is_gap: false,
            section: None,
            first_line: 0,
            folder: None,
        };
        BlockLayout::new(&input, &mut media, window)
    })
}

fn visual(cx: &mut TestAppContext, source: &str) -> BlockLayout {
    layout(cx, source, ViewKind::Visual, Reveal::Nothing)
}

/// The offsets reached by clicking on the caret of each given offset.
fn clicked(layout: &BlockLayout, offsets: Range<usize>) -> Vec<usize> {
    offsets
        .map(|offset| {
            let caret = layout.caret(offset);
            let middle = point(px(caret.x), px(caret.top + caret.height / 2.0));
            layout.offset_at(middle).unwrap()
        })
        .collect()
}

#[gpui::test]
fn clicking_a_caret_position_returns_its_offset(cx: &mut TestAppContext) {
    let layout = visual(cx, "plain words");
    assert_eq!(clicked(&layout, 0..12), (0..12).collect::<Vec<_>>());
}

#[gpui::test]
fn wrapped_text_keeps_its_caret_positions(cx: &mut TestAppContext) {
    let source = "word ".repeat(30);
    let layout = visual(cx, source.trim_end());
    assert!(layout.caret(140).top > layout.caret(0).top);
    assert_eq!(clicked(&layout, 0..140), (0..140).collect::<Vec<_>>());
}

#[gpui::test]
fn source_shows_a_caret_position_for_every_marker(cx: &mut TestAppContext) {
    let layout = layout(cx, "**a** b", ViewKind::Source, Reveal::Nothing);
    assert_eq!(clicked(&layout, 0..8), (0..8).collect::<Vec<_>>());
}

#[gpui::test]
fn hidden_markers_take_no_space(cx: &mut TestAppContext) {
    let layout = visual(cx, "**a** b");
    assert_eq!(layout.caret(0).x, layout.caret(2).x);
}

#[gpui::test]
fn revealed_markers_take_space(cx: &mut TestAppContext) {
    let layout = layout(cx, "**a** b", ViewKind::Visual, Reveal::Touching(3..3));
    assert!(layout.caret(2).x > layout.caret(0).x);
}

#[gpui::test]
fn a_heading_is_taller_than_a_paragraph(cx: &mut TestAppContext) {
    let heading = visual(cx, "# a").height;
    assert!(heading > visual(cx, "a").height);
}

#[gpui::test]
fn a_link_is_found_under_its_text_only(cx: &mut TestAppContext) {
    let layout = visual(cx, "[go](https://a.b) on");
    let on_link = layout.caret(2);
    let after = layout.caret(19);
    let at = |caret: CaretBounds| point(px(caret.x + 1.0), px(caret.top + 4.0));
    assert_eq!(layout.link_at(at(on_link)).as_deref(), Some("https://a.b"));
    assert_eq!(layout.link_at(at(after)), None);
}

#[gpui::test]
fn a_task_can_be_clicked(cx: &mut TestAppContext) {
    let layout = visual(cx, "- [x] done");
    let controls: Vec<_> = layout.controls.iter().map(|(_, control)| *control).collect();
    assert_eq!(controls, [Control::Task { checked: true }]);
}

#[gpui::test]
fn a_code_card_offers_languages_and_can_be_copied(cx: &mut TestAppContext) {
    let layout = visual(cx, "```rust\nlet a = 1;\n```");
    let controls: Vec<_> = layout.controls.iter().map(|(_, control)| *control).collect();
    assert_eq!(controls, [Control::Language, Control::Copy]);
}

#[gpui::test]
fn table_cells_sit_beside_each_other(cx: &mut TestAppContext) {
    let layout = visual(cx, "| a | b |\n|---|---|\n| c | d |");
    let (a, b, c) = (layout.caret(2), layout.caret(6), layout.caret(22));
    assert_eq!(a.top, b.top);
    assert!(b.x > a.x);
    assert_eq!(a.x, c.x);
    assert!(c.top > a.top);
}

#[gpui::test]
fn a_wide_table_fits_the_page(cx: &mut TestAppContext) {
    let cell = "many words ".repeat(20);
    let layout = visual(cx, &format!("| a | {cell} |\n|---|---|\n| c | {cell} |"));
    let right = layout.shapes.iter().map(|shape| f32::from(shape.bounds.right()));
    assert!(right.fold(0.0, f32::max) <= WIDTH + 1.0);
}

#[gpui::test]
fn a_selection_covers_each_wrapped_line(cx: &mut TestAppContext) {
    let source = "word ".repeat(30);
    let layout = visual(cx, source.trim_end());
    let areas = layout.selection(0..149);
    let tops: Vec<_> = areas.iter().map(|area| area.origin.y).collect();
    assert!(areas.len() > 1);
    assert!(tops.is_sorted());
    assert_eq!(areas[0].origin.x, px(layout.caret(0).x));
}

#[gpui::test]
fn an_empty_selection_covers_nothing(cx: &mut TestAppContext) {
    assert!(visual(cx, "word").selection(2..2).is_empty());
}

#[gpui::test]
fn line_bounds_stop_at_the_wrap(cx: &mut TestAppContext) {
    let source = "word ".repeat(30);
    let layout = visual(cx, source.trim_end());
    let first = layout.line_bounds(0).unwrap();
    let second = layout.line_bounds(first.end + 1).unwrap();
    assert_eq!(first.start, 0);
    assert_eq!(second.start, first.end + 1);
}

#[gpui::test]
fn an_undrawn_diagram_shows_its_source(cx: &mut TestAppContext) {
    let layout = visual(cx, "```mermaid\ngraph TD\n```");
    assert!(layout.pictures.is_empty());
    assert!(layout.caret(19).x > layout.caret(11).x);
}

#[gpui::test]
fn a_comment_is_left_out_of_the_preview(cx: &mut TestAppContext) {
    assert_eq!(layout(cx, "<!-- a -->", ViewKind::Preview, Reveal::Nothing).height, 0.0);
}

#[gpui::test]
fn long_paragraphs_are_shaped_in_small_pieces(cx: &mut TestAppContext) {
    let source = "word ".repeat(2_000);
    let layout = visual(cx, source.trim_end());
    let pieces = layout.boxes[0].lines.iter().flat_map(|line| &line.pieces);
    let longest = pieces.map(|piece| piece.shaped_from.len()).max();
    assert!(longest.unwrap() <= LONGEST_PIECE);
    assert_eq!(clicked(&layout, 4_000..4_500), (4_000..4_500).collect::<Vec<_>>());
}

#[test]
fn a_piece_ends_after_a_space() {
    let text = format!("{} {}", "a".repeat(1_000), "b".repeat(1_000));
    assert_eq!(piece_end(&text, 0), 1_001);
}

#[test]
fn a_piece_without_spaces_never_splits_a_character() {
    // Each family takes 18 bytes, and 56 of them fit in 1024.
    assert_eq!(piece_end(&"👩‍👩‍👧".repeat(100), 0), 56 * 18);
}

#[gpui::test]
fn code_without_fences_offers_no_languages(cx: &mut TestAppContext) {
    let layout = visual(cx, "    let a;\n");
    let controls: Vec<_> = layout.controls.iter().map(|(_, control)| *control).collect();
    assert_eq!(controls, [Control::Copy]);
}

#[gpui::test]
fn source_text_uses_the_space_of_hidden_line_numbers(cx: &mut TestAppContext) {
    let display =
        DisplayDocument::new(MarkdownParser::default().update(&Text::new("a"), &[]).blocks);
    let left = |show_line_numbers, cx: &mut TestAppContext| {
        cx.add_empty_window().update(|window, cx| {
            let mut media = Media::new(parts(), cx.svg_renderer(), theme::light(), Arc::new(|| {}));
            media.show_line_numbers = show_line_numbers;
            let input = BlockInput {
                block: display.block(0),
                source: "a",
                view: ViewKind::Source,
                reveal: Reveal::Nothing,
                width: WIDTH,
                text_size: 16.0,
                is_gap: false,
                section: None,
                first_line: 0,
                folder: None,
            };
            let layout = BlockLayout::new(&input, &mut media, window);
            (layout.caret(0).x, layout.labels.len())
        })
    };
    assert_eq!(left(true, cx), (52.0, 1));
    assert_eq!(left(false, cx), (20.0, 0));
}
