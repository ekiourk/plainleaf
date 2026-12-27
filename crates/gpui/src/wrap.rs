use std::ops::Range;

use unicode_linebreak::linebreaks;
use unicode_segmentation::UnicodeSegmentation;

/// Breaks one paragraph into lines that fit `width`. `x` holds the position
/// of every byte and of the end. Spaces at the end of a line may stick out.
pub fn wrap(text: &str, x: &[f32], width: f32) -> Vec<Range<usize>> {
    let fits = |line: Range<usize>| {
        let content = line.start + text[line.clone()].trim_end().len();
        x[content] - x[line.start] <= width
    };
    let mut lines = vec![];
    let mut start = 0;
    let mut last_fit = 0;
    for (stop, _) in linebreaks(text) {
        if fits(start..stop) {
            last_fit = stop;
            continue;
        }
        if last_fit > start {
            lines.push(start..last_fit);
            start = last_fit;
        }
        while !fits(start..stop) {
            let mut end = start;
            for (at, character) in text[start..stop].grapheme_indices(true) {
                let next = start + at + character.len();
                if end > start && !fits(start..next) {
                    break;
                }
                end = next;
            }
            if end == stop {
                break;
            }
            lines.push(start..end);
            start = end;
        }
        last_fit = stop;
    }
    if start < text.len() || lines.is_empty() {
        lines.push(start..text.len());
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Wraps text in which every byte is one unit wide.
    fn lines(text: &str, width: f32) -> Vec<&str> {
        let x: Vec<f32> = (0..=text.len()).map(|at| at as f32).collect();
        wrap(text, &x, width).into_iter().map(|line| &text[line]).collect()
    }

    #[test]
    fn text_that_fits_stays_on_one_line() {
        assert_eq!(lines("one two", 7.0), ["one two"]);
    }

    #[test]
    fn empty_text_is_one_line() {
        assert_eq!(lines("", 5.0), [""]);
    }

    #[test]
    fn lines_break_between_words() {
        assert_eq!(lines("one two three", 8.0), ["one two ", "three"]);
    }

    #[test]
    fn a_trailing_space_does_not_force_a_break() {
        assert_eq!(lines("one two   x", 7.0), ["one two   ", "x"]);
    }

    #[test]
    fn a_word_wider_than_the_line_is_split() {
        assert_eq!(lines("a abcdefg", 3.0), ["a ", "abc", "def", "g"]);
    }

    #[test]
    fn characters_are_never_split() {
        // Each letter is two bytes, so only one fits in three units.
        assert_eq!(lines("éé", 3.0), ["é", "é"]);
    }

    #[test]
    fn a_line_always_makes_progress() {
        assert_eq!(lines("ab", 0.0), ["a", "b"]);
    }

    #[test]
    fn text_without_spaces_breaks_between_ideographs() {
        // Each character is three bytes wide.
        assert_eq!(lines("日本語", 6.0), ["日本", "語"]);
    }
}
