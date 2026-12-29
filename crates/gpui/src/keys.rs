//! Actions and their keys.

use std::path::PathBuf;

use gpui::{Action, App, KeyBinding, actions};
use plainleaf_app::{
    editing::Snippet,
    settings::{Appearance, Layout},
};

use crate::shortcuts::Shortcuts;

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
        ToggleLineNumbers,
        OpenSettings,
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

pub const EDITOR: &str = "Editor";
const FIELD: &str = "Field";

/// Replaces all keys with the fixed ones and the user's shortcuts.
pub fn bind(shortcuts: &Shortcuts, cx: &mut App) {
    let shortcuts = shortcuts.bindings(cx);
    let fixed = fixed_keys(cx);
    cx.clear_key_bindings();
    cx.bind_keys(shortcuts);
    cx.bind_keys(fixed);
}

/// Keys that can't be changed.
pub fn fixed_keys(cx: &App) -> Vec<KeyBinding> {
    fn on(context: &str, keys: &str, action: impl Action, cx: &App) -> KeyBinding {
        key(keys, Box::new(action), Some(context), cx)
    }
    let mut all = vec![
        on(EDITOR, "enter", Newline, cx),
        on(EDITOR, "shift-enter", Newline, cx),
        on(EDITOR, "tab", Indent, cx),
        on(EDITOR, "shift-tab", Outdent, cx),
        on(FIELD, "enter", FindNext, cx),
        on(FIELD, "shift-enter", FindPrevious, cx),
        on(FIELD, "tab", NextField, cx),
        on(FIELD, "shift-tab", NextField, cx),
    ];
    for context in [EDITOR, FIELD, "Cover"] {
        all.push(on(context, "escape", Dismiss, cx));
    }
    for context in [EDITOR, FIELD] {
        all.extend(motion_keys(context, cx));
        all.extend([
            on(context, "backspace", Backspace, cx),
            on(context, "shift-backspace", Backspace, cx),
            on(context, "delete", Delete, cx),
            on(context, WORD_KEYS.2, DeleteWordLeft, cx),
            on(context, WORD_KEYS.3, DeleteWordRight, cx),
            on(context, "secondary-a", SelectAll, cx),
            on(context, "secondary-c", Copy, cx),
            on(context, "secondary-x", Cut, cx),
            on(context, "secondary-v", Paste, cx),
            on(context, "secondary-z", Undo, cx),
            on(context, "secondary-shift-z", Redo, cx),
        ]);
        if cfg!(not(target_os = "macos")) {
            all.push(on(context, "ctrl-y", Redo, cx));
        }
    }
    all
}

/// Binds keys, with `secondary` as Command on macOS and Control elsewhere.
pub fn key(keys: &str, action: Box<dyn Action>, context: Option<&str>, cx: &App) -> KeyBinding {
    let context = context.map(|context| {
        gpui::KeyBindingContextPredicate::parse(context).expect("contexts are valid").into()
    });
    KeyBinding::load(keys, action, context, false, None, cx).expect("keys are valid")
}

/// Word left, word right, and deleting them.
#[cfg(target_os = "macos")]
const WORD_KEYS: (&str, &str, &str, &str) =
    ("alt-left", "alt-right", "alt-backspace", "alt-delete");
#[cfg(not(target_os = "macos"))]
const WORD_KEYS: (&str, &str, &str, &str) =
    ("ctrl-left", "ctrl-right", "ctrl-backspace", "ctrl-delete");

fn motion_keys(context: &str, cx: &App) -> Vec<KeyBinding> {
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
    let bind = |keys: &str, motion, extend| {
        key(keys, Box::new(Move { motion, extend }), Some(context), cx)
    };
    keys.into_iter()
        .flat_map(|(keys, motion)| {
            [bind(keys, motion, false), bind(&format!("shift-{keys}"), motion, true)]
        })
        .collect()
}
