use mermaid_rs_renderer::{
    LayoutConfig, Theme, compute_layout, measure_svg_dimensions, parse_mermaid_strict, render_svg,
};
use plainleaf_core::{Color, Figure, FigureRenderer, Palette, Svg};
use ratex_layout::{LayoutOptions, layout, to_display_list, validate_layout};
use ratex_parser::parser::parse;
use ratex_svg::{SvgOptions, render_to_svg};
use ratex_types::{color::Color as MathColor, math_style::MathStyle};

const MATH_SIZE: f64 = 18.0;
/// Room for strokes that reach past the measured box.
const MATH_PADDING: f64 = 1.0;

/// Draws Mermaid diagrams and TeX maths.
pub struct Figures;

impl FigureRenderer for Figures {
    fn render(&self, figure: &Figure, palette: &Palette) -> Result<Svg, String> {
        match figure {
            Figure::Diagram { source } => diagram(source, palette),
            Figure::Math { tex, display } => math(tex, *display, palette),
        }
    }
}

fn diagram(source: &str, palette: &Palette) -> Result<Svg, String> {
    let parsed = parse_mermaid_strict(source).map_err(|error| error.to_string())?;
    let theme = diagram_theme(palette);
    let config = LayoutConfig::default();
    let layout = compute_layout(&parsed.graph, &theme, &config);
    let size = measure_svg_dimensions(&layout, &config, None);
    if !(size.width > 0.0 && size.height > 0.0) {
        return Err("The diagram is empty.".into());
    }
    let markup = render_svg(&layout, &theme, &config);
    Ok(Svg { markup, width: size.width, height: size.height, depth: 0.0 })
}

fn math(tex: &str, display: bool, palette: &Palette) -> Result<Svg, String> {
    let nodes = parse(tex).map_err(|error| error.to_string())?;
    let style = if display { MathStyle::Display } else { MathStyle::Text };
    let options = LayoutOptions::default().with_style(style).with_color(math_color(palette.text));
    let root = layout(&nodes, &options);
    validate_layout(&root)?;
    let list = to_display_list(&root);
    let markup = render_to_svg(
        &list,
        &SvgOptions {
            font_size: MATH_SIZE,
            padding: MATH_PADDING,
            stroke_width: 1.0,
            embed_glyphs: true,
            ..SvgOptions::default()
        },
    );
    let pixels = |em: f64| (em * MATH_SIZE + MATH_PADDING) as f32;
    Ok(Svg {
        markup,
        width: pixels(list.width) + MATH_PADDING as f32,
        height: pixels(list.height) + pixels(list.depth),
        depth: pixels(list.depth),
    })
}

fn math_color(color: Color) -> MathColor {
    let channel = |shift: u32| (color.0 >> shift & 0xFF) as f32 / 255.0;
    MathColor { r: channel(16), g: channel(8), b: channel(0), a: 1.0 }
}

fn diagram_theme(palette: &Palette) -> Theme {
    let hex = Color::hex;
    let mut theme = Theme::modern();
    let text = hex(palette.text);
    for field in [
        &mut theme.primary_text_color,
        &mut theme.text_color,
        &mut theme.pie_title_text_color,
        &mut theme.pie_section_text_color,
        &mut theme.pie_legend_text_color,
        &mut theme.git_commit_label_color,
        &mut theme.git_tag_label_color,
    ] {
        field.clone_from(&text);
    }
    for field in [
        &mut theme.background,
        &mut theme.edge_label_background,
        &mut theme.cluster_background,
        &mut theme.git_commit_label_background,
        &mut theme.git_tag_label_background,
    ] {
        *field = hex(palette.surface);
    }
    for field in [
        &mut theme.primary_color,
        &mut theme.secondary_color,
        &mut theme.tertiary_color,
        &mut theme.sequence_actor_fill,
        &mut theme.sequence_note_fill,
        &mut theme.sequence_activation_fill,
    ] {
        *field = hex(palette.selection);
    }
    for field in [
        &mut theme.primary_border_color,
        &mut theme.sequence_actor_border,
        &mut theme.sequence_note_border,
        &mut theme.sequence_activation_border,
        &mut theme.git_tag_label_border,
    ] {
        *field = hex(palette.accent);
    }
    for field in [&mut theme.line_color, &mut theme.sequence_actor_line, &mut theme.cluster_border]
    {
        *field = hex(palette.muted);
    }
    theme
}
