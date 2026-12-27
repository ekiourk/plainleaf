//! The native window, built with GPUI.

mod assets;
mod block_layout;
mod carry;
mod chrome;
mod colors;
mod dialog;
mod editor;
mod field;
mod frame;
mod keys;
mod media;
mod menus;
mod sidebar;
mod slash;
mod store;
mod workspace;
mod wrap;

use std::{path::PathBuf, sync::mpsc::Receiver, thread};

use futures::{StreamExt, channel::mpsc};
use gpui::{
    App, AppContext, Bounds, Entity, TitlebarOptions, WindowBounds, WindowOptions, px, size,
};
use plainleaf_app::{parts::Parts, session::Session};

pub use store::Folders;
use store::Store;
use workspace::Workspace;

/// What to open, and where files from later launches arrive.
pub struct Launch {
    pub folders: Folders,
    pub paths: Vec<PathBuf>,
    pub requests: Receiver<Vec<PathBuf>>,
}

/// Runs the app until it quits.
pub fn run(parts: Parts, launch: Launch) {
    let Launch { folders, paths, requests } = launch;
    let app = gpui_platform::application().with_assets(assets::Assets);
    let (sender, mut opened) = mpsc::unbounded::<Vec<PathBuf>>();
    let from_system = sender.clone();
    app.on_open_urls(move |urls| {
        let paths = urls.iter().filter_map(|url| url.strip_prefix("file://"));
        let paths = paths.map(|path| media::percent_decoded(path).into()).collect();
        // The receiver only goes away when the app quits.
        let _ = from_system.unbounded_send(paths);
    });
    app.on_reopen(|cx| {
        if cx.windows().is_empty() {
            open_window(vec![], cx);
        }
    });
    app.run(move |cx| {
        if let Err(error) = assets::load_fonts(cx) {
            eprintln!("plainleaf: could not load the fonts: {error}");
        }
        Store::install(parts, folders, cx);
        keys::bind(cx);
        menus::install(cx);
        dialog::install(cx);
        cx.on_app_quit(|cx| {
            Store::global(cx).update(cx, |store, cx| {
                store.keep_drafts(cx);
                store.finish_drafts();
            });
            async {}
        })
        .detach();

        thread::spawn(move || {
            while let Ok(paths) = requests.recv() {
                if sender.unbounded_send(paths).is_err() {
                    return;
                }
            }
        });
        cx.spawn(async move |cx| {
            while let Some(paths) = opened.next().await {
                cx.update(|cx| receive(paths, cx));
            }
        })
        .detach();

        let restored = Store::global(cx).update(cx, Store::restore);
        open_window_with(paths, restored, cx);
        cx.activate(true);
    });
}

pub(crate) fn open_window(paths: Vec<PathBuf>, cx: &mut App) {
    open_window_with(paths, vec![], cx);
}

/// Opens a window that also shows work restored from the last run.
fn open_window_with(paths: Vec<PathBuf>, restored: Vec<Entity<Session>>, cx: &mut App) {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(1100.0), px(760.0)),
            cx,
        ))),
        window_min_size: Some(size(px(600.0), px(320.0))),
        titlebar: Some(TitlebarOptions { title: Some("PlainLeaf".into()), ..Default::default() }),
        app_id: Some("plainleaf".into()),
        ..Default::default()
    };
    let opened = cx.open_window(options, move |window, cx| {
        cx.new(|cx| {
            let mut workspace = Workspace::new(window, cx);
            workspace.open_paths(&paths, window, cx);
            workspace.restore(restored, window, cx);
            workspace
        })
    });
    cx.spawn(async move |cx| {
        if let Err(error) = opened.await {
            eprintln!("plainleaf: could not open a window: {error}");
            cx.update(|cx| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            });
        }
    })
    .detach();
}

/// Opens files from another launch in the window used last.
fn receive(paths: Vec<PathBuf>, cx: &mut App) {
    let active = cx.active_window().or_else(|| cx.windows().into_iter().next());
    let Some(window) = active.and_then(|window| window.downcast::<Workspace>()) else {
        open_window(paths, cx);
        return;
    };
    let shown = window.update(cx, |workspace, window, cx| {
        workspace.open_paths(&paths, window, cx);
        window.activate_window();
    });
    if let Err(error) = shown {
        eprintln!("plainleaf: could not show the window: {error}");
    }
}
