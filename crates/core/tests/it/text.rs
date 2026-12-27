use plainleaf_core::Text;
use proptest::prelude::*;

#[test]
fn empty_text_has_one_empty_line() {
    let text = Text::new("");
    assert_eq!(text.line_count(), 1);
    assert_eq!(text.line_range(0), 0..0);
}

#[test]
fn trailing_newline_opens_a_final_empty_line() {
    let text = Text::new("a\n");
    assert_eq!(text.line_count(), 2);
    assert_eq!(text.line_range(1), 2..2);
}

#[test]
fn line_range_excludes_a_crlf_ending() {
    let text = Text::new("ab\r\ncd");
    assert_eq!(text.line_range(0), 0..2);
    assert_eq!(text.line_range(1), 4..6);
}

#[test]
fn offset_at_a_line_start_belongs_to_that_line() {
    let text = Text::new("ab\ncd");
    assert_eq!(text.line_at(2), 0);
    assert_eq!(text.line_at(3), 1);
}

#[test]
fn replacing_text_updates_the_lines_after_it() {
    let mut text = Text::new("one\ntwo\nthree");
    text.replace(3..4, "\nnew\n");
    assert_eq!(text.as_str(), "one\nnew\ntwo\nthree");
    assert_eq!(text.line_range(3), 12..17);
}

#[test]
fn snapshot_is_unaffected_by_later_edits() {
    let mut text = Text::new("before");
    let snapshot = text.clone();
    text.replace(0..6, "after");
    assert_eq!(snapshot.as_str(), "before");
}

#[test]
fn utf16_offsets_count_surrogate_pairs_as_two() {
    // a = 1 unit, 😀 = 2 units and 4 bytes, é = 1 unit and 2 bytes
    let text = Text::new("a😀é!");
    assert_eq!(text.to_utf16(5), 3);
    assert_eq!(text.from_utf16(4), 7);
}

#[test]
fn utf16_offset_inside_a_surrogate_pair_rounds_to_its_start() {
    let text = Text::new("a😀");
    assert_eq!(text.from_utf16(2), 1);
}

#[test]
fn grapheme_steps_keep_a_joined_emoji_whole() {
    // Family emoji: three 4-byte people and two 3-byte joiners = 18 bytes
    let text = Text::new("x👨‍👩‍👧y");
    assert_eq!(text.next_grapheme(1), 19);
    assert_eq!(text.prev_grapheme(19), 1);
}

#[test]
fn grapheme_steps_cross_a_crlf_in_one_move() {
    let text = Text::new("a\r\nb");
    assert_eq!(text.next_grapheme(1), 3);
    assert_eq!(text.prev_grapheme(3), 1);
}

#[test]
fn grapheme_steps_stop_at_the_ends() {
    let text = Text::new("a");
    assert_eq!(text.prev_grapheme(0), 0);
    assert_eq!(text.next_grapheme(1), 1);
}

#[test]
fn word_steps_skip_punctuation_and_spaces() {
    let text = Text::new("one, two");
    assert_eq!(text.next_word(0), 3);
    assert_eq!(text.next_word(3), 8);
    assert_eq!(text.prev_word(8), 5);
    assert_eq!(text.prev_word(5), 0);
}

#[test]
fn word_at_an_offset_covers_the_whole_word() {
    let text = Text::new("say hello now");
    assert_eq!(text.word_at(6), 4..9);
}

proptest! {
    #[test]
    fn incremental_lines_match_a_fresh_text(
        start in "[ab\r\n😀]{0,20}", insert in "[ab\r\n]{0,8}", a in 0usize..40, b in 0usize..40
    ) {
        let mut text = Text::new(&start);
        let (a, b) = (text.clip(a.min(b)), text.clip(a.max(b)));
        text.replace(a..b, &insert);
        prop_assert_eq!(&text, &Text::new(text.as_str()));
    }

    #[test]
    fn utf16_round_trips_at_every_boundary(s in "[a\né😀漢]{0,40}", at in 0usize..160) {
        let text = Text::new(&s);
        let at = text.clip(at);
        prop_assert_eq!(text.from_utf16(text.to_utf16(at)), at);
    }
}
