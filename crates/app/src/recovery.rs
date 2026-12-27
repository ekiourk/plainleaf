//! Copies of unsaved work, kept apart from the user's files.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::files::write_atomically;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Draft {
    /// The file being edited, if it has one.
    pub path: Option<PathBuf>,
    pub text: String,
}

/// Stores one draft per document in a folder.
#[derive(Clone, Debug)]
pub struct Recovery {
    folder: PathBuf,
}

impl Recovery {
    pub fn new(folder: impl Into<PathBuf>) -> Self {
        Self { folder: folder.into() }
    }

    pub fn keep(&self, id: u64, draft: &Draft) -> io::Result<()> {
        create_private_folder(&self.folder)?;
        write_atomically(&self.path(id), &serde_json::to_vec(draft)?)
    }

    pub fn discard(&self, id: u64) {
        // A draft that was never kept has no file.
        let _ = fs::remove_file(self.path(id));
    }

    /// Drafts left behind by a crash. Unreadable ones stay on disk.
    pub fn drafts(&self) -> Vec<(u64, Draft)> {
        let Ok(entries) = fs::read_dir(&self.folder) else { return vec![] };
        let mut drafts: Vec<(u64, Draft)> = entries
            .filter_map(|entry| {
                let path = entry.ok()?.path();
                let id = path.file_name()?.to_str()?.strip_suffix(".json")?.parse().ok()?;
                Some((id, serde_json::from_slice(&fs::read(&path).ok()?).ok()?))
            })
            .collect();
        drafts.sort_by_key(|(id, _)| *id);
        drafts
    }

    fn path(&self, id: u64) -> PathBuf {
        self.folder.join(format!("{id}.json"))
    }
}

/// Drafts can hold private text, so only the user may read them.
fn create_private_folder(folder: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(folder)
}
