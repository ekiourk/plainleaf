use std::borrow::Cow;

use gpui::{App, AssetSource, Result, SharedString};

macro_rules! font {
    ($name:literal) => {
        include_bytes!(concat!("../assets/fonts/", $name, ".ttf"))
    };
}

const FONTS: [&[u8]; 8] = [
    font!("Inter-Regular"),
    font!("Inter-Italic"),
    font!("Inter-SemiBold"),
    font!("Inter-SemiBoldItalic"),
    font!("JetBrainsMono-Regular"),
    font!("JetBrainsMono-Italic"),
    font!("JetBrainsMono-SemiBold"),
    font!("JetBrainsMono-SemiBoldItalic"),
];

const FILES: &[(&str, &[u8])] = &[
    // GPUI asks for these names when it draws SVG text.
    ("fonts/ibm-plex-sans/IBMPlexSans-Regular.ttf", font!("Inter-Regular")),
    ("fonts/lilex/Lilex-Regular.ttf", font!("JetBrainsMono-Regular")),
    ("icons/bullets.svg", include_bytes!("../assets/icons/bullets.svg")),
    ("icons/close.svg", include_bytes!("../assets/icons/close.svg")),
    ("icons/code.svg", include_bytes!("../assets/icons/code.svg")),
    ("icons/diagram.svg", include_bytes!("../assets/icons/diagram.svg")),
    ("icons/down.svg", include_bytes!("../assets/icons/down.svg")),
    ("icons/file.svg", include_bytes!("../assets/icons/file.svg")),
    ("icons/folder.svg", include_bytes!("../assets/icons/folder.svg")),
    ("icons/link.svg", include_bytes!("../assets/icons/link.svg")),
    ("icons/maximize.svg", include_bytes!("../assets/icons/maximize.svg")),
    ("icons/minimize.svg", include_bytes!("../assets/icons/minimize.svg")),
    ("icons/more.svg", include_bytes!("../assets/icons/more.svg")),
    ("icons/open.svg", include_bytes!("../assets/icons/open.svg")),
    ("icons/outline.svg", include_bytes!("../assets/icons/outline.svg")),
    ("icons/plus.svg", include_bytes!("../assets/icons/plus.svg")),
    ("icons/quote.svg", include_bytes!("../assets/icons/quote.svg")),
    ("icons/restore.svg", include_bytes!("../assets/icons/restore.svg")),
    ("icons/right.svg", include_bytes!("../assets/icons/right.svg")),
    ("icons/save.svg", include_bytes!("../assets/icons/save.svg")),
    ("icons/sidebar.svg", include_bytes!("../assets/icons/sidebar.svg")),
    ("icons/table.svg", include_bytes!("../assets/icons/table.svg")),
    ("icons/tasks.svg", include_bytes!("../assets/icons/tasks.svg")),
    ("icons/up.svg", include_bytes!("../assets/icons/up.svg")),
];

/// Fonts and icons, built into the program.
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        let found = FILES.iter().find(|(name, _)| *name == path);
        Ok(found.map(|(_, bytes)| Cow::Borrowed(*bytes)))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let names = FILES.iter().map(|(name, _)| *name);
        Ok(names.filter(|name| name.starts_with(path)).map(SharedString::from).collect())
    }
}

pub fn load_fonts(cx: &App) -> Result<()> {
    cx.text_system().add_fonts(FONTS.map(Cow::Borrowed).to_vec())
}
