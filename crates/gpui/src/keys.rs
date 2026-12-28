//! Actions and their keys.

use std::path::PathBuf;

use gpui::{Action, App, KeyBinding, actions};
use plainleaf_app::{
    editing::Snippet,
    settings::{Appearance, Layout},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    Left,
    Right,
    WordLeft,
    WordRight,
    Up,
    Down,
    PageUp,
    PageDown,
    LineStart,
    LineEnd,
    DocumentStart,
    DocumentEnd,
}

/// Moves the caret, or the end of the selection.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = editor, no_json)]
pub struct Move {
    pub motion: Motion,
    pub extend: bool,
}

/// Changes the text at the caret or in the selection.
#[derive(Clone, Copy, Debug, PartialEq, Action)]
#[action(namespace = editor, no_json)]
pub enum Format {
    Bold,
    Italic,
    Strike,
    Code,
    Highlight,
    Link,
    /// Level 0 turns a heading into a paragraph.
    Heading(u8),
    BulletList,
    NumberedList,
    TaskList,
    Quote,
    Table,
    Insert(Snippet),
}

actions!(
    editor,
    [
        Backspace,
        Delete,
        DeleteWordLeft,
        DeleteWordRight,
        Newline,
        Indent,
        Outdent,
        SelectAll,
        Copy,
        Cut,
        Paste,
        Undo,
        Redo,
        Dismiss
    ]
);

actions!(
    plainleaf,
    [
        NewTab,
        NewWindow,
        OpenFile,
        OpenFolder,
        Save,
        SaveAs,
        ExportHtml,
        CloseTab,
        /// Brings back the tab that was closed last.
        ReopenTab,
        NextTab,
        PreviousTab,
        Find,
        Replace,
        FindNext,
        FindPrevious,
        /// Switches between the find and replace fields.
        NextField,
        ToggleSidebar,
        ToggleOutline,
        ToggleRemoteImages,
        LargerText,
        SmallerText,
        NormalText,
        Quit
    ]
);

#[derive(Clone, Copy, Debug, PartialEq, Action)]
#[action(namespace = plainleaf, no_json)]
pub struct SetLayout(pub Layout);

#[derive(Clone, Copy, Debug, PartialEq, Action)]
#[action(namespace = plainleaf, no_json)]
pub struct SetAppearance(pub Appearance);

#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = plainleaf, no_json)]
pub struct OpenRecent(pub PathBuf);

const EDITOR: Option<&str> = Some("Editor");
const FIELD: Option<&str> = Some("Field");

