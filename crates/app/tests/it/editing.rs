use plainleaf_app::editing::{self, Mode, Snippet};
use plainleaf_core::{DisplayDocument, Document, EditKind, Parser, Selection, Transaction};
use plainleaf_markdown::MarkdownParser;

type Command = dyn Fn(&Document, &DisplayDocument) -> Option<Transaction>;

/// Runs a command on text where `¦` is the caret and `«»` a selection.
/// Returns the result in the same notation, or `None` if it doesn't apply.
fn run(marked: &str, command: &Command) -> Option<String> {
    let (text, selection) = unmark(marked);
    let mut document = Document::new(text);
    document.select(selection);
    let blocks = MarkdownParser::default().update(document.text(), &[]).blocks;
    let transaction = command(&document, &DisplayDocument::new(blocks))?;
    document.apply(transaction, EditKind::Command);
    Some(mark(&document))
}

fn unmark(marked: &str) -> (String, Selection) {
    let caret = marked.find('¦');
    let anchor = caret.or(marked.find('«')).expect("a caret or selection");
    let head = caret.unwrap_or_else(|| marked.find('»').expect("an end") - '«'.len_utf8());
    (marked.replace(['¦', '«', '»'], ""), Selection::new(anchor, head))
}

fn mark(document: &Document) -> String {
    let mut text = document.text().as_str().to_owned();
    let range = document.selection().range();
    if range.is_empty() {
        text.insert(range.start, '¦');
    } else {
        text.insert(range.end, '»');
        text.insert(range.start, '«');
    }
    text
}

fn enter(marked: &str, mode: Mode) -> String {
    run(marked, &move |doc, view| Some(editing::newline(doc, view, mode))).unwrap()
}

fn bold(marked: &str) -> String {
    run(marked, &|doc, _| Some(editing::toggle_wrap(doc, "**"))).unwrap()
}

fn italic(marked: &str) -> String {
    run(marked, &|doc, _| Some(editing::toggle_wrap(doc, "*"))).unwrap()
}

fn heading(marked: &str, level: u8) -> String {
    run(marked, &move |doc, view| Some(editing::set_heading(doc, view, level))).unwrap()
}

fn backspace(marked: &str) -> Option<String> {
    run(marked, &|doc, view| editing::delete_structure(doc, view))
}

fn indent(marked: &str) -> Option<String> {
    run(marked, &|doc, view| editing::indent(doc, view))
}

fn outdent(marked: &str) -> Option<String> {
    run(marked, &|doc, view| editing::outdent(doc, view))
}

fn insert(marked: &str, snippet: Snippet) -> String {
    run(marked, &move |doc, _| Some(editing::insert_block(doc, &snippet))).unwrap()
}

#[test]
fn wrapping_a_selection_keeps_it_selected() {
    assert_eq!(bold("a «word» b"), "a **«word»** b");
}

#[test]
fn wrapping_twice_restores_the_text() {
    assert_eq!(bold("a **«word»** b"), "a «word» b");
}

#[test]
fn unwrapping_works_when_the_selection_includes_the_syntax() {
    assert_eq!(bold("a «**word**» b"), "a «word» b");
}

#[test]
fn a_caret_in_a_word_wraps_the_word() {
    assert_eq!(bold("some wo¦rd here"), "some **wo¦rd** here");
}

#[test]
fn a_caret_in_a_wrapped_word_unwraps_it() {
    assert_eq!(bold("some **wo¦rd** here"), "some wo¦rd here");
}

#[test]
fn a_caret_beside_a_space_starts_an_empty_wrap() {
    assert_eq!(bold("a ¦ b"), "a **¦** b");
}

#[test]
fn an_empty_wrap_is_removed_again() {
    assert_eq!(bold("a **¦** b"), "a ¦ b");
}

#[test]
fn wrapping_leaves_surrounding_spaces_outside() {
    assert_eq!(bold("a« word »b"), "a **«word»** b");
}

#[test]
fn italic_inside_bold_adds_a_marker_instead_of_breaking_bold() {
    assert_eq!(italic("**«word»**"), "***«word»***");
}

#[test]
fn italic_inside_bold_italic_removes_only_italic() {
    assert_eq!(italic("***«word»***"), "**«word»**");
}

#[test]
fn linking_a_selection_puts_the_caret_in_the_target() {
    let link = |doc: &Document, _: &DisplayDocument| Some(editing::link(doc));
    assert_eq!(run("a «word» b", &link).unwrap(), "a [word](¦) b");
}

