//! The built-in color schemes.

use plainleaf_core::{Color, Palette};

pub fn light() -> Palette {
    Palette {
        dark: false,
        background: Color(0xFFFFFF),
        panel: Color(0xF5F6F3),
        surface: Color(0xF0F2EC),
        text: Color(0x22271F),
        muted: Color(0x5C6457),
        border: Color(0xDDE1D8),
        accent: Color(0x2F6B3A),
        selection: Color(0xCFE5CC),
        highlight: Color(0xFBE8A0),
        keyword: Color(0x8A2C8F),
        string: Color(0x2F6B3A),
        number: Color(0x9A4A00),
        function: Color(0x1D5FA8),
        kind: Color(0x0F6674),
        comment: Color(0x5F6859),
        note: Color(0x1D5FA8),
        tip: Color(0x2F6B3A),
        important: Color(0x7A3BB0),
        warning: Color(0x8A5200),
        caution: Color(0xB3261E),
    }
}

pub fn dark() -> Palette {
    Palette {
        dark: true,
        background: Color(0x1C1F1B),
        panel: Color(0x171A16),
        surface: Color(0x252923),
        text: Color(0xE4E8E0),
        muted: Color(0xA0A89A),
        border: Color(0x363B33),
        accent: Color(0x8CCB8F),
        selection: Color(0x3A5138),
        highlight: Color(0x5C4F1E),
        keyword: Color(0xD7A0E0),
        string: Color(0xA3D29C),
        number: Color(0xE8B27D),
        function: Color(0x8FBFF0),
        kind: Color(0x7FCBD1),
        comment: Color(0x969F8F),
        note: Color(0x8FBFF0),
        tip: Color(0x8CCB8F),
        important: Color(0xCBA6F0),
        warning: Color(0xE6B65C),
        caution: Color(0xF2938C),
    }
}
