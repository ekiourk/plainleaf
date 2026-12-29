//! A window: its tabs, and the commands that work on them.

use std::{
    collections::HashSet,
    ops::Range,
    path::{Path, PathBuf},
    time::Duration,
};

use gpui::{
    AnyView, App, AsyncWindowContext, Bounds, Context, Entity, EventEmitter, ExternalPaths,
    FocusHandle, Focusable, Global, PathPromptOptions, Pixels, Point, PromptLevel, SharedString,
    Subscription, Task, WeakEntity, Window, prelude::*, px,
};
use plainleaf_app::{
    files::{FileError, is_markdown},
    find::Query,
    outline::{Heading, outline},
    session::{Closed, Session},
    settings::{Layout, Settings},
    statistics::Statistics,
    theme,
};
use plainleaf_core::{EditKind, Selection, Transaction};

use crate::{
    block_layout::ViewKind,
    editor::{Editor, EditorEvent},
    field::{Field, FieldChanged},
    keys::*,
    media::{Picture, percent_decoded},
    settings_screen::SettingsScreen,
    sidebar::Sidebar,
    store::Store,
    viewer::Viewer,
};

/// How long to wait for typing to pause before counting words.
const PAUSE: Duration = Duration::from_millis(150);

/// How many closed tabs can be reopened.
const CLOSED_TABS: usize = 20;

/// Facts about a document that are worked out in the background.
#[derive(Clone, Debug, Default)]
pub struct Info {
    pub outline: Vec<Heading>,
    pub statistics: Statistics,
}

pub struct Tab {
    pub session: Entity<Session>,
    pub source: Entity<Editor>,
    pub visual: Entity<Editor>,
    pub preview: Entity<Editor>,
    pub info: Info,
    revision: Option<u64>,
    counting: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

/// Something that covers the text, such as an enlarged picture.
pub struct Cover {
    pub view: AnyView,
    _subscriptions: [Subscription; 2],
}

/// The user closed what covers the text.
pub struct CloseCover;

pub struct FindBar {
    pub query: Entity<Field>,
    pub replacement: Entity<Field>,
    pub replaces: bool,
    pub case_sensitive: bool,
    pub regex: bool,
    pub matches: Vec<Range<usize>>,
    pub error: Option<String>,
    revision: Option<u64>,
    _subscription: Subscription,
}

pub struct Workspace {
    pub store: Entity<Store>,
    pub tabs: Vec<Tab>,
    pub active: usize,
    pub layout: Layout,
    pub sidebar: Sidebar,
    /// Closed tabs and the places they had, oldest first.
    closed: Vec<(usize, Closed)>,
    pub cover: Option<Cover>,
    pub find: Option<FindBar>,
    pub notice: Option<SharedString>,
    pub shows_menu: bool,
    /// Where the mouse went down on the empty part of the top bar.
    pub grabbed_at: Option<Point<Pixels>>,
    /// Where the editors are in the window.
    pub views: Bounds<Pixels>,
    /// Whether the divider of the split view is being dragged.
    pub is_resizing: bool,
    pub focus: FocusHandle,
    title: String,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for Workspace {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Workspace {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let store = Store::global(cx);
        let settings = store.read(cx).settings.clone();
        let this = cx.weak_entity();
        let open = &mut cx.default_global::<OpenWorkspaces>().0;
        open.retain(|workspace| workspace.upgrade().is_some());
        open.push(this.clone());
        window.on_window_should_close(cx, move |window, cx| {
            this.update(cx, |workspace, cx| workspace.may_close(window, cx)).unwrap_or(true)
        });
        let subscriptions = vec![
            cx.observe(&store, |_, _, cx| cx.notify()),
            cx.observe_window_appearance(window, |workspace, _, cx| {
                workspace.store.update(cx, |store, cx| store.apply_look(cx));
                // This also reports a change of who draws the window's frame.
                cx.notify();
            }),
            cx.observe_button_layout_changed(window, |_, _, cx| cx.notify()),
            cx.observe_window_activation(window, |workspace, window, cx| {
                if window.is_window_active() {
                    workspace.check_files(window, cx);
                }
            }),
        ];
        let mut workspace = Self {
            store,
            tabs: vec![],
            active: 0,
            layout: settings.layout,
            sidebar: Sidebar::default(),
            closed: vec![],
            cover: None,
            find: None,
            notice: None,
            shows_menu: false,
            grabbed_at: None,
            views: Bounds::default(),
            is_resizing: false,
            focus: cx.focus_handle(),
            title: String::new(),
            _subscriptions: subscriptions,
        };
        if settings.show_sidebar {
            workspace.sidebar.show(settings.folder);
        }
        workspace.new_tab(&NewTab, window, cx);
        workspace
    }

    pub fn tab(&self) -> &Tab {
        &self.tabs[self.active]
    }

    /// The editor that commands work on.
    pub fn main_editor(&self) -> &Entity<Editor> {
        match self.layout {
            Layout::Source | Layout::Split => &self.tab().source,
            Layout::Visual => &self.tab().visual,
            Layout::Preview => &self.tab().preview,
        }
    }

    pub fn settings<'a>(&self, cx: &'a App) -> &'a Settings {
        &self.store.read(cx).settings
    }

    fn change_settings(&self, cx: &mut App, change: impl FnOnce(&mut Settings)) {
        self.store.update(cx, |store, cx| store.change_settings(cx, change));
    }