#[test]
fn linking_a_selected_url_puts_the_caret_in_the_text() {
    let link = |doc: &Document, _: &DisplayDocument| Some(editing::link(doc));
    assert_eq!(run("«https://a.b»", &link).unwrap(), "[¦](https://a.b)");
}

#[test]
fn heading_levels_replace_each_other() {
    assert_eq!(heading("a¦b", 2), "## a¦b");
    assert_eq!(heading("## a¦b", 1), "# a¦b");
}

#[test]
fn choosing_the_same_heading_level_makes_it_text() {
    assert_eq!(heading("## a¦b", 2), "a¦b");
}

#[test]
fn headings_stay_inside_their_quote() {
    assert_eq!(heading("> a¦b", 1), "> # a¦b");
}

#[test]
fn enter_in_source_inserts_one_newline() {
    assert_eq!(enter("ab¦cd", Mode::Source), "ab\n¦cd");
}

#[test]
fn enter_in_visual_starts_a_paragraph() {
    assert_eq!(enter("ab¦cd", Mode::Visual), "ab\n\n¦cd");
}

#[test]
fn enter_on_a_blank_line_in_visual_adds_one_line() {
    assert_eq!(enter("ab\n\n¦", Mode::Visual), "ab\n\n\n¦");
}

#[test]
fn enter_continues_a_bullet_with_the_same_marker_and_indent() {
    assert_eq!(enter("- a\n  * b¦", Mode::Source), "- a\n  * b\n  * ¦");
}

#[test]
fn enter_counts_up_numbered_items() {
    assert_eq!(enter("9) a¦", Mode::Visual), "9) a\n10) ¦");
}

#[test]
fn enter_after_a_done_task_starts_an_open_one() {
    assert_eq!(enter("- [x] a¦", Mode::Visual), "- [x] a\n- [ ] ¦");
}

#[test]
fn enter_splits_an_item_at_the_caret() {
    assert_eq!(enter("- a¦b", Mode::Source), "- a\n- ¦b");
}

#[test]
fn enter_on_an_empty_item_leaves_the_list() {
    assert_eq!(enter("- a\n- ¦", Mode::Visual), "- a\n\n¦");
    assert_eq!(enter("- a\n- ¦", Mode::Source), "- a\n¦");
}

#[test]
fn enter_on_an_empty_nested_item_moves_it_out_one_level() {
    assert_eq!(enter("- a\n  - ¦", Mode::Source), "- a\n- ¦");
    assert_eq!(enter("2. a\n   - b\n   - ¦", Mode::Visual), "2. a\n   - b\n3. ¦");
}

#[test]
fn enter_continues_a_quote() {
    assert_eq!(enter("> a¦", Mode::Source), "> a\n> ¦");
    assert_eq!(enter("> a¦", Mode::Visual), "> a\n>\n> ¦");
}

#[test]
fn enter_on_an_empty_quote_line_leaves_the_quote() {
    assert_eq!(enter("> a\n> ¦", Mode::Source), "> a\n¦");
}

#[test]
fn enter_in_code_inserts_a_plain_newline() {
    assert_eq!(enter("```\n- a¦\n```", Mode::Visual), "```\n- a\n¦\n```");
}

#[test]
fn enter_in_code_keeps_the_indent_and_the_list_prefix() {
    assert_eq!(enter("- ```\n    a¦\n  ```", Mode::Visual), "- ```\n    a\n    ¦\n  ```");
}

#[test]
fn enter_after_an_opening_fence_closes_it() {
    assert_eq!(enter("```php¦", Mode::Visual), "```php\n¦\n```");
}

#[test]
fn enter_uses_the_line_ending_of_the_document() {
    assert_eq!(enter("a\r\nb¦", Mode::Source), "a\r\nb\r\n¦");
}

#[test]
fn enter_at_the_end_of_a_heading_starts_a_paragraph() {
    assert_eq!(enter("# a¦", Mode::Visual), "# a\n\n¦");
}

#[test]
fn enter_replaces_a_selection() {
    assert_eq!(enter("a«b»c", Mode::Source), "a\n¦c");
}

#[test]
fn typing_beside_paragraphs_in_visual_keeps_them_apart() {
    let typed = |marked| {
        run(marked, &|doc, view| Some(editing::type_text(doc, view, "x", Mode::Visual))).unwrap()
    };
    assert_eq!(typed("a\n¦\nb"), "a\n\nx¦\n\nb");
    assert_eq!(typed("a\n\n¦\n\nb"), "a\n\nx¦\n\nb");
}

