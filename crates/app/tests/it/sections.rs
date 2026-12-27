use plainleaf_app::sections::Sections;
use plainleaf_core::{DisplayDocument, Parser, Text};
use plainleaf_markdown::MarkdownParser;

/// A document and which of its sections are open.
struct Page {
    text: String,
    display: DisplayDocument,
    sections: Sections,
}

impl Page {
    fn new(text: &str) -> Self {
        let mut page = Self {
            text: String::new(),
            display: DisplayDocument::default(),
            sections: Sections::default(),
        };
        page.set(text);
        page
    }

    fn set(&mut self, text: &str) {
        self.text = text.into();
        let text = Text::new(text);
        self.display.reconcile(MarkdownParser::default().update(&text, &[]).blocks);
        self.sections.update(&self.display, &text);
    }

    fn index(&self, text: &str) -> usize {
        self.display.block_at(self.text.find(text).unwrap())
    }

    fn is_hidden(&self, text: &str) -> bool {
        self.sections.is_hidden(self.index(text))
    }

    fn toggle(&mut self, text: &str) {
        self.sections.toggle(self.index(text));
    }
}

const TWO: &str = "<details>\n<summary>A</summary>\n\nfirst\n\n</details>\n\n\
                   <details>\n<summary>B</summary>\n\nsecond\n\n</details>\n\nafter";
const NESTED: &str = "<details open>\n<summary>Outer</summary>\n\n\
                      <details>\n<summary>Inner</summary>\n\ndeep\n\n</details>\n\n\
                      outside\n\n</details>\n\nafter";

#[test]
fn a_section_starts_closed_and_hides_only_its_content() {
    let page = Page::new(TWO);
    assert!(page.is_hidden("first") && page.is_hidden("second"));
    assert!(!page.is_hidden("A</summary>") && !page.is_hidden("after"));
}

#[test]
fn a_section_marked_as_open_starts_open() {
    assert!(!Page::new(NESTED).is_hidden("outside"));
}

#[test]
fn toggling_opens_one_section() {
    let mut page = Page::new(TWO);
    page.toggle("<summary>A");
    assert!(!page.is_hidden("first"));
    assert!(page.is_hidden("second"));
}

#[test]
fn a_closed_section_hides_open_ones_inside() {
    let mut page = Page::new(NESTED);
    page.toggle("<summary>Inner");
    page.toggle("<summary>Outer");
    assert!(page.is_hidden("deep") && page.is_hidden("outside"));
}

#[test]
fn showing_a_block_opens_everything_around_it() {
    let mut page = Page::new(NESTED);
    page.toggle("<summary>Outer");
    let deep = page.index("deep");
    assert!(page.sections.show(deep));
    assert!(!page.is_hidden("deep"));
}

#[test]
fn a_section_without_an_end_hides_nothing() {
    let page = Page::new("<details>\n<summary>A</summary>\n\ntext");
    assert!(!page.is_hidden("text"));
    assert_eq!(page.sections.is_open(0), None);
}

#[test]
fn a_section_can_end_on_the_last_line_of_a_paragraph() {
    let page = Page::new("<details>\n<summary>A</summary>\n\nend</details>\n\nafter");
    assert!(page.is_hidden("end"));
    assert!(!page.is_hidden("after"));
}

#[test]
fn a_section_stays_open_while_its_summary_is_edited() {
    let mut page = Page::new(TWO);
    page.toggle("<summary>A");
    page.set(&TWO.replace("A</summary>", "New</summary>"));
    assert!(!page.is_hidden("first"));
    assert!(page.is_hidden("second"));
}

#[test]
fn a_section_stays_open_when_another_is_added_before_it() {
    let mut page = Page::new(TWO);
    page.toggle("<summary>B");
    page.set(&format!("<details>\n<summary>C</summary>\n\nnew\n\n</details>\n\n{TWO}"));
    assert!(!page.is_hidden("second"));
    assert!(page.is_hidden("new"));
}
