use plainleaf_app::theme;
use plainleaf_core::{Color, Palette};

/// WCAG 2.2 contrast ratio, written from the specification.
fn contrast(a: Color, b: Color) -> f64 {
    let luminance = |color: Color| {
        let channel = |shift: u32| {
            let value = f64::from(color.0 >> shift & 0xFF) / 255.0;
            if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
    };
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

fn weakest_text(palette: &Palette) -> f64 {
    let texts = [
        palette.text,
        palette.muted,
        palette.accent,
        palette.keyword,
        palette.string,
        palette.number,
        palette.function,
        palette.kind,
        palette.comment,
        palette.note,
        palette.tip,
        palette.important,
        palette.warning,
        palette.caution,
    ];
    let backgrounds = [palette.background, palette.panel, palette.surface];
    texts
        .into_iter()
        .flat_map(|text| backgrounds.map(|background| contrast(text, background)))
        .fold(f64::MAX, f64::min)
}

#[test]
fn light_theme_text_meets_wcag_aa() {
    assert!(weakest_text(&theme::light()) >= 4.5, "{}", weakest_text(&theme::light()));
}

#[test]
fn dark_theme_text_meets_wcag_aa() {
    assert!(weakest_text(&theme::dark()) >= 4.5, "{}", weakest_text(&theme::dark()));
}
