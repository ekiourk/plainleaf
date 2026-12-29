use gpui::{Action, App, Menu, MenuItem};
use plainleaf_app::settings::Layout;

use crate::keys::*;

/// The menu bar on macOS. Other systems use the menu in the window.
pub fn install(cx: &App) {
    cx.set_menus([
        Menu::new("PlainLeaf").items([
            item("Settings…", OpenSettings),
            MenuItem::separator(),
            item("Quit PlainLeaf", Quit),
        ]),
        Menu::new("File").items([
            item("New", NewTab),
            item("New Window", NewWindow),
            item("Open…", OpenFile),
            item("Open Folder…", OpenFolder),
            MenuItem::separator(),
            item("Save", Save),
            item("Save As…", SaveAs),
            item("Export as HTML…", ExportHtml),
            MenuItem::separator(),
            item("Close Tab", CloseTab),
            item("Reopen Closed Tab", ReopenTab),
        ]),
        Menu::new("Edit").items([
            item("Undo", Undo),
            item("Redo", Redo),
            MenuItem::separator(),
            item("Cut", Cut),
            item("Copy", Copy),
            item("Paste", Paste),
            item("Select All", SelectAll),
            MenuItem::separator(),
            item("Find", Find),
            item("Find and Replace", Replace),
        ]),
        Menu::new("Format").items([
            item("Bold", Format::Bold),
            item("Italic", Format::Italic),
            item("Code", Format::Code),
            item("Link", Format::Link),
            MenuItem::separator(),
            item("Bullet List", Format::BulletList),
            item("Numbered List", Format::NumberedList),
            item("Task List", Format::TaskList),
            item("Tidy Table", Format::Table),
        ]),
        Menu::new("View").items([
            item("Source", SetLayout(Layout::Source)),
            item("Split", SetLayout(Layout::Split)),
            item("Preview", SetLayout(Layout::Preview)),
            item("Visual", SetLayout(Layout::Visual)),
            MenuItem::separator(),
            item("Folder", ToggleSidebar),
            item("Outline", ToggleOutline),
            item("Line Numbers", ToggleLineNumbers),
            MenuItem::separator(),
            item("Larger Text", LargerText),
            item("Smaller Text", SmallerText),
            item("Normal Text", NormalText),
        ]),
    ]);
}

fn item(name: &'static str, action: impl Action) -> MenuItem {
    MenuItem::action(name, action)
}
