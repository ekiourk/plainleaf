//! Commands with a shortcut that the user can change.

use std::collections::BTreeMap;

use gpui::{Action, App, KeyBinding, Keystroke, Modifiers, OperatingSystem};
use plainleaf_app::settings::Layout;

use crate::keys::*;

/// Keys the user chose, by command. No keys means no shortcut.
pub type Chosen = BTreeMap<String, String>;

pub struct Command {
    /// The name in the settings file.
    pub id: &'static str,
    pub name: &'static str,
    pub group: &'static str,
    defaults: &'static [&'static str],
    /// Works only while a document has the focus.
    in_text: bool,
    action: Box<dyn Action>,
    keys: Vec<Keystroke>,
    pub is_changed: bool,
}

pub struct Shortcuts {
    pub commands: Vec<Command>,
    os: OperatingSystem,
}

impl Shortcuts {
    pub fn new(chosen: &Chosen, cx: &App) -> Self {
        let os = cx.platform_info().os;
        let mut commands = commands();
        for command in &mut commands {
            // A shortcut that can't be read counts as not chosen.
            let own = match chosen.get(command.id).map(String::as_str) {
                Some("") => Some(vec![]),
                Some(keys) => Keystroke::parse_with_os(keys, os).ok().map(|keys| vec![keys]),
                None => None,
            };
            command.is_changed = own.is_some();
            command.keys = own.unwrap_or_else(|| usual_keys(command, os));
        }
        Self { commands, os }
    }

    pub fn bindings(&self, cx: &App) -> Vec<KeyBinding> {
        let bind = |command: &Command, keys: &Keystroke| {
            let context = command.in_text.then_some(EDITOR);
            // GPUI does this itself on Windows, for any keyboard.
            let is_windows = self.os == OperatingSystem::Windows;
            let sent = if is_windows { keys.clone() } else { as_sent(keys) };
            key(&self.write(&sent), command.action.boxed_clone(), context, cx)
        };
        let commands = self.commands.iter();
        commands.flat_map(|command| command.keys.iter().map(|keys| bind(command, keys))).collect()
    }

    /// The first shortcut of an action, as shown to the user.
    pub fn hint(&self, action: &dyn Action) -> Option<String> {
        let command = self.commands.iter().find(|command| command.action.partial_eq(action))?;
        command.keys.first().map(|keys| self.show(keys))
    }

    /// All shortcuts of a command, as shown to the user.
    pub fn label(&self, command: &Command) -> String {
        let keys: Vec<_> = command.keys.iter().map(|keys| self.show(keys)).collect();
        keys.join(" or ")
    }

    /// Why a command can't have this shortcut.
    pub fn problem(&self, id: &str, keys: &Keystroke, cx: &App) -> Option<String> {
        let Modifiers { control, alt, platform, .. } = keys.modifiers;
        // Option types characters on a Mac.
        let is_command = control || platform || alt && self.os != OperatingSystem::Mac;
        if !is_command && !is_function_key(&keys.key) {
            let main = if self.os == OperatingSystem::Mac { "Command" } else { "Ctrl" };
            return Some(format!("Use {main} together with another key, or a function key."));
        }
        let sent = as_sent(keys);
        let is_same = |other: &Keystroke| {
            let other = as_sent(other);
            other.modifiers == sent.modifiers && other.key == sent.key
        };
        let shown = self.show(keys);
        if fixed_keys(cx).iter().any(|bound| is_same(bound.keystrokes()[0].inner())) {
            return Some(format!("{shown} is needed for editing text."));
        }
        let mut others = self.commands.iter().filter(|command| command.id != id);
        let owner = others.find(|command| command.keys.iter().any(is_same))?;
        Some(format!("{shown} is already used for “{}”.", owner.name))
    }

    /// Why a command can't have its usual shortcuts back.
    pub fn reset_problem(&self, id: &str, cx: &App) -> Option<String> {
        let command = self.commands.iter().find(|command| command.id == id)?;
        usual_keys(command, self.os).iter().find_map(|keys| self.problem(id, keys, cx))
    }

    /// The form used in the settings file.
    pub fn write(&self, keys: &Keystroke) -> String {
        keys.unparse(self.os)
    }

