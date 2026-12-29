//! State that all windows share: documents, settings and prepared media.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use futures::{StreamExt, channel::mpsc};
use gpui::{App, AppContext, Context, Entity, Global, WeakEntity, WindowAppearance};
use plainleaf_app::{
    background::Notify,
    buffer::ParserFactory,
    files::FileError,
    parts::Parts,
    recovery::{Draft, DraftKeeper, Recovery},
    session::{Closed, Session},
    settings::{Appearance, Settings},
    theme,
};

use crate::{
    keys,
    media::Media,
    menus,
    shortcuts::{Chosen, Shortcuts},
};

/// How often unsaved work is copied.
const KEEP_DRAFTS: Duration = Duration::from_secs(1);

/// Where the app keeps its own files.
#[derive(Clone, Debug)]
pub struct Folders {
    pub config: PathBuf,
    pub state: PathBuf,
}

impl Folders {
    fn settings(&self) -> PathBuf {
        self.config.join("settings.json")
    }

    fn drafts(&self) -> PathBuf {
        self.state.join("drafts")
    }
}

pub struct Store {
    pub parts: Parts,
    pub media: Entity<Media>,
    pub settings: Settings,
    pub shortcuts: Rc<Shortcuts>,
    folders: Folders,
    sessions: Vec<WeakEntity<Session>>,
    drafts: Vec<(u64, Draft)>,
    keeper: Option<DraftKeeper>,
    kept: HashSet<u64>,
    next_id: u64,
}

struct Shared(Entity<Store>);

impl Global for Shared {}

