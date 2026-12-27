//! Copies of unsaved work, kept apart from the user's files.

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::mpsc::{self, Sender},
    thread::{self, JoinHandle},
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

/// Writes drafts on its own thread, in the order they were given.
pub struct DraftKeeper {
    jobs: Sender<(u64, Option<Draft>)>,
    thread: JoinHandle<()>,
}

impl DraftKeeper {
    pub fn new(recovery: Recovery) -> Self {
        let (jobs, queue) = mpsc::channel::<(u64, Option<Draft>)>();
        let thread = thread::spawn(move || {
            for (id, draft) in queue {
                match draft {
                    Some(draft) => {
                        if let Err(error) = recovery.keep(id, &draft) {
                            eprintln!("plainleaf: could not keep a recovery copy: {error}");
                        }
                    }
                    None => recovery.discard(id),
                }
            }
        });
        Self { jobs, thread }
    }

    pub fn keep(&self, id: u64, draft: Draft) {
        self.send(id, Some(draft));
    }

    pub fn discard(&self, id: u64) {
        self.send(id, None);
    }

    /// Waits until everything is written.
    pub fn finish(self) {
        drop(self.jobs);
        // A panic in the thread was already printed there.
        let _ = self.thread.join();
    }

    fn send(&self, id: u64, draft: Option<Draft>) {
        if self.jobs.send((id, draft)).is_err() {
            eprintln!("plainleaf: recovery copies have stopped");
        }
    }
}
