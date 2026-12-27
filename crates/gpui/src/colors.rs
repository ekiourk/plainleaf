use gpui::{Hsla, rgb};
use plainleaf_core::{Callout, Color, Palette, Token};

pub fn color(color: Color) -> Hsla {
    rgb(color.0).into()
}

pub fn faded(color: Color, opacity: f32) -> Hsla {
    self::color(color).opacity(opacity)
}

pub fn token_color(palette: &Palette, token: Token) -> Color {
    match token {
        Token::Keyword => palette.keyword,
        Token::String => palette.string,
        Token::Number => palette.number,
        Token::Function => palette.function,
        Token::Type => palette.kind,
        Token::Comment => palette.comment,
        Token::Inserted => palette.tip,
        Token::Deleted => palette.caution,
    }
}

pub fn callout_color(palette: &Palette, callout: Callout) -> Color {
    match callout {
        Callout::Note => palette.note,
        Callout::Tip => palette.tip,
        Callout::Important => palette.important,
        Callout::Warning => palette.warning,
        Callout::Caution => palette.caution,
    }
}
