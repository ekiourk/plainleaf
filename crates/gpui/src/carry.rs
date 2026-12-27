use std::ops::Range;

/// The bytes that two versions of a text share at the start and at the end.
pub fn shared(old: &str, new: &str) -> (usize, usize) {
    let head = old.bytes().zip(new.bytes()).take_while(|(a, b)| a == b).count();
    let head = old.floor_char_boundary(head).min(new.floor_char_boundary(head));
    let (old, new) = (&old.as_bytes()[head..], &new.as_bytes()[head..]);
    let tail = old.iter().rev().zip(new.iter().rev()).take_while(|(a, b)| a == b).count();
    (head, tail)
}

/// Moves marked ranges of `old` to where that text is in `new`, so colors
/// stay in place until new ones are ready.
pub fn carry_over<T: Copy>(
    old: &str,
    marks: &[(Range<usize>, T)],
    new: &str,
) -> Vec<(Range<usize>, T)> {
    let (head, tail) = shared(old, new);
    let tail_start = old.len() - tail;
    marks
        .iter()
        .filter_map(|(range, mark)| {
            let moved = if range.end <= head {
                range.clone()
            } else if range.start >= tail_start {
                range.start + new.len() - old.len()..range.end + new.len() - old.len()
            } else {
                return None;
            };
            let is_whole = new.is_char_boundary(moved.start) && new.is_char_boundary(moved.end);
            is_whole.then_some((moved, *mark))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_before_an_edit_stay_and_marks_after_it_move() {
        let marks = [(0..3, 'a'), (4..5, 'b'), (8..9, 'c')];
        assert_eq!(
            carry_over("let x = 1", &marks, "let xy = 1"),
            [(0..3, 'a'), (4..5, 'b'), (9..10, 'c')]
        );
    }

    #[test]
    fn a_mark_that_was_edited_is_dropped() {
        assert_eq!(carry_over("abc", &[(0..3, 'a')], "axc"), []);
    }

    #[test]
    fn repeated_text_is_not_counted_twice() {
        assert_eq!(shared("aa", "aaa"), (2, 0));
    }
}
