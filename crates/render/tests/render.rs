use plainleaf_app::theme;
use plainleaf_core::{Color, Exporter, Figure, FigureRenderer, Highlighter, Svg, Token};
use plainleaf_render::{Figures, HtmlExporter, SyntectHighlighter};

fn tokens(language: &str, code: &str) -> Vec<(String, Token)> {
    let found = SyntectHighlighter.highlight(language, code);
    found.into_iter().map(|(range, token)| (code[range].to_owned(), token)).collect()
}

fn draw(figure: Figure) -> Result<Svg, String> {
    Figures.render(&figure, &theme::light())
}

fn diagram(source: &str) -> Result<Svg, String> {
    draw(Figure::Diagram { source: source.into() })
}

fn math(tex: &str, display: bool) -> Result<Svg, String> {
    draw(Figure::Math { tex: tex.into(), display })
}

fn export(source: &str) -> String {
    HtmlExporter.export("My <notes>", source, &theme::light())
}

#[test]
fn code_is_split_into_tokens() {
    let tokens = tokens("rust", "let a = 1; // one\n\"s\"");
    assert!(tokens.contains(&("let".into(), Token::Keyword)));
    assert!(tokens.contains(&("1".into(), Token::Number)));
    assert!(tokens.contains(&("// one".into(), Token::Comment)), "{tokens:?}");
    assert!(tokens.contains(&("\"s\"".into(), Token::String)));
}

#[test]
fn languages_are_found_by_name_extension_and_alias() {
    for language in ["Rust", "rs", "python", "typescript", "ts", "toml", "sh", "diff"] {
        assert!(SyntectHighlighter.supports(language), "{language}");
    }
    assert!(!SyntectHighlighter.supports("nonsense"));
}

#[test]
fn unknown_languages_stay_plain() {
    assert!(tokens("nonsense", "let a = 1;").is_empty());
}

#[test]
fn diff_lines_are_marked_as_added_and_removed() {
    let tokens = tokens("diff", "+new\n-old\n");
    assert!(tokens.iter().any(|(text, token)| text.contains("new") && *token == Token::Inserted));
    assert!(tokens.iter().any(|(text, token)| text.contains("old") && *token == Token::Deleted));
}

#[test]
fn a_very_long_line_does_not_stall_the_highlighter() {
    assert!(tokens("js", &"(".repeat(200_000)).is_empty());
}

#[test]
fn a_flowchart_becomes_a_picture_with_its_labels() {
    let svg = diagram("flowchart LR\n  A[Draft] --> B[Done]\n").unwrap();
    assert!(svg.markup.contains("Draft") && svg.markup.contains("Done"));
    assert!(svg.width > svg.height && svg.height > 0.0);
}

#[test]
fn a_broken_diagram_is_an_error() {
    assert!(diagram("this is not a diagram").is_err());
    assert!(diagram("").is_err());
}

#[test]
fn diagrams_use_the_theme() {
    let source = Figure::Diagram { source: "flowchart LR\n  A --> B".into() };
    let dark = Figures.render(&source, &theme::dark()).unwrap();
    let Color(text) = theme::dark().text;
    assert!(dark.markup.to_lowercase().contains(&format!("#{text:06x}")));
}

#[test]
fn math_has_a_size_and_reaches_below_the_baseline() {
    let svg = math(r"\frac{a}{b}", true).unwrap();
    assert!(svg.markup.starts_with("<svg"));
    assert!(svg.width > 5.0 && svg.height > 20.0);
    assert!(svg.depth > 2.0 && svg.depth < svg.height);
}

#[test]
fn display_math_is_larger_than_inline_math() {
    let sum = r"\sum_{i=0}^n \frac{i}{2}";
    assert!(math(sum, true).unwrap().height > math(sum, false).unwrap().height);
}

#[test]
fn invalid_math_is_an_error() {
    assert!(math(r"\frac{a", true).is_err());
}

#[test]
fn an_export_is_a_complete_page_with_an_escaped_title() {
    let html = export("# Hello\n");
    assert!(html.starts_with("<!DOCTYPE html>"));
    assert!(html.contains("<title>My &lt;notes&gt;</title>"));
    assert!(html.contains("<h1 id=\"hello\">Hello<"));
}

#[test]
fn exports_drop_scripts_but_keep_harmless_html() {
    let html = export(
        "<script>alert(1)</script>\n\n<b onclick=\"x()\">bold</b> <kbd>K</kbd>\n\n[x](javascript:alert(1))\n",
    );
    assert!(!html.contains("alert(1)") && !html.contains("onclick"));
    assert!(html.contains("<b>bold</b>") && html.contains("<kbd>K</kbd>"));
}

#[test]
fn exports_draw_figures_in_place() {
    let html = export("```mermaid\nflowchart LR\n  A --> B\n```\n\n$x^2$\n");
    assert_eq!(html.matches("<svg").count(), 2);
}

#[test]
fn a_figure_that_cannot_be_drawn_exports_its_source() {
    let html = export("```mermaid\nnot <a> diagram\n```\n");
    assert!(html.contains("not &lt;a&gt; diagram"));
}

#[test]
fn exported_code_is_colored() {
    let html = export("```rust\nlet a = \"<b>\";\n```\n");
    assert!(html.contains("<span class=\"keyword\">let</span>"), "{html}");
    assert!(html.contains("&lt;b&gt;"));
}

#[test]
fn exports_keep_tasks_tables_callouts_and_footnotes() {
    let html = export("- [x] a\n\n|a|\n|-:|\n|b|\n\n> [!TIP]\n> c\n\nd[^1]\n\n[^1]: e\n");
    assert!(html.contains("type=\"checkbox\"") && html.contains("checked"));
    assert!(html.contains("<table>") && html.contains("right"));
    assert!(html.contains("markdown-alert-tip"));
    assert!(html.contains("href=\"#fn-1\"") && html.contains("id=\"fn-1\""));
}

#[test]
fn exports_keep_collapsible_sections() {
    let page = export("<details open>\n<summary>More</summary>\n\n*text*\n\n</details>");
    assert!(page.contains("<details open"), "{page}");
    assert!(page.contains("<summary>More</summary>"));
}

#[test]
fn every_offered_language_can_be_highlighted_by_all_its_tags() {
    let languages = SyntectHighlighter.languages();
    assert!(languages.len() > 100, "{}", languages.len());
    for language in languages {
        assert!(!language.tags.is_empty(), "{language:?}");
        for tag in &language.tags {
            assert!(!tag.contains(char::is_whitespace), "{language:?}");
            assert!(SyntectHighlighter.supports(tag), "{language:?}");
        }
    }
}

#[test]
fn languages_are_written_with_their_usual_names() {
    let languages = SyntectHighlighter.languages();
    let tag = |name: &str| {
        let found = languages.iter().find(|language| language.name == name);
        found.map(|language| language.tags[0].as_str())
    };
    assert_eq!(tag("Rust"), Some("rust"));
    assert_eq!(tag("Python"), Some("python"));
    assert_eq!(tag("Plain Text"), None);
}

#[test]
fn languages_are_sorted_and_offered_once() {
    let languages = SyntectHighlighter.languages();
    let names: Vec<_> = languages.iter().map(|language| language.name.to_lowercase()).collect();
    assert!(names.is_sorted());
    let mut tags: Vec<_> = languages.iter().map(|language| &language.tags[0]).collect();
    tags.sort();
    tags.dedup();
    assert_eq!(tags.len(), languages.len());
}