    fn say(&mut self, notice: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.notice = Some(notice.into());
        cx.notify();
    }

    // Tabs

    pub fn new_tab(&mut self, _: &NewTab, window: &mut Window, cx: &mut Context<Self>) {
        let session = self.store.update(cx, Store::blank);
        self.add_tab(session, window, cx);
    }

    pub fn add_tab(
        &mut self,
        session: Entity<Session>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(index) = self.tabs.iter().position(|tab| tab.session == session) {
            self.activate(index, window, cx);
            return;
        }
        let media = self.store.read(cx).media.clone();
        let text_size = self.settings(cx).text_size as f32;
        let mut editor = |view, cx: &mut Context<Self>| {
            let (session, media) = (session.clone(), media.clone());
            cx.new(|cx| Editor::new(session, media, view, text_size, window, cx))
        };
        let source = editor(ViewKind::Source, cx);
        let visual = editor(ViewKind::Visual, cx);
        let preview = editor(ViewKind::Preview, cx);
        let subscriptions = vec![
            cx.subscribe_in(&source, window, Self::editor_event),
            cx.subscribe_in(&visual, window, Self::editor_event),
            cx.subscribe_in(&preview, window, Self::editor_event),
            cx.observe(&session, |workspace, session, cx| {
                workspace.document_changed(&session, cx);
            }),
        ];
        let tab = Tab {
            session: session.clone(),
            source,
            visual,
            preview,
            info: Info::default(),
            revision: None,
            counting: None,
            _subscriptions: subscriptions,
        };
        let replaces_unused =
            self.tabs.get(self.active).is_some_and(|tab| tab.session.read(cx).is_unused());
        let index = if replaces_unused {
            self.tabs[self.active] = tab;
            self.active
        } else {
            let index = (self.active + 1).min(self.tabs.len());
            self.tabs.insert(index, tab);
            index
        };
        self.document_changed(&session, cx);
        self.activate(index, window, cx);
    }

    pub fn activate(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.active = index;
        self.cover = None;
        if let Some(find) = &mut self.find {
            find.revision = None;
        }
        self.update_matches(cx);
        let editor = self.main_editor().clone();
        editor.read(cx).focus.clone().focus(window, cx);
        cx.notify();
    }

    fn step_tab(&mut self, step: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.activate((self.active + step) % self.tabs.len(), window, cx);
    }

