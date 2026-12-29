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
mod languages;
mod media;
mod menus;
mod settings_screen;
mod shortcuts;
mod sidebar;
mod slash;
mod store;
mod viewer;
mod workspace;
mod wrap;

use std::{path::PathBuf, sync::mpsc::Receiver, thread};

use futures::{StreamExt, channel::mpsc};
use gpui::{
    App, AppContext, Bounds, Entity, Pixels, Size, TitlebarOptions, WindowBounds, WindowOptions,
    px, size,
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
        keys::bind(&Store::global(cx).read(cx).shortcuts.clone(), cx);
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

/// The size of a new window. A small screen keeps room for the frame that the
/// system adds around it.
fn first_size(screen: Option<Size<Pixels>>) -> Size<Pixels> {
    let usual = size(px(1100.0), px(760.0));
    let frame = size(px(80.0), px(80.0));
    screen.map_or(usual, |screen| usual.min(&(screen - frame)))
}

/// Opens a window that also shows work restored from the last run.
fn open_window_with(paths: Vec<PathBuf>, restored: Vec<Entity<Session>>, cx: &mut App) {
    let screen = cx.primary_display().map(|display| display.visible_bounds().size);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, first_size(screen), cx))),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_window_leaves_room_for_its_frame_on_a_small_screen() {
        // 1024 x 768 without the Windows taskbar.
        let small = size(px(1024.0), px(720.0));
        assert_eq!(first_size(Some(small)), size(px(944.0), px(640.0)));
    }

    #[test]
    fn a_new_window_has_its_usual_size_on_a_large_screen() {
        let large = size(px(2560.0), px(1440.0));
        assert_eq!(first_size(Some(large)), size(px(1100.0), px(760.0)));
    }
}
