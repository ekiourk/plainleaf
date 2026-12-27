use unicode_segmentation::UnicodeSegmentation;

const WORDS_PER_MINUTE: usize = 200;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Statistics {
    pub words: usize,
    /// Reading time, rounded up.
    pub minutes: usize,
}

impl Statistics {
    pub fn of(text: &str) -> Self {
        let words = text.unicode_words().count();
        Self { words, minutes: words.div_ceil(WORDS_PER_MINUTE) }
    }
}
