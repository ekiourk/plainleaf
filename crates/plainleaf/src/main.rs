//! Starts PlainLeaf. This is the one place where its parts are chosen.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::{env, path::PathBuf, sync::Arc};

use plainleaf_app::{
    instance::{Claim, claim},
    parts::Parts,
};
use plainleaf_gpui::{Folders, Launch};
use plainleaf_markdown::MarkdownParser;
use plainleaf_render::{Figures, HtmlExporter, SyntectHighlighter};

fn main() {
    let parts = Parts {
        parser: Arc::new(|| Box::new(MarkdownParser::default())),
        highlighter: Arc::new(SyntectHighlighter),
        figures: Arc::new(Figures),
        exporter: Arc::new(HtmlExporter),
    };
    let paths: Vec<PathBuf> = env::args_os()
        .skip(1)
        .map(PathBuf::from)
        .map(|path| std::path::absolute(&path).unwrap_or(path))
        .collect();
    let folders = folders();
    if let Claim::First(requests) = claim(&folders.state, &paths) {
        plainleaf_gpui::run(parts, Launch { folders, paths, requests });
    }
}

/// The app's folders, where each system expects them.
fn folders() -> Folders {
    let dirs = directories::ProjectDirs::from("", "", "PlainLeaf");
    match dirs {
        Some(dirs) => Folders {
            config: dirs.config_dir().to_owned(),
            state: dirs.state_dir().unwrap_or(dirs.data_local_dir()).to_owned(),
        },
        None => {
            let folder = env::temp_dir().join("plainleaf");
            Folders { config: folder.clone(), state: folder }
        }
    }
}
