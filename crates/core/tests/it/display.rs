use std::{ops::Range, sync::Arc};

use plainleaf_core::{
    Block, BlockKind, Change, DisplayDocument, Object, Projection, Reveal, Span, SpanKind, Style,
};

fn span(range: Range<usize>, kind: SpanKind) -> Span {
    Span { range, kind, style: Style::default() }
}

fn block(len: usize, spans: Vec<Span>) -> Arc<Block> {
    Arc::new(Block { kind: BlockKind::Paragraph, len, containers: vec![], spans, top: true })
}

/// `> a **b**` followed by a newline.
const QUOTED: &str = "> a **b**\n";

fn quoted_bold() -> Arc<Block> {
    block(
        10,
        vec![
            span(0..2, SpanKind::Prefix),
            span(2..4, SpanKind::Text),
            span(4..6, SpanKind::Marker(4..9)),
            span(6..7, SpanKind::Text),
            span(7..9, SpanKind::Marker(4..9)),
            span(9..10, SpanKind::End),
        ],
    )
}

fn blocks(lens: &[usize]) -> DisplayDocument {
    let blocks = lens.iter().map(|&len| block(len, vec![span(0..len, SpanKind::Text)]));
    DisplayDocument::new(blocks.collect())
}

#[test]
fn syntax_is_hidden_away_from_the_caret() {
    let shown = Projection::new(&quoted_bold(), QUOTED, &Reveal::Nothing);
    assert_eq!(shown.text, "a b");
}

#[test]
fn syntax_appears_when_the_caret_touches_its_element() {
    let shown = Projection::new(&quoted_bold(), QUOTED, &Reveal::Touching(4..4));
    assert_eq!(shown.text, "a **b**");
}

#[test]
fn syntax_stays_hidden_when_the_caret_is_elsewhere_in_the_block() {
    let shown = Projection::new(&quoted_bold(), QUOTED, &Reveal::Touching(2..2));
    assert_eq!(shown.text, "a b");
}

#[test]
fn source_positions_in_hidden_syntax_map_to_the_text_beside_it() {
    let shown = Projection::new(&quoted_bold(), QUOTED, &Reveal::Nothing);
    assert_eq!(shown.from_source(0), 0);
    assert_eq!(shown.from_source(5), 2);
    assert_eq!(shown.from_source(6), 2);
    assert_eq!(shown.from_source(9), 3);
}

#[test]
fn shown_positions_prefer_the_text_on_their_left() {
    let shown = Projection::new(&quoted_bold(), QUOTED, &Reveal::Nothing);
    assert_eq!(shown.to_source(0), 2);
    assert_eq!(shown.to_source(2), 4);
    assert_eq!(shown.to_source(3), 7);
}

#[test]
fn an_object_takes_one_placeholder_until_the_caret_touches_it() {
    let math = Object::Math { tex: "x".into(), display: false };
    let block = block(4, vec![span(0..3, SpanKind::Object(math)), span(3..4, SpanKind::Text)]);
    assert_eq!(Projection::new(&block, "$x$!", &Reveal::Nothing).text, "\u{FFFC}!");
    assert_eq!(Projection::new(&block, "$x$!", &Reveal::Touching(1..1)).text, "$x$!");
}

#[test]
fn positions_inside_replaced_text_map_to_its_edges() {
    let block =
        block(6, vec![span(0..5, SpanKind::Replaced("&".into())), span(5..6, SpanKind::Text)]);
    let shown = Projection::new(&block, "&amp;b", &Reveal::Nothing);
    assert_eq!(shown.text, "&b");
    assert_eq!(shown.from_source(3), 0);
    assert_eq!(shown.to_source(1), 5);
}

#[test]
fn trailing_space_is_shown_only_up_to_the_caret() {
    let block = block(4, vec![span(0..1, SpanKind::Text), span(1..4, SpanKind::Space)]);
    assert_eq!(Projection::new(&block, "a   ", &Reveal::Nothing).text, "a");
    assert_eq!(Projection::new(&block, "a   ", &Reveal::Touching(2..2)).text, "a ");
}

