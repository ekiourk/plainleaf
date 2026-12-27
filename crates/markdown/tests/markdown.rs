use plainleaf_core::{
    Align, Block, BlockKind, Callout, Container, DisplayDocument, Marker, Object, Parser,
    Projection, Reveal, Run, RunKind, Text, contract::check_parser,
};
use plainleaf_markdown::MarkdownParser;
use proptest::prelude::*;

/// A parsed document whose blocks can be inspected with their source.
struct Parsed {
    source: String,
    blocks: Vec<(usize, std::sync::Arc<Block>)>,
}

fn parse(source: &str) -> Parsed {
    let blocks = MarkdownParser::default().update(&Text::new(source), &[]).blocks;
    let mut at = 0;
    let blocks = blocks.into_iter().map(|block| {
        at += block.len;
        (at - block.len, block)
    });
    Parsed { source: source.into(), blocks: blocks.collect() }
}

impl Parsed {
    fn block(&self, index: usize) -> &Block {
        &self.blocks[index].1
    }

    fn source(&self, index: usize) -> &str {
        let (start, block) = &self.blocks[index];
        &self.source[*start..start + block.len]
    }

    fn projection(&self, index: usize) -> Projection {
        Projection::new(self.block(index), self.source(index), &Reveal::Nothing)
    }

    fn shown(&self) -> Vec<String> {
        (0..self.blocks.len()).map(|at| self.projection(at).text).collect()
    }

    /// The shown text of the first block with its caret at `caret`.
    fn revealed(&self, caret: usize) -> String {
        let reveal = Reveal::Touching(caret..caret);
        Projection::new(self.block(0), self.source(0), &reveal).text
    }

    /// The first run in the document showing `text`.
    fn run(&self, text: &str) -> Run {
        (0..self.blocks.len())
            .flat_map(|at| {
                let shown = self.projection(at);
                shown
                    .runs
                    .clone()
                    .into_iter()
                    .map(move |run| (shown.text[run.range.clone()].to_owned(), run))
            })
            .find(|(shown, _)| shown == text)
            .unwrap_or_else(|| panic!("no run shows {text:?}"))
            .1
    }

    fn cells(&self, index: usize) -> Vec<Vec<String>> {
        let BlockKind::Table(table) = &self.block(index).kind else { panic!("not a table") };
        let cell = |cell: &std::ops::Range<usize>| {
            Projection::part(self.block(index), self.source(index), cell.clone(), &Reveal::Nothing)
                .text
        };
        table.rows.iter().map(|row| row.iter().map(cell).collect()).collect()
    }
}

const TASK: Marker = Marker::Task { checked: true, at: 3 };

#[test]
fn empty_text_is_one_blank_block() {
    assert_eq!(parse("").block(0).kind, BlockKind::Blank);
}

#[test]
fn each_blank_line_is_its_own_block() {
    assert_eq!(parse("a\n\n\nb").shown(), ["a", "", "", "b"]);
}

#[test]
fn a_final_newline_leaves_a_blank_block_for_the_caret() {
    let parsed = parse("a\n");
    assert_eq!(parsed.shown(), ["a", ""]);
    assert_eq!(parsed.block(1).len, 0);
}

#[test]
fn heading_hashes_are_hidden_and_the_level_kept() {
    let parsed = parse("## Title ##");
    assert_eq!(parsed.block(0).kind, BlockKind::Heading(2));
    assert_eq!(parsed.shown(), ["Title"]);
}

#[test]
fn heading_hashes_appear_when_the_caret_is_in_the_heading() {
    assert_eq!(parse("## Title\n").revealed(5), "## Title");
}

#[test]
fn an_empty_heading_keeps_its_level() {
    let parsed = parse("# ");
    assert_eq!(parsed.block(0).kind, BlockKind::Heading(1));
}

#[test]
fn setext_underline_is_hidden() {
    let parsed = parse("Title\n===\n");
    assert_eq!(parsed.block(0).kind, BlockKind::Heading(1));
    assert_eq!(parsed.shown()[0], "Title");
}