pub fn bind(cx: &mut App) {
    for context in [EDITOR, FIELD] {
        let keys = motion_keys(context, cx);
        cx.bind_keys(keys);
        let keys = [
            key("backspace", Backspace, context, cx),
            key("shift-backspace", Backspace, context, cx),
            key("delete", Delete, context, cx),
            key(WORD_KEYS.2, DeleteWordLeft, context, cx),
            key(WORD_KEYS.3, DeleteWordRight, context, cx),
            key("secondary-a", SelectAll, context, cx),
            key("secondary-c", Copy, context, cx),
            key("secondary-x", Cut, context, cx),
            key("secondary-v", Paste, context, cx),
            key("secondary-z", Undo, context, cx),
            key("secondary-shift-z", Redo, context, cx),
        ];
        cx.bind_keys(keys);
        #[cfg(not(target_os = "macos"))]
        {
            let redo = key("ctrl-y", Redo, context, cx);
            cx.bind_keys([redo]);
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let replace = key("ctrl-h", Replace, None, cx);
        cx.bind_keys([replace]);
    }
    let keys = [
        key("enter", Newline, EDITOR, cx),
        key("shift-enter", Newline, EDITOR, cx),
        key("tab", Indent, EDITOR, cx),
        key("shift-tab", Outdent, EDITOR, cx),
        key("escape", Dismiss, EDITOR, cx),
        key("secondary-b", Format::Bold, EDITOR, cx),
        key("secondary-i", Format::Italic, EDITOR, cx),
        key("secondary-e", Format::Code, EDITOR, cx),
        key("secondary-k", Format::Link, EDITOR, cx),
        key("secondary-shift-x", Format::Strike, EDITOR, cx),
        key("secondary-shift-h", Format::Highlight, EDITOR, cx),
        key("secondary-alt-0", Format::Heading(0), EDITOR, cx),
        key("secondary-alt-1", Format::Heading(1), EDITOR, cx),
        key("secondary-alt-2", Format::Heading(2), EDITOR, cx),
        key("secondary-alt-3", Format::Heading(3), EDITOR, cx),
        key("secondary-shift-7", Format::NumberedList, EDITOR, cx),
        key("secondary-shift-8", Format::BulletList, EDITOR, cx),
        key("secondary-shift-9", Format::TaskList, EDITOR, cx),
        key("secondary-shift-.", Format::Quote, EDITOR, cx),
        key("escape", Dismiss, Some("Picture"), cx),
        key("secondary-n", NewTab, None, cx),
        key("secondary-t", NewTab, None, cx),
        key("secondary-shift-n", NewWindow, None, cx),
        key("secondary-o", OpenFile, None, cx),
        key("secondary-shift-o", OpenFolder, None, cx),
        key("secondary-s", Save, None, cx),
        key("secondary-shift-s", SaveAs, None, cx),
        key("secondary-shift-e", ExportHtml, None, cx),
        key("secondary-w", CloseTab, None, cx),
        key("secondary-shift-t", ReopenTab, None, cx),
        key("secondary-q", Quit, None, cx),
        key("ctrl-tab", NextTab, None, cx),
        key("ctrl-shift-tab", PreviousTab, None, cx),
        key("secondary-f", Find, None, cx),
        key("secondary-alt-f", Replace, None, cx),
        key("secondary-g", FindNext, None, cx),
        key("secondary-shift-g", FindPrevious, None, cx),
        key("f3", FindNext, None, cx),
        key("shift-f3", FindPrevious, None, cx),
        key("enter", FindNext, FIELD, cx),
        key("shift-enter", FindPrevious, FIELD, cx),
        key("escape", Dismiss, FIELD, cx),
        key("tab", NextField, FIELD, cx),
        key("shift-tab", NextField, FIELD, cx),
        key("secondary-1", SetLayout(Layout::Source), None, cx),
        key("secondary-2", SetLayout(Layout::Split), None, cx),
        key("secondary-3", SetLayout(Layout::Preview), None, cx),
        key("secondary-4", SetLayout(Layout::Visual), None, cx),
        key("secondary-\\", ToggleSidebar, None, cx),
        key("secondary-shift-l", ToggleOutline, None, cx),
        key("secondary-=", LargerText, None, cx),
        key("secondary-+", LargerText, None, cx),
        key("secondary--", SmallerText, None, cx),
        key("secondary-0", NormalText, None, cx),
    ];
    cx.bind_keys(keys);
}

/// Binds keys, with `secondary` as Command on macOS and Control elsewhere.
pub fn key(keys: &str, action: impl Action, context: Option<&str>, cx: &App) -> KeyBinding {
    let context = context.map(|context| {
        gpui::KeyBindingContextPredicate::parse(context).expect("contexts are valid").into()
    });
    KeyBinding::load(keys, Box::new(action), context, false, None, cx).expect("keys are valid")
}

/// Word left, word right, and deleting them.
#[cfg(target_os = "macos")]
const WORD_KEYS: (&str, &str, &str, &str) =
    ("alt-left", "alt-right", "alt-backspace", "alt-delete");
#[cfg(not(target_os = "macos"))]
const WORD_KEYS: (&str, &str, &str, &str) =
    ("ctrl-left", "ctrl-right", "ctrl-backspace", "ctrl-delete");

fn motion_keys(context: Option<&str>, cx: &App) -> Vec<KeyBinding> {
    let mut keys = vec![
        ("left", Motion::Left),
        ("right", Motion::Right),
        ("up", Motion::Up),
        ("down", Motion::Down),
        ("pageup", Motion::PageUp),
        ("pagedown", Motion::PageDown),
        ("home", Motion::LineStart),
        ("end", Motion::LineEnd),
        ("secondary-home", Motion::DocumentStart),
        ("secondary-end", Motion::DocumentEnd),
        (WORD_KEYS.0, Motion::WordLeft),
        (WORD_KEYS.1, Motion::WordRight),
    ];
    if cfg!(target_os = "macos") {
        keys.extend([
            ("cmd-left", Motion::LineStart),
            ("cmd-right", Motion::LineEnd),
            ("cmd-up", Motion::DocumentStart),
            ("cmd-down", Motion::DocumentEnd),
        ]);
    }
    let bind = |keys: &str, motion, extend| key(keys, Move { motion, extend }, context, cx);
    keys.into_iter()
        .flat_map(|(keys, motion)| {
            [bind(keys, motion, false), bind(&format!("shift-{keys}"), motion, true)]
        })
        .collect()
}
