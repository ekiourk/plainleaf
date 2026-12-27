/// An opaque `0xRRGGBB` color.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Color(pub u32);

impl Color {
    pub fn hex(self) -> String {
        format!("#{:06x}", self.0)
    }
}

/// Every color the app, figures and exports use.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Palette {
    pub dark: bool,
    pub background: Color,
    /// Bars and sidebars.
    pub panel: Color,
    /// Code blocks and other cards.
    pub surface: Color,
    pub text: Color,
    pub muted: Color,
    pub border: Color,
    pub accent: Color,
    pub selection: Color,
    pub highlight: Color,
    pub keyword: Color,
    pub string: Color,
    pub number: Color,
    pub function: Color,
    /// Type names in code.
    pub kind: Color,
    pub comment: Color,
    pub note: Color,
    pub tip: Color,
    pub important: Color,
    pub warning: Color,
    pub caution: Color,
}