#[test]
fn nested_emphasis_combines_styles() {
    let run = parse("**bold _both_**").run("both");
    assert!(run.style.bold && run.style.italic);
}

#[test]
fn inline_styles_hide_their_syntax() {
    let parsed = parse("~~no~~ ==hi== `co``de`");
    assert_eq!(parsed.shown(), ["no hi co``de"]);
    assert!(parsed.run("no").style.strike);
    assert!(parsed.run("hi").style.highlight);
    assert!(parsed.run("co``de").style.code);
}

#[test]
fn only_the_touched_element_reveals_its_syntax() {
    assert_eq!(parse("**a** and *b*").revealed(3), "**a** and b");
}

#[test]
fn links_show_their_text_and_carry_the_target() {
    let parsed = parse("see [docs](http://x/y \"t\")");
    assert_eq!(parsed.shown(), ["see docs"]);
    assert_eq!(parsed.run("docs").style.link.as_deref(), Some("http://x/y"));
}

#[test]
fn reference_links_resolve_their_definition() {
    let parsed = parse("[docs][d]\n\n[d]: http://x\n");
    assert_eq!(parsed.run("docs").style.link.as_deref(), Some("http://x"));
    assert_eq!(parsed.block(2).kind, BlockKind::Definition);
}

#[test]
fn bare_urls_become_links_without_trailing_punctuation() {
    assert_eq!(
        parse("go https://a.b/c.").run("https://a.b/c").style.link.as_deref(),
        Some("https://a.b/c")
    );
}

#[test]
fn images_and_math_become_objects() {
    let parsed = parse("![cat](c.png) $a+b$");
    let objects: Vec<_> = parsed.projection(0).runs.into_iter().map(|run| run.kind).collect();
    assert_eq!(
        objects,
        [
            RunKind::Object(Object::Image { url: "c.png".into(), alt: "cat".into() }),
            RunKind::Text,
            RunKind::Object(Object::Math { tex: "a+b".into(), display: false }),
        ]
    );
}

#[test]
fn entities_escapes_and_emoji_show_their_character() {
    assert_eq!(parse(r"a &amp; b \* c &#33; :smile:").shown(), ["a & b * c ! 😄"]);
}

#[test]
fn unknown_entities_stay_as_written() {
    assert_eq!(parse("a &bogus; b & c").shown(), ["a &bogus; b & c"]);
}

#[test]
fn an_escaped_entity_stays_literal() {
    assert_eq!(parse("&amp;amp;").shown(), ["&amp;"]);
}

#[test]
fn soft_wrapped_lines_join_with_a_space() {
    assert_eq!(parse("a\nb").shown(), ["a b"]);
}

#[test]
fn both_hard_break_styles_start_a_new_line() {
    assert_eq!(parse("a  \nb\\\nc<br>d").shown(), ["a\nb\nc\nd"]);
}

#[test]
fn windows_line_endings_do_not_leak_into_the_shown_text() {
    assert_eq!(parse("a **b**\r\nc\r\n\r\nd\r\n").shown(), ["a b c", "", "d", ""]);
}

#[test]
fn trailing_space_shows_only_at_the_caret() {
    let parsed = parse("word ");
    assert_eq!(parsed.shown(), ["word"]);
    assert_eq!(parsed.revealed(5), "word ");
}

#[test]
fn html_tags_style_their_content() {
    let parsed = parse("<kbd>K</kbd> <mark>m</mark> H<sub>2</sub>");
    assert_eq!(parsed.shown(), ["K m H2"]);
    assert!(parsed.run("K").style.key);
    assert!(parsed.run("m").style.highlight);
    assert!(parsed.run("2").style.subscript);
}

#[test]
fn inline_comments_are_hidden() {
    assert_eq!(parse("a<!-- x -->b").shown(), ["ab"]);
}

#[test]
fn footnote_references_show_their_label_raised() {
    let parsed = parse("a[^n]\n\n[^n]: Note\n");
    let run = parsed.run("n");
    assert!(run.style.superscript);
    assert_eq!(
        parsed.block(2).containers,
        [Container::Footnote { label: "n".into(), first: true }]
    );
    assert_eq!(parsed.shown()[2], "Note");
}