    fn show(&self, keys: &Keystroke) -> String {
        let Modifiers { control, alt, shift, platform, function } = keys.modifiers;
        let system = match self.os {
            OperatingSystem::Mac => "Cmd",
            OperatingSystem::Windows => "Win",
            _ => "Super",
        };
        let modifiers = [
            (function, "Fn"),
            (platform, system),
            (control, "Ctrl"),
            (alt, "Alt"),
            (shift, "Shift"),
        ];
        let mut parts: Vec<_> = modifiers
            .into_iter()
            .filter(|(is_held, _)| *is_held)
            .map(|(_, name)| name.to_owned())
            .collect();
        let mut letters = keys.key.chars();
        parts.extend(letters.next().map(|first| first.to_uppercase().chain(letters).collect()));
        parts.join("+")
    }
}

fn usual_keys(command: &Command, os: OperatingSystem) -> Vec<Keystroke> {
    let parse = |keys: &&str| Keystroke::parse_with_os(keys, os).expect("usual keys are valid");
    command.defaults.iter().map(parse).collect()
}

/// Keyboards send Shift+8 as “*” without Shift. This knows the symbols of the
/// US layout, which many others share. On the rest, users can choose other keys.
fn as_sent(keys: &Keystroke) -> Keystroke {
    const PLAIN: &str = "`1234567890-=[]\\;',./";
    const SHIFTED: &str = "~!@#$%^&*()_+{}|:\"<>?";
    let mut pairs = PLAIN.chars().zip(SHIFTED.chars());
    let symbol = pairs.find(|(plain, _)| keys.key.chars().eq([*plain]));
    let mut sent = keys.clone();
    if sent.modifiers.shift
        && let Some((_, shifted)) = symbol
    {
        sent.modifiers.shift = false;
        sent.key = shifted.to_string();
    }
    sent
}

fn is_function_key(key: &str) -> bool {
    key.strip_prefix('f').is_some_and(|number| number.parse::<u8>().is_ok())
}

