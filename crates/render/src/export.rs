use std::collections::{HashMap, HashSet};

use comrak::{Arena, format_html, nodes::NodeValue, parse_document};
use plainleaf_core::{Exporter, Figure, FigureRenderer, Highlighter, Palette, Token};
use plainleaf_markdown::options;

use crate::{Figures, SyntectHighlighter};

/// Private characters around the number of a part that is inserted after
/// cleaning. They are removed from the source first, so it can't forge one.
const OPEN: char = '\u{F8F0}';
const CLOSE: char = '\u{F8F1}';

/// Exports a page that needs no other files except the document's images.
/// Scripts and event handlers in the source are removed.
pub struct HtmlExporter;

impl Exporter for HtmlExporter {
    fn export(&self, title: &str, source: &str, palette: &Palette) -> String {
        let source = source.replace([OPEN, CLOSE], "");
        let mut options = options();
        options.extension.header_id_prefix = Some(String::new());
        options.render.r#unsafe = true;
        let arena = Arena::new();
        let root = parse_document(&arena, &source, &options);

        let mut parts = vec![];
        for node in root.descendants() {
            let mut data = node.data_mut();
            let (part, is_block) = match &data.value {
                NodeValue::CodeBlock(code) => {
                    let language = code.info.split([' ', ',', '{']).next().unwrap_or("");
                    (block(language, &code.literal, palette), true)
                }
                NodeValue::MathBlock(math) => (display_math(&math.literal, palette), true),
                NodeValue::Math(math) if math.display_math => {
                    (display_math(&math.literal, palette), false)
                }
                NodeValue::Math(math) => (inline_math(&math.literal, palette), false),
                _ => continue,
            };
            let slot = format!("{OPEN}{}{CLOSE}", parts.len());
            parts.push(part);
            data.value = NodeValue::Raw(if is_block { slot + "\n" } else { slot });
        }
        let mut html = String::new();
        format_html(root, &options, &mut html).expect("writing to a string works");
        let body = fill(&clean(&html), &parts);
        let style = style(palette);
        let title = escape(title);
        format!(
            "<!DOCTYPE html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n\
             <meta name=\"viewport\" content=\"width=device-width\">\n\
             <title>{title}</title>\n<style>\n{style}</style>\n</head>\n\
             <body>\n{body}</body>\n</html>\n"
        )
    }
}

fn block(language: &str, code: &str, palette: &Palette) -> String {
    if language == "mermaid" {
        let figure = Figure::Diagram { source: code.to_owned() };
        if let Some(svg) = draw(&figure, palette) {
            return format!("<figure>{svg}</figure>");
        }
    }
    let mut html = String::from("<pre><code>");
    let mut at = 0;
    for (range, token) in SyntectHighlighter.highlight(language, code) {
        html.push_str(&escape(&code[at..range.start]));
        let text = escape(&code[range.clone()]);
        html.push_str(&format!("<span class=\"{}\">{text}</span>", class(token)));
        at = range.end;
    }
    html.push_str(&escape(&code[at..]));
    html + "</code></pre>"
}

fn display_math(tex: &str, palette: &Palette) -> String {
    match draw(&Figure::Math { tex: tex.to_owned(), display: true }, palette) {
        Some(svg) => format!("<figure>{svg}</figure>"),
        None => format!("<pre><code>{}</code></pre>", escape(tex)),
    }
}

fn inline_math(tex: &str, palette: &Palette) -> String {
    let figure = Figure::Math { tex: tex.to_owned(), display: false };
    match Figures.render(&figure, palette).ok().filter(|svg| is_passive(&svg.markup)) {
        Some(svg) => {
            format!(
                "<span class=\"math\" style=\"vertical-align:-{}px\">{}</span>",
                svg.depth, svg.markup
            )
        }
        None => format!("<code>{}</code>", escape(tex)),
    }
}

fn draw(figure: &Figure, palette: &Palette) -> Option<String> {
    let svg = Figures.render(figure, palette).ok()?.markup;
    is_passive(&svg).then_some(svg)
}

/// Figures are inserted after cleaning, so they must not contain anything
/// that runs.
fn is_passive(svg: &str) -> bool {
    let svg = svg.to_ascii_lowercase();
    let has_handler = svg.match_indices(" on").any(|(at, _)| {
        let name = svg[at + 3..].trim_start_matches(|c: char| c.is_ascii_lowercase());
        name.starts_with("=\"") || name.starts_with("='")
    });
    !has_handler
        && !["<script", "javascript:", "<foreignobject"].iter().any(|bad| svg.contains(bad))
}