#[test]
fn quotes_nest_and_hide_their_prefix_on_every_line() {
    let parsed = parse("> a\n> b\n> > c\n");
    assert_eq!(parsed.shown(), ["a b", "c", ""]);
    assert_eq!(parsed.block(1).containers, [Container::Quote, Container::Quote]);
}

#[test]
fn blank_lines_inside_a_quote_stay_in_it() {
    assert_eq!(parse("> a\n>\n> b\n").block(1).containers, [Container::Quote]);
}

#[test]
fn a_callout_has_a_title_block_and_content() {
    let parsed = parse("> [!TIP]\n> Go **on**\n");
    let callout = [Container::Callout(Callout::Tip)];
    assert_eq!(parsed.block(0).kind, BlockKind::CalloutTitle);
    assert_eq!(parsed.block(0).containers, callout);
    assert_eq!(parsed.block(1).containers, callout);
    assert_eq!(parsed.shown()[1], "Go on");
}

#[test]
fn list_items_carry_their_marker_on_the_first_block_only() {
    let parsed = parse("3. a\n\n   b\n4. c\n");
    let item = |number, first| Container::Item { marker: Marker::Number(number), first };
    assert_eq!(parsed.block(0).containers, [item(3, true)]);
    assert_eq!(parsed.block(2).containers, [item(3, false)]);
    assert_eq!(parsed.block(3).containers, [item(4, true)]);
}

#[test]
fn nested_items_list_every_level() {
    let parsed = parse("- a\n  - b\n");
    let item = |first| Container::Item { marker: Marker::Bullet, first };
    assert_eq!(parsed.block(1).containers, [item(false), item(true)]);
}

#[test]
fn an_empty_item_still_shows_its_marker() {
    let parsed = parse("- a\n- \n");
    assert_eq!(
        parsed.block(1).containers,
        [Container::Item { marker: Marker::Bullet, first: true }]
    );
}

#[test]
fn tasks_record_their_state_and_checkbox_position() {
    let parsed = parse("- [x] done\n");
    assert_eq!(parsed.block(0).containers, [Container::Item { marker: TASK, first: true }]);
    assert_eq!(parsed.shown()[0], "done");
}

#[test]
fn task_position_is_relative_to_its_block() {
    let parsed = parse("para\n\n> - [x] done\n");
    let marker = Marker::Task { checked: true, at: 5 };
    assert_eq!(parsed.block(2).containers[1], Container::Item { marker, first: true });
}

#[test]
fn fenced_code_shows_only_its_body() {
    let parsed = parse("```rust\nlet a;\n\nb\n```\n");
    let BlockKind::Code { language, body } = &parsed.block(0).kind else { panic!() };
    assert_eq!(language, "rust");
    assert_eq!(&parsed.source(0)[body.clone()], "let a;\n\nb");
    assert_eq!(parsed.shown()[0], "let a;\n\nb");
}

#[test]
fn fences_appear_when_the_caret_enters_the_code() {
    assert_eq!(parse("```rs\na\n```\n").revealed(7), "```rs\na\n```");
}

#[test]
fn code_in_a_nested_container_loses_its_prefix() {
    assert_eq!(parse("> - ```\n>   a\n>     b\n>   ```\n").shown()[0], "a\n  b");
}

#[test]
fn unclosed_and_empty_fences_are_code() {
    assert_eq!(parse("```\na").shown(), ["a"]);
    assert_eq!(parse("```\n```\n").shown()[0], "");
}

#[test]
fn indented_code_loses_its_indent() {
    let parsed = parse("    a\n      b\n");
    assert!(matches!(parsed.block(0).kind, BlockKind::Code { .. }));
    assert_eq!(parsed.shown()[0], "a\n  b");
}

#[test]
fn display_math_exposes_its_body() {
    let parsed = parse("$$\nx^2\n$$\n");
    let BlockKind::Math { body } = &parsed.block(0).kind else { panic!() };
    assert_eq!(&parsed.source(0)[body.clone()], "x^2");
}