fn commands() -> Vec<Command> {
    let mac = cfg!(target_os = "macos");
    let replace: &[_] = if mac { &["secondary-alt-f"] } else { &["secondary-alt-f", "ctrl-h"] };
    let mut commands = vec![];
    let mut group =
        |group, in_text, rows: Vec<(_, _, &'static [&'static str], Box<dyn Action>)>| {
            commands.extend(rows.into_iter().map(|(id, name, defaults, action)| Command {
                id,
                name,
                group,
                defaults,
                in_text,
                action,
                keys: vec![],
                is_changed: false,
            }));
        };
    group(
        "Files",
        false,
        vec![
            ("new-tab", "New tab", &["secondary-n", "secondary-t"], NewTab.boxed_clone()),
            ("new-window", "New window", &["secondary-shift-n"], NewWindow.boxed_clone()),
            ("open", "Open", &["secondary-o"], OpenFile.boxed_clone()),
            ("open-folder", "Open folder", &["secondary-shift-o"], OpenFolder.boxed_clone()),
            ("save", "Save", &["secondary-s"], Save.boxed_clone()),
            ("save-as", "Save as", &["secondary-shift-s"], SaveAs.boxed_clone()),
            ("export-html", "Export as HTML", &["secondary-shift-e"], ExportHtml.boxed_clone()),
            ("close-tab", "Close tab", &["secondary-w"], CloseTab.boxed_clone()),
            ("reopen-tab", "Reopen closed tab", &["secondary-shift-t"], ReopenTab.boxed_clone()),
            ("quit", "Quit", &["secondary-q"], Quit.boxed_clone()),
        ],
    );
    let layout = |layout| SetLayout(layout).boxed_clone();
    group(
        "View",
        false,
        vec![
            ("source", "Source", &["secondary-1"], layout(Layout::Source)),
            ("split", "Split", &["secondary-2"], layout(Layout::Split)),
            ("preview", "Preview", &["secondary-3"], layout(Layout::Preview)),
            ("visual", "Visual", &["secondary-4"], layout(Layout::Visual)),
            ("next-tab", "Next tab", &["ctrl-tab"], NextTab.boxed_clone()),
            ("previous-tab", "Previous tab", &["ctrl-shift-tab"], PreviousTab.boxed_clone()),
            ("folder", "Folder", &["secondary-\\"], ToggleSidebar.boxed_clone()),
            ("outline", "Outline", &["secondary-shift-l"], ToggleOutline.boxed_clone()),
            ("line-numbers", "Line numbers", &[], ToggleLineNumbers.boxed_clone()),
            (
                "larger-text",
                "Larger text",
                &["secondary-+", "secondary-="],
                LargerText.boxed_clone(),
            ),
            ("smaller-text", "Smaller text", &["secondary--"], SmallerText.boxed_clone()),
            ("normal-text", "Normal text size", &["secondary-0"], NormalText.boxed_clone()),
            ("settings", "Settings", &["secondary-,"], OpenSettings.boxed_clone()),
        ],
    );
    group(
        "Search",
        false,
        vec![
            ("find", "Find", &["secondary-f"], Find.boxed_clone()),
            ("replace", "Find and replace", replace, Replace.boxed_clone()),
            ("find-next", "Next match", &["secondary-g", "f3"], FindNext.boxed_clone()),
            (
                "find-previous",
                "Previous match",
                &["secondary-shift-g", "shift-f3"],
                FindPrevious.boxed_clone(),
            ),
        ],
    );
    group(
        "Format",
        true,
        vec![
            ("bold", "Bold", &["secondary-b"], Format::Bold.boxed_clone()),
            ("italic", "Italic", &["secondary-i"], Format::Italic.boxed_clone()),
            ("strike", "Strikethrough", &["secondary-shift-x"], Format::Strike.boxed_clone()),
            ("highlight", "Highlight", &["secondary-shift-h"], Format::Highlight.boxed_clone()),
            ("code", "Inline code", &["secondary-e"], Format::Code.boxed_clone()),
            ("link", "Link", &["secondary-k"], Format::Link.boxed_clone()),
            ("paragraph", "Paragraph", &["secondary-alt-0"], Format::Heading(0).boxed_clone()),
            ("heading-1", "Heading 1", &["secondary-alt-1"], Format::Heading(1).boxed_clone()),
            ("heading-2", "Heading 2", &["secondary-alt-2"], Format::Heading(2).boxed_clone()),
            ("heading-3", "Heading 3", &["secondary-alt-3"], Format::Heading(3).boxed_clone()),
            (
                "bullet-list",
                "Bullet list",
                &["secondary-shift-8"],
                Format::BulletList.boxed_clone(),
            ),
            (
                "numbered-list",
                "Numbered list",
                &["secondary-shift-7"],
                Format::NumberedList.boxed_clone(),
            ),
            ("task-list", "Task list", &["secondary-shift-9"], Format::TaskList.boxed_clone()),
            ("quote", "Quote", &["secondary-shift-."], Format::Quote.boxed_clone()),
            ("tidy-table", "Tidy table", &[], Format::Table.boxed_clone()),
        ],
    );
    commands
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use gpui::TestAppContext;

    use super::*;

    const MAIN: &str = if cfg!(target_os = "macos") { "Cmd" } else { "Ctrl" };

    fn keys(source: &str, cx: &App) -> Keystroke {
        Keystroke::parse_with_os(source, cx.platform_info().os).unwrap()
    }

    fn with(chosen: &[(&str, &str)], cx: &App) -> Shortcuts {
        let own = |(id, keys): &(&str, &str)| (id.to_string(), keys.to_string());
        Shortcuts::new(&chosen.iter().map(own).collect(), cx)
    }

    fn label(shortcuts: &Shortcuts, id: &str) -> String {
        let command = shortcuts.commands.iter().find(|command| command.id == id).unwrap();
        shortcuts.label(command)
    }

    #[gpui::test]
    fn the_usual_shortcuts_are_valid_and_used_once(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let shortcuts = with(&[], cx);
            let mut seen = HashSet::new();
            for command in &shortcuts.commands {
                assert_eq!(command.keys.len(), command.defaults.len(), "{}", command.id);
                assert!(seen.insert(command.id.to_owned()), "{}", command.id);
                for keys in &command.keys {
                    assert_eq!(shortcuts.problem(command.id, keys, cx), None, "{}", command.id);
                    assert!(seen.insert(shortcuts.write(keys)), "{}", command.id);
                }
            }
        });
    }

    #[gpui::test]
    fn shortcuts_are_shown_in_plain_words(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let shortcuts = with(&[], cx);
            assert_eq!(shortcuts.hint(&SaveAs), Some(format!("{MAIN}+Shift+S")));
            assert_eq!(shortcuts.hint(&NextTab), Some("Ctrl+Tab".into()));
            assert_eq!(shortcuts.hint(&SmallerText), Some(format!("{MAIN}+-")));
            assert_eq!(shortcuts.hint(&Format::Heading(2)), Some(format!("{MAIN}+Alt+2")));
            assert_eq!(shortcuts.hint(&Format::Table), None);
            assert_eq!(label(&shortcuts, "find-next"), format!("{MAIN}+G or F3"));
        });
    }

    #[gpui::test]
    fn a_chosen_shortcut_replaces_the_usual_ones(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let shortcuts = with(&[("find-next", "f6")], cx);
            assert_eq!(label(&shortcuts, "find-next"), "F6");
            let bindings = shortcuts.bindings(cx);
            let own: Vec<_> =
                bindings.iter().filter(|bound| bound.action().partial_eq(&FindNext)).collect();
            assert_eq!(own.len(), 1);
            assert_eq!(own[0].keystrokes()[0].key(), "f6");
        });
    }

    #[gpui::test]
    fn a_command_can_have_no_shortcut(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let shortcuts = with(&[("save", "")], cx);
            assert_eq!(shortcuts.hint(&Save), None);
            assert!(!shortcuts.bindings(cx).iter().any(|bound| bound.action().partial_eq(&Save)));
        });
    }

    #[gpui::test]
    fn unreadable_shortcuts_and_unknown_commands_are_ignored(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let shortcuts = with(&[("save", "ctrl-a-b"), ("from-the-future", "f9")], cx);
            assert_eq!(shortcuts.hint(&Save), Some(format!("{MAIN}+S")));
        });
    }

    #[gpui::test]
    fn a_shortcut_belongs_to_one_command(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let shortcuts = with(&[], cx);
            let taken = keys("secondary-s", cx);
            let problem = shortcuts.problem("bold", &taken, cx).unwrap();
            assert_eq!(problem, format!("{MAIN}+S is already used for “Save”."));
            assert_eq!(shortcuts.problem("save", &taken, cx), None);
        });
    }

    #[gpui::test]
    fn keys_that_edit_text_stay_reserved(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let shortcuts = with(&[], cx);
            for source in ["secondary-c", "secondary-z", "shift-left", "secondary-home"] {
                assert!(shortcuts.problem("bold", &keys(source, cx), cx).is_some(), "{source}");
            }
        });
    }

    #[gpui::test]
    fn keys_that_type_a_character_are_no_shortcuts(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let shortcuts = with(&[], cx);
            for source in ["a", "shift-a", "space", "tab"] {
                assert!(shortcuts.problem("bold", &keys(source, cx), cx).is_some(), "{source}");
            }
            for source in ["f5", "shift-f5", "ctrl-shift-y"] {
                assert_eq!(shortcuts.problem("bold", &keys(source, cx), cx), None, "{source}");
            }
        });
    }

    #[gpui::test]
    fn usual_shortcuts_return_only_if_they_are_free(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let shortcuts = with(&[("save", "f5"), ("bold", "secondary-s")], cx);
            let problem = shortcuts.reset_problem("save", cx).unwrap();
            assert!(problem.contains("Bold"), "{problem}");
            assert_eq!(shortcuts.reset_problem("bold", cx), None);
        });
    }

    #[cfg(not(target_os = "windows"))]
    #[gpui::test]
    fn shifted_symbols_are_bound_the_way_keyboards_send_them(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let bindings = with(&[], cx).bindings(cx);
            let sent = |action: Format| {
                let bound = bindings.iter().find(|bound| bound.action().partial_eq(&action));
                let keys = bound.unwrap().keystrokes()[0].inner().clone();
                (keys.key, keys.modifiers.shift)
            };
            assert_eq!(sent(Format::BulletList), ("*".into(), false));
            assert_eq!(sent(Format::NumberedList), ("&".into(), false));
            assert_eq!(sent(Format::TaskList), ("(".into(), false));
            assert_eq!(sent(Format::Quote), (">".into(), false));
            assert_eq!(sent(Format::Strike), ("x".into(), true));
        });
    }

    #[gpui::test]
    fn a_shifted_symbol_is_taken_however_it_is_written(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let shortcuts = with(&[], cx);
            let problem = shortcuts.problem("bold", &keys("secondary-*", cx), cx).unwrap();
            assert!(problem.contains("Bullet list"), "{problem}");
            assert_eq!(shortcuts.hint(&Format::BulletList), Some(format!("{MAIN}+Shift+8")));
        });
    }
}