fn clean(html: &str) -> String {
    let classes = [
        "markdown-alert",
        "markdown-alert-title",
        "markdown-alert-note",
        "markdown-alert-tip",
        "markdown-alert-important",
        "markdown-alert-warning",
        "markdown-alert-caution",
        "footnotes",
        "footnote-ref",
        "footnote-backref",
    ];
    ammonia::Builder::default()
        .add_tags(["input", "section"])
        .add_generic_attributes(["id", "align"])
        .add_tag_attributes("details", ["open"])
        .add_tag_attributes("input", ["type", "checked", "disabled"])
        .allowed_classes(HashMap::from(
            ["div", "p", "section", "sup", "a"].map(|tag| (tag, HashSet::from(classes))),
        ))
        .clean(html)
        .to_string()
}

fn fill(html: &str, parts: &[String]) -> String {
    let mut filled = String::with_capacity(html.len());
    let mut pieces = html.split(OPEN);
    filled.push_str(pieces.next().unwrap_or_default());
    for piece in pieces {
        let (number, rest) = piece.split_once(CLOSE).unwrap_or(("", piece));
        let part = number.parse::<usize>().ok().and_then(|number| parts.get(number));
        filled.push_str(part.map_or("", String::as_str));
        filled.push_str(rest);
    }
    filled
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn class(token: Token) -> &'static str {
    match token {
        Token::Keyword => "keyword",
        Token::String => "string",
        Token::Number => "number",
        Token::Function => "function",
        Token::Type => "type",
        Token::Comment => "comment",
        Token::Inserted => "inserted",
        Token::Deleted => "deleted",
    }
}

fn style(palette: &Palette) -> String {
    let mut css = format!(
        ":root {{ color-scheme: {scheme}; }}
body {{ max-width: 46rem; margin: 3rem auto; padding: 0 1.5rem; color: {text}; background: {background}; font: 1rem/1.65 system-ui, sans-serif; }}
a {{ color: {accent}; }}
h1, h2, h3, h4, h5, h6 {{ line-height: 1.25; margin: 2em 0 .6em; }}
pre {{ padding: 1rem; overflow-x: auto; background: {surface}; border-radius: 8px; }}
code, kbd {{ font: .9em ui-monospace, monospace; }}
:not(pre) > code, kbd {{ padding: .15em .35em; background: {surface}; border-radius: 4px; }}
kbd {{ border: 1px solid {border}; }}
mark {{ color: inherit; background: {highlight}; }}
table {{ border-collapse: collapse; }}
th, td {{ padding: .4em .8em; border: 1px solid {border}; }}
hr {{ border: 0; border-top: 1px solid {border}; }}
img, svg {{ max-width: 100%; height: auto; }}
figure {{ margin: 1.5rem 0; text-align: center; overflow-x: auto; }}
.math svg {{ display: inline; }}
li:has(> input) {{ list-style: none; margin-left: -1.4em; }}
blockquote, .markdown-alert {{ margin: 1rem 0; padding: .1rem 1rem; border-left: 3px solid {border}; }}
.markdown-alert-title {{ font-weight: 600; }}
",
        scheme = if palette.dark { "dark" } else { "light" },
        text = palette.text.hex(),
        background = palette.background.hex(),
        accent = palette.accent.hex(),
        surface = palette.surface.hex(),
        border = palette.border.hex(),
        highlight = palette.highlight.hex(),
    );
    for (name, color) in [
        ("keyword", palette.keyword),
        ("string", palette.string),
        ("number", palette.number),
        ("function", palette.function),
        ("type", palette.kind),
        ("comment", palette.comment),
        ("inserted", palette.tip),
        ("deleted", palette.caution),
    ] {
        css.push_str(&format!(".{name} {{ color: {}; }}\n", color.hex()));
    }
    for (name, color) in [
        ("note", palette.note),
        ("tip", palette.tip),
        ("important", palette.important),
        ("warning", palette.warning),
        ("caution", palette.caution),
    ] {
        let color = color.hex();
        css.push_str(&format!(".markdown-alert-{name} {{ border-color: {color}; }}\n"));
        css.push_str(&format!(
            ".markdown-alert-{name} .markdown-alert-title {{ color: {color}; }}\n"
        ));
    }
    css
}