#[test]
fn typing_in_source_inserts_exactly_the_text() {
    let typed =
        run("a\n¦\nb", &|doc, view| Some(editing::type_text(doc, view, "x", Mode::Source)));
    assert_eq!(typed.unwrap(), "a\nx¦\nb");
}

#[test]
fn backspace_at_the_start_of_an_item_removes_its_marker() {
    assert_eq!(backspace("- a\n- ¦b").unwrap(), "- a\n\n¦b");
    assert_eq!(backspace("- [ ] ¦b").unwrap(), "¦b");
}

#[test]
fn backspace_at_the_start_of_a_heading_makes_it_text() {
    assert_eq!(backspace("# ¦a").unwrap(), "¦a");
}

#[test]
fn backspace_at_the_start_of_a_quote_removes_one_level() {
    assert_eq!(backspace("> > ¦a").unwrap(), "> ¦a");
}

#[test]
fn backspace_elsewhere_is_ordinary() {
    assert_eq!(backspace("- a¦b"), None);
    assert_eq!(backspace("¦a"), None);
    assert_eq!(backspace("a\n\n¦b"), None);
}

#[test]
fn indenting_nests_an_item_under_the_one_above() {
    assert_eq!(indent("- a\n- b¦").unwrap(), "- a\n  - b¦");
    assert_eq!(indent("1. a\n2. b¦").unwrap(), "1. a\n   2. b¦");
}

#[test]
fn indenting_moves_nested_children_too() {
    assert_eq!(indent("- a\n- ¦b\n  - c\n").unwrap(), "- a\n  - ¦b\n    - c\n");
}

#[test]
fn the_first_item_cannot_be_indented() {
    assert_eq!(indent("- a¦"), None);
    assert_eq!(indent("a¦"), None);
}

#[test]
fn outdenting_moves_an_item_to_the_parent_level() {
    assert_eq!(outdent("- a\n  - b¦").unwrap(), "- a\n- b¦");
    assert_eq!(outdent("- a¦"), None);
}

#[test]
fn toggling_a_task_changes_only_its_box() {
    let toggle = |block| {
        move |doc: &Document, view: &DisplayDocument| editing::toggle_task(doc, view, block)
    };
    assert_eq!(run("¦- [ ] a\n- [x] b", &toggle(0)).unwrap(), "¦- [x] a\n- [x] b");
    assert_eq!(run("¦- [ ] a\n- [x] b", &toggle(1)).unwrap(), "¦- [ ] a\n- [ ] b");
    assert_eq!(run("¦- a", &toggle(0)), None);
}

#[test]
fn list_style_applies_to_every_selected_line_and_toggles() {
    let bullets = |doc: &Document, _: &DisplayDocument| Some(editing::toggle_list(doc, "- "));
    assert_eq!(run("«a\n\nb»", &bullets).unwrap(), "- «a\n\n- b»");
    assert_eq!(run("- «a\n- b»", &bullets).unwrap(), "«a\nb»");
}

#[test]
fn list_styles_replace_each_other() {
    let numbers = |doc: &Document, _: &DisplayDocument| Some(editing::toggle_list(doc, "1. "));
    assert_eq!(run("- «a\n- b»", &numbers).unwrap(), "1. «a\n2. b»");
}

#[test]
fn quoting_prefixes_every_selected_line_and_toggles() {
    let quote = |doc: &Document, _: &DisplayDocument| Some(editing::toggle_quote(doc));
    assert_eq!(run("«a\n\nb»", &quote).unwrap(), "> «a\n>\n> b»");
    assert_eq!(run("> «a\n>\n> b»", &quote).unwrap(), "«a\n\nb»");
}

#[test]
fn quoting_an_empty_line_is_ready_for_text() {
    let quote = |doc: &Document, _: &DisplayDocument| Some(editing::toggle_quote(doc));
    assert_eq!(run("¦", &quote).unwrap(), "> ¦");
}

#[test]
fn inserted_blocks_are_separated_from_text_around_them() {
    assert_eq!(insert("a¦", Snippet::Code), "a\n\n```\n¦\n```");
    assert_eq!(insert("a\n¦\nb", Snippet::Code), "a\n\n```\n¦\n```\n\nb");
    assert_eq!(insert("¦", Snippet::Rule), "---\n¦");
}

#[test]
fn an_inserted_code_block_wraps_the_selection() {
    assert_eq!(insert("«let a;»", Snippet::Code), "```\nlet a;¦\n```");
}