    /// Closes a tab, after asking about unsaved work.
    pub fn close_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let session = self.tabs[index].session.clone();
        let confirmed = self.confirm_close(vec![session.clone()], window, cx);
        cx.spawn_in(window, async move |this, cx| {
            if !confirmed.await {
                return;
            }
            // The window may be gone by now, which closed the tab as well.
            let _ = this.update_in(cx, |workspace, window, cx| {
                workspace.remove_tab(&session, window, cx);
            });
        })
        .detach();
    }

    fn remove_tab(
        &mut self,
        session: &Entity<Session>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self.tabs.iter().position(|tab| tab.session == *session) else {
            return;
        };
        let is_elsewhere = self.is_elsewhere(session, cx);
        // Work that another window shows isn't given up.
        let closed = session.read(cx).closed();
        if let Some(closed) = closed.filter(|closed| !is_elsewhere || !closed.has_unsaved_work()) {
            self.closed.push((index, closed));
            let extra = self.closed.len().saturating_sub(CLOSED_TABS);
            self.closed.drain(..extra);
        }
        self.tabs.remove(index);
        if self.tabs.is_empty() {
            self.active = 0;
            self.new_tab(&NewTab, window, cx);
            return;
        }
        if index < self.active || self.active == self.tabs.len() {
            self.active -= 1;
        }
        self.activate(self.active, window, cx);
    }

    /// Brings back the tab that was closed last.
    fn reopen_tab(&mut self, _: &ReopenTab, window: &mut Window, cx: &mut Context<Self>) {
        let Some((place, closed)) = self.closed.pop() else { return };
        let title = closed.path().and_then(Path::file_name).unwrap_or_default().to_owned();
        let session = match self.store.update(cx, |store, cx| store.reopen(closed, cx)) {
            Ok(session) => session,
            Err(error) => {
                let title = title.to_string_lossy();
                self.say(format!("Could not reopen “{title}”: {}", explain(&error)), cx);
                return;
            }
        };
        let is_shown = self.tabs.iter().any(|tab| tab.session == session);
        self.add_tab(session.clone(), window, cx);
        if !is_shown {
            self.move_tab(self.active, place, cx);
        }
        let selection = session.read(cx).buffer.document().selection();
        // This also scrolls to the caret.
        self.main_editor().clone().update(cx, |editor, cx| editor.select(selection, window, cx));
    }

    /// Moves a tab to another place. The same document stays on screen.
    pub fn move_tab(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        if from >= self.tabs.len() {
            return;
        }
        let to = to.min(self.tabs.len() - 1);
        let tab = self.tabs.remove(from);
        self.tabs.insert(to, tab);
        self.active = match self.active {
            active if active == from => to,
            active if from < active && active <= to => active - 1,
            active if to <= active && active < from => active + 1,
            active => active,
        };
        cx.notify();
    }

    /// Whether another window shows this document.
    fn is_elsewhere(&self, session: &Entity<Session>, cx: &Context<Self>) -> bool {
        let this = cx.entity();
        workspaces(cx)
            .into_iter()
            .filter(|other| *other != this)
            .any(|other| other.read(cx).tabs.iter().any(|tab| tab.session == *session))
    }

    /// Asks what to do with unsaved work that no other window shows.
    /// Resolves to whether closing may go on.
    pub fn confirm_close(
        &self,
        sessions: Vec<Entity<Session>>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Task<bool> {
        let sessions =
            sessions.into_iter().filter(|session| !self.is_elsewhere(session, cx)).collect();
        self.settle(sessions, window, cx)
    }

    /// Asks about each document with unsaved work, and saves or drops it.
    fn settle(
        &self,
        sessions: Vec<Entity<Session>>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Task<bool> {
        let unsaved: Vec<_> =
            sessions.into_iter().filter(|session| session.read(cx).is_dirty()).collect();
        cx.spawn_in(window, async move |this, cx| {
            let mut dropped = vec![];
            for session in unsaved {
                let title = session.read_with(cx, |session, _| session.title());
                let question = format!("Do you want to save the changes to “{title}”?");
                let detail = "Your changes will be lost if you don’t save them.";
                let answers = ["Save", "Don’t Save", "Cancel"];
                let Some(answer) = ask(cx, &question, detail, &answers).await else {
                    return false;
                };
                match answer {
                    0 => {
                        let saving = this.update_in(cx, |workspace, window, cx| {
                            workspace.save_session(session.clone(), window, cx)
                        });
                        let Ok(saving) = saving else { return false };
                        if !saving.await {
                            return false;
                        }
                    }
                    1 => dropped.push(session.read_with(cx, |session, _| session.id())),
                    _ => return false,
                }
            }
            this.update(cx, |workspace, cx| {
                workspace.store.update(cx, |store, _| {
                    for id in dropped {
                        store.discard_draft(id);
                    }
                });
            })
            .is_ok()
        })
    }

    /// Closes the window, after asking about unsaved work.
    pub fn close_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.may_close(window, cx) {
            window.remove_window();
        }
    }

    /// Whether the window can close at once. If not, it asks and closes later.
    fn may_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let sessions: Vec<_> = self.tabs.iter().map(|tab| tab.session.clone()).collect();
        if !sessions.iter().any(|session| session.read(cx).is_dirty()) {
            return true;
        }
        let confirmed = self.confirm_close(sessions, window, cx);
        cx.spawn_in(window, async move |_, cx| {
            if confirmed.await {
                // An error means the window is already closed.
                let _ = cx.update(|window, _| window.remove_window());
            }
        })
        .detach();
        false
    }

    fn quit(&mut self, _: &Quit, window: &mut Window, cx: &mut Context<Self>) {
        let mut sessions: Vec<Entity<Session>> = vec![];
        for workspace in workspaces(cx) {
            let tabs = if workspace == cx.entity() { &self.tabs } else { &workspace.read(cx).tabs };
            sessions.extend(tabs.iter().map(|tab| tab.session.clone()));
        }
        // Windows can show the same document.
        let mut seen = HashSet::new();
        sessions.retain(|session| seen.insert(session.entity_id()));
        let confirmed = self.settle(sessions, window, cx);
        cx.spawn_in(window, async move |_, cx| {
            if confirmed.await {
                // An error means the app is already quitting.
                let _ = cx.update(|_, cx| cx.quit());
            }
        })
        .detach();
    }

    // Files

    fn open_file(&mut self, _: &OpenFile, window: &mut Window, cx: &mut Context<Self>) {
        let options = PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Open".into()),
        };
        self.pick(options, window, cx, |workspace, paths, window, cx| {
            workspace.open_paths(&paths, window, cx);
        });
    }

    fn open_folder(&mut self, _: &OpenFolder, window: &mut Window, cx: &mut Context<Self>) {
        let options = PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Open Folder".into()),
        };
        self.pick(options, window, cx, |workspace, paths, _, cx| {
            if let Some(folder) = paths.into_iter().next() {
                workspace.show_folder(folder, cx);
            }
        });
    }

    fn pick(
        &mut self,
        options: PathPromptOptions,
        window: &Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, Vec<PathBuf>, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let picked = cx.prompt_for_paths(options);
        cx.spawn_in(window, async move |this, cx| {
            let Ok(picked) = picked.await else { return };
            // The window may have been closed behind the dialog.
            let _ = this.update_in(cx, |workspace, window, cx| match picked {
                Ok(Some(paths)) => then(workspace, paths, window, cx),
                Ok(None) => {}
                Err(error) => workspace.say(dialog_failed(&error), cx),
            });
        })
        .detach();
    }

    /// Opens files in tabs, and shows a folder in the sidebar.
    pub fn open_paths(&mut self, paths: &[PathBuf], window: &mut Window, cx: &mut Context<Self>) {
        for path in paths {
            if path.is_dir() {
                self.show_folder(path.clone(), cx);
                continue;
            }
            match self.store.update(cx, |store, cx| store.open(path, cx)) {
                Ok(session) => self.add_tab(session, window, cx),
                Err(error) => {
                    let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy();
                    self.say(format!("Could not open “{name}”: {}", explain(&error)), cx);
                }
            }
        }
    }

    /// Shows unsaved work from the last run.
    pub fn restore(
        &mut self,
        sessions: Vec<Entity<Session>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !sessions.is_empty() {
            self.say("Restored unsaved work from last time.", cx);
        }
        for session in sessions {
            self.add_tab(session, window, cx);
        }
    }

    pub fn show_folder(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        self.sidebar.show(Some(folder.clone()));
        self.change_settings(cx, |settings| {
            settings.folder = Some(folder);
            settings.show_sidebar = true;
        });
        cx.notify();
    }

    fn save(&mut self, _: &Save, window: &mut Window, cx: &mut Context<Self>) {
        let session = self.tab().session.clone();
        self.save_session(session, window, cx).detach();
    }

    fn save_as(&mut self, _: &SaveAs, window: &mut Window, cx: &mut Context<Self>) {
        let session = self.tab().session.clone();
        self.save_session_as(session, window, cx).detach();
    }

    /// Resolves to whether the document was saved.
    fn save_session(
        &mut self,
        session: Entity<Session>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<bool> {
        if session.read(cx).path().is_none() {
            return self.save_session_as(session, window, cx);
        }
        let result = session.update(cx, |session, cx| {
            cx.notify();
            session.save()
        });
        match result {
            Ok(()) => {
                self.saved(&session, cx);
                Task::ready(true)
            }
            Err(FileError::ChangedOnDisk) => self.solve_conflict(session, window, cx),
            Err(error) => {
                self.say(format!("Could not save: {}", explain(&error)), cx);
                Task::ready(false)
            }
        }
    }

    fn save_session_as(
        &mut self,
        session: Entity<Session>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<bool> {
        let (folder, name) = {
            let open = session.read(cx);
            let folder = open.path().and_then(Path::parent).or(self.sidebar.root());
            let name = if open.path().is_some() {
                open.title()
            } else {
                suggested_name(open.buffer.document().text().as_str())
            };
            (folder.map_or_else(default_folder, Path::to_owned), name)
        };
        let picked = cx.prompt_for_new_path(&folder, Some(&name));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(picked) = picked.await else { return false };
            this.update(cx, |workspace, cx| {
                let path = match picked {
                    Ok(Some(path)) => with_extension(path, "md"),
                    Ok(None) => return false,
                    Err(error) => {
                        workspace.say(dialog_failed(&error), cx);
                        return false;
                    }
                };
                let result = session.update(cx, |session, cx| {
                    cx.notify();
                    session.save_as(&path)
                });
                if let Err(error) = result {
                    workspace.say(format!("Could not save: {}", explain(&error)), cx);
                    return false;
                }
                workspace.saved(&session, cx);
                workspace.store.update(cx, |store, cx| store.remember(&path, cx));
                workspace.sidebar.refresh();
                // Relative images now start from the new folder.
                for tab in workspace.tabs.iter().filter(|tab| tab.session == session) {
                    for editor in [&tab.source, &tab.visual, &tab.preview] {
                        editor.update(cx, Editor::restyle);
                    }
                }
                true
            })
            .unwrap_or(false)
        })
    }

    fn saved(&mut self, session: &Entity<Session>, cx: &mut Context<Self>) {
        let id = session.read(cx).id();
        self.store.update(cx, |store, _| store.discard_draft(id));
        self.notice = None;
        cx.notify();
    }

    fn solve_conflict(
        &mut self,
        session: Entity<Session>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Task<bool> {
        let title = session.read(cx).title();
        cx.spawn_in(window, async move |this, cx| {
            let question = format!("“{title}” was changed by another program.");
            let detail = "Overwrite replaces that version with yours. Reload shows that version, \
                          and undo brings yours back.";
            let answer = ask(cx, &question, detail, &["Reload", "Overwrite", "Cancel"]).await;
            let solve: fn(&mut Session) -> Result<(), FileError> = match answer {
                // Enter picks the first answer, which can be undone.
                Some(0) => Session::reload,
                Some(1) => Session::overwrite,
                _ => return false,
            };
            let result = session.update(cx, |session, cx| {
                cx.notify();
                solve(session)
            });
            this.update(cx, |workspace, cx| match result {
                Ok(()) => {
                    workspace.saved(&session, cx);
                    true
                }
                Err(error) => {
                    workspace.say(explain(&error), cx);
                    false
                }
            })
            .unwrap_or(false)
        })
    }

    /// Reloads documents that another program changed. Unsaved work is kept
    /// and only announced.
    pub fn check_files(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.sidebar.refresh();
        let sessions: Vec<_> = self.tabs.iter().map(|tab| tab.session.clone()).collect();
        for session in sessions {
            if !session.read(cx).has_changed_on_disk() {
                continue;
            }
            if session.read(cx).is_dirty() {
                let title = session.read(cx).title();
                self.say(format!("“{title}” was also changed by another program."), cx);
                continue;
            }
            let result = session.update(cx, |session, cx| {
                cx.notify();
                session.reload()
            });
            if let Err(error) = result {
                self.say(format!("Could not reload: {}", explain(&error)), cx);
            }
        }
        cx.notify();
    }

    fn export_html(&mut self, _: &ExportHtml, window: &mut Window, cx: &mut Context<Self>) {
        let (title, source, folder) = {
            let session = self.tab().session.read(cx);
            let title = Path::new(&session.title()).with_extension("");
            let folder = session.path().and_then(Path::parent);
            (
                title.to_string_lossy().into_owned(),
                session.buffer.document().text().clone(),
                folder.map_or_else(default_folder, Path::to_owned),
            )
        };
        let exporter = self.store.read(cx).parts.exporter.clone();
        let picked = cx.prompt_for_new_path(&folder, Some(&format!("{title}.html")));
        cx.spawn_in(window, async move |this, cx| {
            let result = match picked.await {
                Ok(Ok(Some(path))) => {
                    let path = with_extension(path, "html");
                    let write = cx.background_executor().spawn(async move {
                        let page = exporter.export(&title, source.as_str(), &theme::light());
                        std::fs::write(&path, page).map(|()| path)
                    });
                    write.await.map_err(|error| format!("Could not export: {error}"))
                }
                Ok(Err(error)) => Err(dialog_failed(&error)),
                _ => return,
            };
            let notice = match result {
                Ok(path) => format!("Exported to {}", path.display()),
                Err(message) => message,
            };
            // The window may have been closed behind the dialog.
            let _ = this.update(cx, |workspace, cx| workspace.say(notice, cx));
        })
        .detach();
    }

    // Links

    fn editor_event(
        &mut self,
        editor: &Entity<Editor>,
        event: &EditorEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            EditorEvent::OpenLink(link) => self.open_link(link, window, cx),
            EditorEvent::ShowPicture(picture) => self.show_picture(editor, picture, window, cx),
            EditorEvent::Scrolled if self.layout == Layout::Split => {
                let tab = self.tab();
                let other = if *editor == tab.source {
                    tab.preview.clone()
                } else if *editor == tab.preview {
                    tab.source.clone()
                } else {
                    return;
                };
                let position = editor.read(cx).position();
                other.update(cx, |other, cx| other.set_position(position, window, cx));
            }
            EditorEvent::Scrolled => {}
        }
    }

    pub fn open_link(&mut self, link: &str, window: &mut Window, cx: &mut Context<Self>) {
        let is_web = ["https://", "http://", "mailto:"].iter().any(|start| link.starts_with(start));
        if is_web {
            cx.open_url(link);
            return;
        }
        if let Some(anchor) = link.strip_prefix('#') {
            self.go_to_anchor(&percent_decoded(anchor), cx);
            return;
        }
        let file = percent_decoded(link.split('#').next().unwrap_or(link));
        let folder = self.tab().session.read(cx).path().and_then(Path::parent);
        let Some(path) = folder.map(|folder| folder.join(&file)) else {
            self.say("Save this document first to follow links to other files.", cx);
            return;
        };
        if path.is_file() && is_markdown(&path) {
            self.open_paths(&[path], window, cx);
        } else if path.exists() {
            // Starting other programs from a document isn't safe.
            cx.reveal_path(&path);
        } else {
            self.say(format!("There is no file “{file}”."), cx);
        }
    }

    fn go_to_anchor(&mut self, anchor: &str, cx: &mut Context<Self>) {
        let headings = {
            let buffer = &self.tab().session.read(cx).buffer;
            outline(buffer.display().blocks(), buffer.document().text())
        };
        match headings.iter().find(|heading| heading.anchor == anchor) {
            Some(heading) => self.go_to(heading.offset, cx),
            None => self.say(format!("There is no heading “{anchor}”."), cx),
        }
    }

    pub fn go_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        self.main_editor().clone().update(cx, |editor, cx| editor.scroll_to(offset, cx));
    }

    // Facts about the document

    fn document_changed(&mut self, session: &Entity<Session>, cx: &mut Context<Self>) {
        self.update_matches(cx);
        cx.notify();
        let Some(tab) = self.tabs.iter_mut().find(|tab| tab.session == *session) else { return };
        let buffer = &session.read(cx).buffer;
        let revision = Some(buffer.document().revision());
        if tab.revision == revision {
            return;
        }
        tab.revision = revision;
        let session = session.clone();
        tab.counting = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PAUSE).await;
            let (text, blocks) = session.read_with(cx, |session, _| {
                let buffer = &session.buffer;
                (buffer.document().text().clone(), buffer.display().blocks().to_vec())
            });
            let counted = cx.background_executor().spawn(async move {
                Info { outline: outline(&blocks, &text), statistics: Statistics::of(text.as_str()) }
            });
            let info = counted.await;
            // The window may have been closed meanwhile.
            let _ = this.update(cx, |workspace, cx| {
                let tab = workspace.tabs.iter_mut().find(|tab| tab.session == session);
                if let Some(tab) = tab {
                    tab.info = info;
                    cx.notify();
                }
            });
        }));
    }

    // Find and replace

    fn open_find(&mut self, replaces: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.find.is_none() {
            let media = self.store.read(cx).media.clone();
            let query = cx.new(|cx| Field::new("Find", media.clone(), cx));
            let replacement = cx.new(|cx| Field::new("Replace with", media, cx));
            let subscription =
                cx.subscribe_in(&query, window, |workspace, _, _: &FieldChanged, window, cx| {
                    workspace.query_changed(window, cx);
                });
            self.find = Some(FindBar {
                query,
                replacement,
                replaces,
                case_sensitive: false,
                regex: false,
                matches: vec![],
                error: None,
                revision: None,
                _subscription: subscription,
            });
        }
        let selected = {
            let document = self.tab().session.read(cx).buffer.document();
            document.text().slice(document.selection().range()).to_owned()
        };
        let Some(find) = &mut self.find else { return };
        find.replaces |= replaces;
        let query = find.query.clone();
        query.update(cx, |query, cx| {
            if !selected.is_empty() && !selected.contains('\n') {
                query.set_text(&selected, cx);
            }
            query.select_all_text(cx);
        });
        query.focus_handle(cx).focus(window, cx);
        cx.notify();
    }

    fn show_picture(
        &mut self,
        editor: &Entity<Editor>,
        picture: &Picture,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let media = self.store.read(cx).media.clone();
        let viewer = cx.new(|cx| Viewer::new(picture.clone(), media, cx));
        self.cover_text(&viewer, editor.read(cx).focus.clone(), window, cx);
    }

    /// Opens the settings, or closes them if they are open.
    fn toggle_settings(&mut self, _: &OpenSettings, window: &mut Window, cx: &mut Context<Self>) {
        let editor = self.main_editor().read(cx).focus.clone();
        let is_open = |cover: &Cover| cover.view.clone().downcast::<SettingsScreen>().is_ok();
        if self.cover.as_ref().is_some_and(is_open) {
            self.cover = None;
            editor.focus(window, cx);
            cx.notify();
            return;
        }
        let screen = cx.new(|cx| SettingsScreen::new(self.store.clone(), cx));
        self.cover_text(&screen, editor, window, cx);
    }

    /// Shows a view over the text until it's closed or loses the focus. Then
    /// `back` gets the focus.
    fn cover_text<V: Render + Focusable + EventEmitter<CloseCover>>(
        &mut self,
        view: &Entity<V>,
        back: FocusHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let focus = view.focus_handle(cx);
        focus.focus(window, cx);
        let closed =
            cx.subscribe_in(view, window, move |workspace, _, _: &CloseCover, window, cx| {
                back.focus(window, cx);
                workspace.cover = None;
                cx.notify();
            });
        let left = cx.on_focus_out(&focus.clone(), window, move |workspace, _, window, cx| {
            // The focus also goes out when another window becomes active.
            if !focus.is_focused(window) {
                workspace.cover = None;
                cx.notify();
            }
        });
        self.cover = Some(Cover { view: view.clone().into(), _subscriptions: [closed, left] });
        cx.notify();
    }

    fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.find.take().is_none() && !self.shows_menu {
            return;
        }
        self.shows_menu = false;
        for tab in &self.tabs {
            for editor in [&tab.source, &tab.visual, &tab.preview] {
                editor.update(cx, |editor, cx| editor.set_matches(vec![], cx));
            }
        }
        self.main_editor().read(cx).focus.clone().focus(window, cx);
        cx.notify();
    }

    pub fn change_find(
        &mut self,
        change: impl FnOnce(&mut FindBar),
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(find) = &mut self.find {
            change(find);
            self.query_changed(window, cx);
        }
    }

    #[cfg(test)]
    pub fn set_replacement(&mut self, text: &str, cx: &mut Context<Self>) {
        if let Some(find) = &self.find {
            find.replacement.update(cx, |field, cx| field.set_text(text, cx));
        }
    }

    fn query(&self, cx: &App) -> Option<Query> {
        let find = self.find.as_ref()?;
        Some(Query {
            text: find.query.read(cx).text().to_owned(),
            case_sensitive: find.case_sensitive,
            regex: find.regex,
        })
    }

    /// Finds again and shows the first match from the caret on.
    fn query_changed(&mut self, window: &Window, cx: &mut Context<Self>) {
        if let Some(find) = &mut self.find {
            find.revision = None;
        }
        self.update_matches(cx);
        let start = self.tab().session.read(cx).buffer.document().selection().range().start;
        self.show_match(|matches| matches.partition_point(|found| found.start < start), window, cx);
    }

    fn update_matches(&mut self, cx: &mut Context<Self>) {
        let Some(query) = self.query(cx) else { return };
        let document = self.tab().session.read(cx).buffer.document();
        let revision = Some(document.revision());
        let text = document.text().clone();
        let Some(find) = &mut self.find else { return };
        if find.revision == revision {
            return;
        }
        find.revision = revision;
        (find.matches, find.error) = match query.matches(text.as_str()) {
            Ok(matches) => (matches, None),
            Err(_) => (vec![], Some("This expression isn’t complete.".into())),
        };
        let matches = find.matches.clone();
        let tab = self.tab();
        for editor in [&tab.source, &tab.visual, &tab.preview] {
            editor.update(cx, |editor, cx| editor.set_matches(matches.clone(), cx));
        }
        cx.notify();
    }

    /// Selects the match with the chosen number, starting over at the ends.
    fn show_match(
        &mut self,
        choose: impl FnOnce(&[Range<usize>]) -> usize,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some(find) = &self.find else { return };
        if find.matches.is_empty() {
            return;
        }
        let found = find.matches[choose(&find.matches) % find.matches.len()].clone();
        self.main_editor().clone().update(cx, |editor, cx| {
            editor.select(Selection::new(found.start, found.end), window, cx);
        });
    }

    fn find_next(&mut self, _: &FindNext, window: &mut Window, cx: &mut Context<Self>) {
        let selection = self.tab().session.read(cx).buffer.document().selection().range();
        self.show_match(
            |matches| matches.partition_point(|found| found.start <= selection.start),
            window,
            cx,
        );
    }

    fn find_previous(&mut self, _: &FindPrevious, window: &mut Window, cx: &mut Context<Self>) {
        let selection = self.tab().session.read(cx).buffer.document().selection().range();
        self.show_match(
            |matches| {
                let before = matches.partition_point(|found| found.start < selection.start);
                before + matches.len() - 1
            },
            window,
            cx,
        );
    }

    fn next_field(&mut self, _: &NextField, window: &mut Window, cx: &mut Context<Self>) {
        let Some(find) = self.find.as_ref().filter(|find| find.replaces) else { return };
        let query = find.query.focus_handle(cx);
        let other =
            if query.is_focused(window) { find.replacement.focus_handle(cx) } else { query };
        other.focus(window, cx);
    }

    /// Replaces the selected match and goes to the next one.
    pub fn replace_one(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(query), Some(find)) = (self.query(cx), &self.find) else { return };
        let selection = self.tab().session.read(cx).buffer.document().selection().range();
        if find.matches.contains(&selection) {
            let with = find.replacement.read(cx).text().to_owned();
            let text = self.tab().session.read(cx).buffer.document().text().clone();
            if let Ok(with) = query.replacement(text.as_str(), selection.clone(), &with) {
                let caret = Selection::caret(selection.start + with.len());
                self.edit(Transaction::replace(selection, with).select(caret), cx);
                self.query_changed(window, cx);
                return;
            }
        }
        self.find_next(&FindNext, window, cx);
    }

    pub fn replace_all(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let (Some(query), Some(find)) = (self.query(cx), &self.find) else { return };
        let with = find.replacement.read(cx).text().to_owned();
        let text = self.tab().session.read(cx).buffer.document().text().clone();
        // An expression that isn't complete has no matches to replace.
        if let Ok(transaction) = query.replace_all(text.as_str(), &with) {
            let count = transaction.edits().len();
            self.edit(transaction, cx);
            self.say(format!("Replaced {count}."), cx);
        }
    }

    fn edit(&self, transaction: Transaction, cx: &mut App) {
        self.tab().session.update(cx, |session, cx| {
            session.buffer.edit(|document| document.apply(transaction, EditKind::Command));
            cx.notify();
        });
    }

    // View

    fn set_layout(&mut self, action: &SetLayout, window: &mut Window, cx: &mut Context<Self>) {
        let position = self.main_editor().read(cx).position();
        self.layout = action.0;
        self.change_settings(cx, |settings| settings.layout = action.0);
        let tab = self.tab();
        let shown = match self.layout {
            Layout::Split => vec![tab.source.clone(), tab.preview.clone()],
            _ => vec![self.main_editor().clone()],
        };
        for editor in shown {
            editor.update(cx, |editor, cx| editor.set_position(position, window, cx));
        }
        self.activate(self.active, window, cx);
    }

    /// Moves the divider of the split view. The choice is kept once the drag
    /// ends.
    pub fn drag_divider(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let share = (x - self.views.left()) / self.views.size.width.max(px(1.0));
        self.store.update(cx, |store, cx| {
            store.settings.set_split((share.max(0.0) * 1000.0).round() as u32);
            cx.notify();
        });
    }

    pub fn drop_divider(&mut self, cx: &mut Context<Self>) {
        self.is_resizing = false;
        self.change_settings(cx, |_| {});
        cx.notify();
    }

    /// Makes both halves of the split view equal.
    pub fn center_divider(&mut self, cx: &mut Context<Self>) {
        self.change_settings(cx, |settings| settings.set_split(500));
    }

    fn set_text_size(&self, size: u32, cx: &mut Context<Self>) {
        self.change_settings(cx, |settings| settings.set_text_size(size));
        let size = self.settings(cx).text_size as f32;
        for workspace in workspaces(cx) {
            let tabs = if workspace == cx.entity() { &self.tabs } else { &workspace.read(cx).tabs };
            let editors: Vec<_> = tabs
                .iter()
                .flat_map(|tab| [tab.source.clone(), tab.visual.clone(), tab.preview.clone()])
                .collect();
            for editor in editors {
                editor.update(cx, |editor, cx| editor.set_text_size(size, cx));
            }
        }
    }

    fn update_title(&mut self, window: &mut Window, cx: &App) {
        let session = self.tab().session.read(cx);
        let mark = if session.is_dirty() { "• " } else { "" };
        let title = format!("{mark}{} – PlainLeaf", session.title());
        if self.title != title {
            window.set_window_title(&title);
            window.set_window_edited(session.is_dirty());
            window.set_document_path(session.path());
            self.title = title;
        }
    }
}

