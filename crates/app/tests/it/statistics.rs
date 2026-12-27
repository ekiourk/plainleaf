use plainleaf_app::statistics::Statistics;

#[test]
fn markup_and_punctuation_are_not_words() {
    assert_eq!(Statistics::of("# Hello, **world**\n\n- it's 1.5\n").words, 4);
}

#[test]
fn reading_time_rounds_up_from_the_first_word() {
    assert_eq!(Statistics::of("").minutes, 0);
    assert_eq!(Statistics::of("one").minutes, 1);
    // 200 words a minute
    assert_eq!(Statistics::of(&"a ".repeat(201)).minutes, 2);
}