#[test]
fn an_inserted_table_has_a_header_and_the_chosen_rows() {
    assert_eq!(
        insert("¦", Snippet::Table { columns: 2, rows: 1 }),
        "| ¦ |  |\n| --- | --- |\n|  |  |"
    );
}

#[test]
fn an_inserted_callout_quotes_the_selection() {
    let callout = Snippet::Callout(plainleaf_core::Callout::Tip);
    assert_eq!(insert("«a\nb»", callout), "> [!TIP]\n> a\n> b¦");
}

#[test]
fn formatting_a_table_aligns_its_pipes() {
    let format = |doc: &Document, view: &DisplayDocument| editing::format_table(doc, view);
    assert_eq!(
        run("|a|long \\| name|\n|:-:|--:|\n|日本¦|c|", &format).unwrap(),
        "|  a   | long \\| name |\n| :--: | -----------: |\n| 日本¦ |            c |"
    );
    assert_eq!(run("te¦xt", &format), None);
}

#[test]
fn slash_query_is_found_at_the_start_of_a_line() {
    let query = |marked: &str| {
        let (text, selection) = unmark(marked);
        let mut document = Document::new(text);
        document.select(selection);
        editing::slash_query(&document).map(|query| (query.start, query.end))
    };
    assert_eq!(query("a\n/tab¦"), Some((2, 6)));
    assert_eq!(query("a /tab¦"), None);
    assert_eq!(query("/a b¦"), None);
}

#[test]
fn enter_in_a_visual_table_adds_a_row() {
    assert_eq!(
        enter("| a¦ | b |\n| --- | --- |\n| c | d |", Mode::Visual),
        "| a | b |\n| --- | --- |\n| ¦ |  |\n| c | d |"
    );
}

#[test]
fn backspace_in_visual_joins_lines_across_their_prefix() {
    let delete = |marked: &str| {
        run(marked, &|doc, view| editing::delete_backward(doc, view, Mode::Visual)).unwrap()
    };
    assert_eq!(delete("> a\n> ¦b"), "> a¦b");
    assert_eq!(delete("ab¦"), "a¦");
}

#[test]
fn deleting_at_a_cell_border_only_moves_the_caret() {
    let table = "| a | b |\n| --- | --- |\n| c | d |";
    let back =
        |doc: &Document, view: &DisplayDocument| editing::delete_backward(doc, view, Mode::Visual);
    let forward =
        |doc: &Document, view: &DisplayDocument| editing::delete_forward(doc, view, Mode::Visual);
    assert_eq!(run(&table.replace("b", "¦b"), &back).unwrap(), table.replace("a |", "a¦ |"));
    assert_eq!(run(&table.replace("a", "a¦"), &forward).unwrap(), table.replace("b", "¦b"));
}

/// Sets the language of the caret's block.
fn language(marked: &str, name: &str) -> Option<String> {
    let name = name.to_owned();
    run(marked, &move |document, view| {
        let index = view.block_at(document.selection().head);
        editing::set_language(document, view, index, &name)
    })
}

#[test]
fn choosing_a_language_adds_or_replaces_its_name() {
    assert_eq!(language("```\na¦\n```", "rust").unwrap(), "```rust\na¦\n```");
    assert_eq!(language("~~~~ js\na¦\n~~~~", "rust").unwrap(), "~~~~ rust\na¦\n~~~~");
}

#[test]
fn choosing_a_language_keeps_the_rest_of_the_line() {
    let marked = "```js title=\"a\"\r\na¦\r\n```";
    assert_eq!(language(marked, "rust").unwrap(), "```rust title=\"a\"\r\na¦\r\n```");
}

#[test]
fn plain_text_removes_the_name() {
    assert_eq!(language("``` js\na¦\n```", "").unwrap(), "```\na¦\n```");
}

#[test]
fn plain_text_does_not_turn_other_words_into_the_language() {
    let marked = "```js title=a\na¦\n```";
    assert_eq!(language(marked, "").unwrap(), "```text title=a\na¦\n```");
}

#[test]
fn a_code_block_in_a_quoted_list_can_change_its_language() {
    let marked = "> - ```js\n>   a¦\n>   ```";
    assert_eq!(language(marked, "rust").unwrap(), "> - ```rust\n>   a¦\n>   ```");
}

#[test]
fn code_without_fences_has_no_place_for_a_language() {
    assert_eq!(language("    a = \"```js\"¦", "rust"), None);
    assert_eq!(language("a¦", "rust"), None);
}