/// The workspaces of all windows. Windows can't be asked for them, since the
/// one that is running a command is unavailable.
#[derive(Default)]
struct OpenWorkspaces(Vec<WeakEntity<Workspace>>);

impl Global for OpenWorkspaces {}

fn workspaces(cx: &App) -> Vec<Entity<Workspace>> {
    let open = cx.try_global::<OpenWorkspaces>();
    open.map_or_else(Vec::new, |open| open.0.iter().filter_map(WeakEntity::upgrade).collect())
}

/// Asks a question. Resolves to the number of the answer, or `None` if the
/// window is gone.
async fn ask(
    cx: &mut AsyncWindowContext,
    question: &str,
    detail: &str,
    answers: &[&'static str],
) -> Option<usize> {
    let answer = cx.update(|window, cx| {
        window.prompt(PromptLevel::Warning, question, Some(detail), answers, cx)
    });
    answer.ok()?.await.ok()
}

fn explain(error: &FileError) -> String {
    match error {
        FileError::NotUtf8 => "it isn’t UTF-8 text, so saving it could damage it.".into(),
        FileError::ChangedOnDisk => "another program changed the file.".into(),
        FileError::Io(error) => error.to_string(),
    }
}

fn dialog_failed(error: &anyhow::Error) -> String {
    format!("Could not show the file dialog: {error}")
}

fn default_folder() -> PathBuf {
    std::env::home_dir().unwrap_or_else(|| PathBuf::from("."))
}

/// A file name made from the first line of text.
fn suggested_name(text: &str) -> String {
    let line = text.lines().find(|line| !line.trim().is_empty()).unwrap_or_default();
    let is_allowed = |c: &char| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_');
    let name: String = line.chars().filter(is_allowed).take(60).collect();
    let name = name.trim();
    format!("{}.md", if name.is_empty() { "Untitled" } else { name })
}

/// Adds an extension if the name has none.
fn with_extension(path: PathBuf, extension: &str) -> PathBuf {
    if path.extension().is_some() { path } else { path.with_extension(extension) }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.update_title(window, cx);
        self.render_window(window, cx)
            .key_context("Workspace")
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::new_tab))
            .on_action(cx.listener(|_, _: &NewWindow, _, cx| crate::open_window(vec![], cx)))
            .on_action(cx.listener(Self::open_file))
            .on_action(cx.listener(Self::open_folder))
            .on_action(cx.listener(|workspace, action: &OpenRecent, window, cx| {
                workspace.open_paths(std::slice::from_ref(&action.0), window, cx);
            }))
            .on_action(cx.listener(Self::save))
            .on_action(cx.listener(Self::save_as))
            .on_action(cx.listener(Self::export_html))
            .on_action(cx.listener(|workspace, _: &CloseTab, window, cx| {
                workspace.close_tab(workspace.active, window, cx);
            }))
            .on_action(cx.listener(Self::reopen_tab))
            .on_action(cx.listener(|workspace, _: &NextTab, window, cx| {
                workspace.step_tab(1, window, cx);
            }))
            .on_action(cx.listener(|workspace, _: &PreviousTab, window, cx| {
                workspace.step_tab(workspace.tabs.len() - 1, window, cx);
            }))
            .on_action(cx.listener(Self::quit))
            .on_action(cx.listener(|workspace, _: &Find, window, cx| {
                workspace.open_find(false, window, cx);
            }))
            .on_action(cx.listener(|workspace, _: &Replace, window, cx| {
                workspace.open_find(true, window, cx);
            }))
            .on_action(cx.listener(Self::find_next))
            .on_action(cx.listener(Self::find_previous))
            .on_action(cx.listener(Self::next_field))
            .on_action(cx.listener(|workspace, _: &Dismiss, window, cx| {
                workspace.close_find(window, cx);
            }))
            .on_action(cx.listener(Self::set_layout))
            .on_action(cx.listener(|workspace, action: &SetAppearance, _, cx| {
                workspace.change_settings(cx, |settings| settings.appearance = action.0);
            }))
            .on_action(cx.listener(|workspace, _: &ToggleSidebar, window, cx| {
                let folder = workspace.settings(cx).folder.clone();
                let shows = !workspace.settings(cx).show_sidebar;
                workspace.change_settings(cx, |settings| settings.show_sidebar = shows);
                if shows && folder.is_none() {
                    workspace.open_folder(&OpenFolder, window, cx);
                } else {
                    workspace.sidebar.show(folder);
                }
            }))
            .on_action(cx.listener(|workspace, _: &ToggleOutline, _, cx| {
                workspace.change_settings(cx, |settings| {
                    settings.show_outline = !settings.show_outline;
                });
            }))
            .on_action(cx.listener(|workspace, _: &ToggleRemoteImages, _, cx| {
                workspace.change_settings(cx, |settings| {
                    settings.load_remote_images = !settings.load_remote_images;
                });
            }))
            .on_action(cx.listener(|workspace, _: &ToggleLineNumbers, _, cx| {
                workspace.change_settings(cx, |settings| {
                    settings.show_line_numbers = !settings.show_line_numbers;
                });
            }))
            .on_action(cx.listener(Self::toggle_settings))
            .on_action(cx.listener(|workspace, _: &LargerText, _, cx| {
                workspace.set_text_size(workspace.settings(cx).text_size + 1, cx);
            }))
            .on_action(cx.listener(|workspace, _: &SmallerText, _, cx| {
                workspace.set_text_size(workspace.settings(cx).text_size - 1, cx);
            }))
            .on_action(cx.listener(|workspace, _: &NormalText, _, cx| {
                workspace.set_text_size(16, cx);
            }))
            .on_drop(cx.listener(|workspace, paths: &ExternalPaths, window, cx| {
                workspace.open_paths(paths.paths(), window, cx);
            }))
    }
}

#[cfg(test)]
#[path = "workspace_tests.rs"]
mod tests;