#[test]
fn soft_breaks_show_as_spaces_and_hard_breaks_as_newlines() {
    let spans = vec![
        span(0..1, SpanKind::Text),
        span(1..3, SpanKind::Break { hard: false }),
        span(3..4, SpanKind::Text),
        span(4..5, SpanKind::Break { hard: true }),
        span(5..6, SpanKind::Text),
    ];
    let shown = Projection::new(&block(6, spans), "a\r\nb\nc", &Reveal::Nothing);
    assert_eq!(shown.text, "a b\nc");
}

#[test]
fn part_of_a_block_can_be_projected_alone() {
    let shown = Projection::part(&quoted_bold(), QUOTED, 2..9, &Reveal::Nothing);
    assert_eq!(shown.text, "a b");
    assert_eq!(shown.to_source(3), 7);
}

#[test]
fn block_lookup_uses_the_block_that_starts_at_an_offset() {
    let doc = blocks(&[3, 2, 0]);
    assert_eq!(doc.block_at(2), 0);
    assert_eq!(doc.block_at(3), 1);
    assert_eq!(doc.block_at(5), 2);
    assert_eq!(doc.range(1), 3..5);
}

#[test]
fn unchanged_blocks_keep_their_ids_around_a_change() {
    let mut doc = blocks(&[1, 2, 3]);
    let before: Vec<_> = (0..3).map(|at| doc.id(at)).collect();
    doc.apply(Change { replaced: 1..2, blocks: vec![block(9, vec![]), block(8, vec![])] });
    assert_eq!(doc.id(0), before[0]);
    assert_eq!(doc.id(3), before[2]);
    assert!(!before.contains(&doc.id(1)));
    assert_eq!(doc.range(3), 18..21);
}

#[test]
fn reconciling_equal_blocks_changes_nothing() {
    let mut doc = blocks(&[1, 2, 3]);
    let middle = doc.id(1);
    let change = doc.reconcile(blocks(&[1, 2, 3]).blocks().to_vec());
    assert!(change.replaced.is_empty() && change.blocks.is_empty());
    assert_eq!(doc.id(1), middle);
}

#[test]
fn reconciling_repeated_blocks_finds_a_minimal_insertion() {
    let mut doc = blocks(&[1, 1]);
    let change = doc.reconcile(blocks(&[1, 1, 1]).blocks().to_vec());
    assert_eq!(change.replaced, 2..2);
    assert_eq!(doc.len(), 3);
}

#[test]
fn caret_skips_line_prefixes_in_both_directions() {
    let doc = DisplayDocument::new(vec![
        block(2, vec![span(0..1, SpanKind::Text), span(1..2, SpanKind::End)]),
        quoted_bold(),
    ]);
    // Offsets 2 and 3 are before and inside the "> " prefix.
    assert_eq!(doc.caret_stop(2, true), 4);
    assert_eq!(doc.caret_stop(3, false), 1);
    assert_eq!(doc.caret_stop(4, true), 4);
}

#[test]
fn caret_stops_at_the_document_start_even_when_it_is_a_prefix() {
    let doc = DisplayDocument::new(vec![quoted_bold()]);
    assert_eq!(doc.caret_stop(1, false), 2);
}

#[test]
fn the_source_projection_shows_everything_but_the_line_ending() {
    let shown = Projection::source(&quoted_bold(), QUOTED);
    assert_eq!(shown.text, "> a **b**");
    assert_eq!(shown.from_source(9), 9);
    assert_eq!(shown.to_source(4), 4);
    let syntax = shown.runs.iter().filter(|run| run.kind == plainleaf_core::RunKind::Syntax);
    assert_eq!(syntax.map(|run| run.range.clone()).collect::<Vec<_>>(), [0..2, 4..6, 7..9]);
}

#[test]
fn the_source_projection_keeps_lines_apart() {
    let spans = vec![
        span(0..1, SpanKind::Text),
        span(1..3, SpanKind::Break { hard: false }),
        span(3..4, SpanKind::Text),
        span(4..6, SpanKind::End),
    ];
    let shown = Projection::source(&block(6, spans), "a\r\nb\r\n");
    assert_eq!(shown.text, "a\nb");
    assert_eq!(shown.to_source(2), 3);
}