impl Store {
    /// Creates the store and makes it available to all windows.
    pub fn install(parts: Parts, folders: Folders, cx: &mut App) {
        let settings = Settings::load(&folders.settings());
        let recovery = Recovery::new(folders.drafts());
        let drafts = recovery.drafts();
        let next_id = drafts.iter().map(|(id, _)| id + 1).max().unwrap_or(1);
        let palette = palette(settings.appearance, cx.window_appearance());
        let media = cx.new(|cx| {
            let this = cx.weak_entity();
            let notify = notifier(cx, move |cx| {
                // Without an app left there is nothing to update.
                let _ = this.update(cx, |_, cx| cx.notify());
            });
            let mut media = Media::new(parts.clone(), cx.svg_renderer(), palette, notify);
            media.load_remote_images = settings.load_remote_images;
            media.show_line_numbers = settings.show_line_numbers;
            media
        });
        let shortcuts = Rc::new(Shortcuts::new(&settings.shortcuts, cx));
        let store = cx.new(|cx: &mut Context<Self>| {
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(KEEP_DRAFTS).await;
                    if this.update(cx, |store, cx| store.keep_drafts(cx)).is_err() {
                        return;
                    }
                }
            })
            .detach();
            Self {
                parts,
                media,
                settings,
                shortcuts,
                folders,
                sessions: vec![],
                kept: drafts.iter().map(|(id, _)| *id).collect(),
                drafts,
                keeper: Some(DraftKeeper::new(recovery)),
                next_id,
            }
        });
        cx.set_global(Shared(store));
    }

    pub fn global(cx: &App) -> Entity<Self> {
        cx.global::<Shared>().0.clone()
    }

    pub fn blank(&mut self, cx: &mut Context<Self>) -> Entity<Session> {
        let id = self.new_id();
        let parser = self.parts.parser.clone();
        self.add(cx, |notify| Session::blank(id, parser, notify))
    }

    /// Opens a file, or finds the document that already has it.
    pub fn open(
        &mut self,
        path: &Path,
        cx: &mut Context<Self>,
    ) -> Result<Entity<Session>, FileError> {
        if let Some(session) = self.find(path, cx) {
            return Ok(session);
        }
        let session =
            self.try_add(cx, |id, parser, notify| Session::open(id, path, parser, notify))?;
        self.remember(path, cx);
        Ok(session)
    }

    /// Brings back a closed document. If its file is open again, unsaved work
    /// becomes an untitled document.
    pub fn reopen(
        &mut self,
        closed: Closed,
        cx: &mut Context<Self>,
    ) -> Result<Entity<Session>, FileError> {
        let open = closed.path().and_then(|path| self.find(path, cx));
        let closed = match open {
            Some(session) if !closed.has_unsaved_work() => return Ok(session),
            Some(_) => closed.without_file(),
            None => closed,
        };
        self.try_add(cx, |id, parser, notify| Session::reopen(id, closed, parser, notify))
    }

    /// The open document that belongs to a file.
    fn find(&mut self, path: &Path, cx: &App) -> Option<Entity<Session>> {
        let wanted = path.canonicalize();
        let same = |open: &Path| match &wanted {
            Ok(wanted) => open.canonicalize().is_ok_and(|open| open == *wanted),
            Err(_) => open == path,
        };
        self.sessions(cx).into_iter().find(|s| s.read(cx).path().is_some_and(same))
    }

    /// Reopens the unsaved work of a run that ended unexpectedly.
    pub fn restore(&mut self, cx: &mut Context<Self>) -> Vec<Entity<Session>> {
        let parser = self.parts.parser.clone();
        std::mem::take(&mut self.drafts)
            .into_iter()
            .map(|(id, draft)| {
                self.add(cx, |notify| Session::restore(id, draft, parser.clone(), notify))
            })
            .collect()
    }

    pub fn sessions(&mut self, _: &App) -> Vec<Entity<Session>> {
        self.sessions.retain(|session| session.upgrade().is_some());
        self.sessions.iter().filter_map(WeakEntity::upgrade).collect()
    }

    pub fn remember(&mut self, path: &Path, cx: &mut Context<Self>) {
        let path = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
        self.change_settings(cx, |settings| settings.remember_file(&path));
    }

    pub fn change_settings(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Settings)) {
        change(&mut self.settings);
        if let Err(error) = self.settings.save(&self.folders.settings()) {
            eprintln!("plainleaf: could not save the settings: {error}");
        }
        self.apply_look(cx);
        cx.notify();
    }

    pub fn change_shortcuts(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Chosen)) {
        self.change_settings(cx, |settings| change(&mut settings.shortcuts));
        self.shortcuts = Rc::new(Shortcuts::new(&self.settings.shortcuts, cx));
        keys::bind(&self.shortcuts, cx);
        // The menu bar shows the shortcuts too.
        menus::install(cx);
    }

    /// Updates colors and images after a setting or the system theme changed.
    pub fn apply_look(&mut self, cx: &mut Context<Self>) {
        let palette = palette(self.settings.appearance, cx.window_appearance());
        let Settings { load_remote_images, show_line_numbers, .. } = self.settings;
        self.media.update(cx, |media, cx| {
            if media.palette != palette
                || media.load_remote_images != load_remote_images
                || media.show_line_numbers != show_line_numbers
            {
                media.palette = palette;
                media.load_remote_images = load_remote_images;
                media.show_line_numbers = show_line_numbers;
                media.look += 1;
                cx.notify();
            }
        });
    }

    /// Copies unsaved work and removes copies that are no longer needed.
    pub fn keep_drafts(&mut self, cx: &mut Context<Self>) {
        for session in self.sessions(cx) {
            let (id, is_dirty, draft) = session.update(cx, |session, _| {
                (session.id(), session.is_dirty(), session.draft_to_keep())
            });
            let Some(keeper) = &self.keeper else { return };
            if let Some(draft) = draft {
                keeper.keep(id, draft);
                self.kept.insert(id);
            } else if !is_dirty && self.kept.remove(&id) {
                keeper.discard(id);
            }
        }
    }

    /// Removes the copy of work the user gave up or saved.
    pub fn discard_draft(&mut self, id: u64) {
        if self.kept.remove(&id)
            && let Some(keeper) = &self.keeper
        {
            keeper.discard(id);
        }
    }

    /// Waits until all copies are written. None are made afterwards.
    pub fn finish_drafts(&mut self) {
        if let Some(keeper) = self.keeper.take() {
            keeper.finish();
        }
    }

    fn new_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id - 1
    }

    /// Adds a document if it can be created.
    fn try_add(
        &mut self,
        cx: &mut Context<Self>,
        create: impl FnOnce(u64, ParserFactory, Notify) -> Result<Session, FileError>,
    ) -> Result<Entity<Session>, FileError> {
        let id = self.new_id();
        // The notifier needs the entity, which can't exist before this works.
        let mut session = create(id, self.parts.parser.clone(), Arc::new(|| {}))?;
        Ok(self.add(cx, |notify| {
            session.buffer.set_notify(notify);
            session
        }))
    }

    fn add(
        &mut self,
        cx: &mut Context<Self>,
        create: impl FnOnce(Notify) -> Session,
    ) -> Entity<Session> {
        let session = cx.new(|cx: &mut Context<Session>| {
            let this = cx.weak_entity();
            create(notifier(cx, move |cx| {
                // A closed document needs no more updates.
                let _ = this.update(cx, |session, cx| {
                    if session.buffer.sync() {
                        cx.notify();
                    }
                });
            }))
        });
        self.sessions.push(session.downgrade());
        session
    }
}

fn palette(appearance: Appearance, system: WindowAppearance) -> plainleaf_core::Palette {
    let system_is_dark = matches!(system, WindowAppearance::Dark | WindowAppearance::VibrantDark);
    match appearance {
        Appearance::Light => theme::light(),
        Appearance::Dark => theme::dark(),
        Appearance::System if system_is_dark => theme::dark(),
        Appearance::System => theme::light(),
    }
}

/// Lets background threads run `react` on the main thread.
fn notifier(cx: &App, mut react: impl FnMut(&mut App) + 'static) -> Notify {
    let (sender, mut receiver) = mpsc::unbounded::<()>();
    cx.spawn(async move |cx| {
        while receiver.next().await.is_some() {
            // One reaction covers everything that was announced so far.
            while receiver.try_recv().is_ok() {}
            cx.update(&mut react);
        }
    })
    .detach();
    Arc::new(move || {
        // The receiver is gone once the app quits.
        let _ = sender.unbounded_send(());
    })
}