#[test]
fn table_cells_show_inline_content() {
    let parsed = parse("| a | b \\| **c** |\n|---|:-:|\n| *x* |  |\n");
    assert_eq!(parsed.cells(0), [["a", "b | c"], ["x", ""]]);
    let BlockKind::Table(table) = &parsed.block(0).kind else { panic!() };
    assert_eq!(table.alignments, [Align::Left, Align::Center]);
}

#[test]
fn tables_work_without_outer_pipes_and_inside_quotes() {
    assert_eq!(parse("> a | b\n> --|--\n> 1 | 2\n").cells(0), [["a", "b"], ["1", "2"]]);
}

#[test]
fn front_matter_shows_its_yaml() {
    let parsed = parse("---\na: 1\n---\n\ntext\n");
    assert_eq!(parsed.block(0).kind, BlockKind::FrontMatter);
    assert_eq!(parsed.shown(), ["a: 1", "", "text", ""]);
}

#[test]
fn a_rule_hides_its_characters() {
    let parsed = parse("a\n\n***\n");
    assert_eq!(parsed.block(2).kind, BlockKind::Rule);
    assert_eq!(parsed.shown()[2], "");
}

#[test]
fn html_blocks_keep_their_source() {
    let parsed = parse("<div>\nx\n</div>\n");
    assert_eq!(parsed.block(0).kind, BlockKind::Html);
    assert_eq!(parsed.shown()[0], "<div>\nx\n</div>");
}

#[test]
fn only_blocks_outside_containers_mark_a_restart_point() {
    let parsed = parse("a\n\n- b\n- c\n");
    let tops: Vec<_> = parsed.blocks.iter().map(|(_, block)| block.top).collect();
    assert_eq!(tops, [true, true, true, false, true]);
}

const PARTS: &str = r"(\PC|[ \t\n\r]|\r\n|\n\n|# |> |- |  |    |1\. |- \[ \] |\*|\*\*|_|`|```|~~|==|\$|\$\$|\||\|--\||---|\[|\]\(|\)|!\[|\[\^1\]|\[\^1\]: |&amp;|<br>|<b>|<!--|-->|\\|a|b|:smile:|\[!NOTE\]|<div>|<details>|<summary>|</summary>|</details>|é|😀){0,30}";

/// Every offset the caret visits when moving one character at a time.
fn caret_walk(source: &str, forward: bool) -> Vec<usize> {
    let text = Text::new(source);
    let blocks = MarkdownParser::default().update(&text, &[]).blocks;
    let document = DisplayDocument::new(blocks);
    let step = |at: &usize| {
        let next = if forward { text.next_grapheme(*at) } else { text.prev_grapheme(*at) };
        (next != *at).then(|| document.caret_stop(next, forward)).filter(|next| next != at)
    };
    let start = if forward { document.caret_stop(0, true) } else { text.len() };
    std::iter::successors(Some(start), step).take(source.len() + 2).collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(3000))]

    #[test]
    fn the_caret_moves_steadily_to_both_ends(source in PARTS) {
        let forward = caret_walk(&source, true);
        prop_assert!(forward.is_sorted_by(|a, b| a < b), "{forward:?}");
        prop_assert_eq!(forward.last(), Some(&source.len()));
        let back = caret_walk(&source, false);
        prop_assert!(back.is_sorted_by(|a, b| a > b), "{back:?}");
        prop_assert_eq!(back.last(), Some(&forward[0]));
    }

    #[test]
    fn the_source_projection_is_the_source(source in PARTS) {
        let parsed = parse(&source);
        let shown: Vec<_> = (0..parsed.blocks.len())
            .map(|at| Projection::source(parsed.block(at), parsed.source(at)).text)
            .collect();
        prop_assert_eq!(shown.join("\n"), source.replace("\r\n", "\n"));
    }

    #[test]
    fn letters_and_digits_are_never_lost(source in "[ab1 *_`~=>#|\n-]{0,40}") {
        let parsed = parse(&source);
        let shown: String = (0..parsed.blocks.len()).map(|at| {
            let (_, block) = &parsed.blocks[at];
            let caret = Reveal::Touching(0..block.len);
            Projection::new(block, parsed.source(at), &caret).text
        }).collect();
        let count = |text: &str, c| text.matches(c).count();
        prop_assert_eq!(count(&shown, 'a'), count(&source, 'a'), "{:?}", shown);
        prop_assert_eq!(count(&shown, 'b'), count(&source, 'b'), "{:?}", shown);
    }

    #[test]
    fn any_edit_history_keeps_the_parser_contract(
        start in PARTS,
        steps in prop::collection::vec((0usize..80, 0usize..80, PARTS), 0..3),
    ) {
        check_parser(|| Box::new(MarkdownParser::default()), &start, &steps);
    }
}

#[test]
fn unchanged_blocks_are_reported_once_and_kept() {
    let mut parser = MarkdownParser::default();
    let first = parser.update(&Text::new("one\n\ntwo"), &[]).blocks;
    parser.update(&Text::new("one\n\n2"), &[]);
    assert_eq!(std::sync::Arc::strong_count(&first[0]), 2);
}

#[test]
fn a_collapsible_section_shows_its_summary_without_tags() {
    let parsed =
        parse("<details>\n<summary><b>More</b> &amp; so on</summary>\n\n*text*\n</details>\n");
    assert_eq!(parsed.shown(), ["More & so on", "", "text", "", ""]);
    assert!(parsed.run("More").style.bold);
}

#[test]
fn a_summary_can_share_the_line_with_its_section() {
    assert_eq!(parse("<details><summary>More</summary>\n\ntext").shown()[0], "More");
}

#[test]
fn a_summary_can_have_lines_of_its_own() {
    let parsed = parse("<details open>\n  <summary>\n    <h3>More</h3>\n  </summary>\n\ntext");
    assert_eq!(parsed.shown()[0], "More");
}

#[test]
fn wrappers_around_a_sections_content_are_hidden() {
    let parsed = parse("<details><summary>A</summary>\n<p>\n\ntext\n\n</p>\n</details>");
    assert_eq!(parsed.shown(), ["A", "", "text", "", ""]);
}

#[test]
fn sections_without_a_blank_line_between_them_stay_apart() {
    let one = "<details>\n<summary>A</summary>\nfirst <i>text</i>\n</details>\n";
    let two = "<details>\n<summary>B</summary>\nsecond\n</details>";
    let parsed = parse(&format!("{one}{two}"));
    assert_eq!(parsed.shown(), ["A", "first text", "", "B", "second", ""]);
}

#[test]
fn a_sections_tags_appear_when_the_caret_is_in_them() {
    let source = "<details>\n<summary>More</summary>\n\ntext\n\n</details>";
    assert_eq!(parse(source).revealed(20), "<details>\n<summary>More</summary>");
}

#[test]
fn a_section_works_inside_a_list_item() {
    let parsed = parse("- a\n\n  <details>\n  <summary>More</summary>\n\n  text\n\n  </details>");
    assert_eq!(parsed.shown(), ["a", "", "More", "", "text", "", ""]);
}

#[test]
fn a_commented_out_section_stays_a_comment() {
    let source = "<!--\n<details>\n<summary>A</summary>\n</details>\n-->";
    assert_eq!(parse(source).block(0).kind, BlockKind::Html);
}

#[test]
fn escaped_pipes_in_table_code_lose_their_backslash() {
    let parsed = parse("| a |\n| --- |\n| `\\| x \\|` |");
    assert_eq!(parsed.cells(0)[1], ["| x |"]);
}

#[test]
fn the_sample_shows_no_leftover_syntax() {
    let shown = parse(include_str!("../../../samples/markdown-features.md")).shown().join("\n");
    for syntax in ["</", "<details", "<kbd", "==", "[!", "[^", "$$", "```"] {
        assert!(!shown.contains(syntax), "{syntax} is shown");
    }
}
