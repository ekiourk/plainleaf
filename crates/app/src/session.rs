//! One open document and the file it belongs to.

use std::path::Path;

use plainleaf_core::{EditKind, Selection, Transaction};

use crate::{
    background::Notify,
    buffer::{Buffer, ParserFactory},
    files::{File, FileError},
    recovery::Draft,
};

/// What is needed to bring a closed document back.
#[derive(Clone, Debug)]
pub struct Closed {
    file: Option<File>,
    unsaved: Option<String>,
    caret: usize,
}

impl Closed {
    pub fn path(&self) -> Option<&Path> {
        self.file.as_ref().map(File::path)
    }

    pub fn has_unsaved_work(&self) -> bool {
        self.unsaved.is_some()
    }

    /// Leaves only the unsaved text, as an untitled document.
    pub fn without_file(self) -> Self {
        Self { file: None, ..self }
    }
}

pub struct Session {
    pub buffer: Buffer,
    id: u64,
    file: Option<File>,
    kept_revision: Option<u64>,
}

impl Session {
    pub fn blank(id: u64, new_parser: ParserFactory, notify: Notify) -> Self {
        Self { buffer: Buffer::new("", new_parser, notify), id, file: None, kept_revision: None }
    }

    pub fn open(
        id: u64,
        path: &Path,
        new_parser: ParserFactory,
        notify: Notify,
    ) -> Result<Self, FileError> {
        let (text, file) = File::open(path)?;
        let buffer = Buffer::new(&text, new_parser, notify);
        Ok(Self { buffer, id, file: Some(file), kept_revision: None })
    }

    /// Reopens work left behind by a crash. A draft whose file can't be read
    /// becomes an untitled document.
    pub fn restore(id: u64, draft: Draft, new_parser: ParserFactory, notify: Notify) -> Self {
        let mut buffer = Buffer::new(&draft.text, new_parser, notify);
        buffer.edit(|document| document.mark_unsaved());
        let file = draft.path.and_then(|path| Some(File::open(&path).ok()?.1));
        Self { buffer, id, file, kept_revision: None }
    }

    /// What to keep when this document closes. `None` if it's empty.
    pub fn closed(&self) -> Option<Closed> {
        let document = self.buffer.document();
        (!self.is_unused()).then(|| Closed {
            file: self.file.clone(),
            unsaved: self.is_dirty().then(|| document.text().as_str().to_owned()),
            caret: document.selection().head,
        })
    }

    /// Brings a closed document back. Without unsaved work, its file is read
    /// again.
    pub fn reopen(
        id: u64,
        closed: Closed,
        new_parser: ParserFactory,
        notify: Notify,
    ) -> Result<Self, FileError> {
        let Closed { file, unsaved, caret } = closed;
        let mut session = match (unsaved, file) {
            (Some(text), file) => {
                let mut buffer = Buffer::new(&text, new_parser, notify);
                buffer.edit(|document| document.mark_unsaved());
                Self { buffer, id, file, kept_revision: None }
            }
            (None, Some(file)) => Self::open(id, file.path(), new_parser, notify)?,
            (None, None) => Self::blank(id, new_parser, notify),
        };
        session.buffer.edit(|document| {
            let caret = document.text().as_str().floor_char_boundary(caret);
            document.select(Selection::caret(caret));
        });
        Ok(session)
    }

    /// Identifies the session's draft.
    pub fn id(&self) -> u64 {
        self.id
    }

    pub fn path(&self) -> Option<&Path> {
        self.file.as_ref().map(File::path)
    }

    pub fn title(&self) -> String {
        self.path()
            .and_then(Path::file_name)
            .map_or_else(|| "Untitled".into(), |name| name.to_string_lossy().into_owned())
    }

    pub fn is_dirty(&self) -> bool {
        self.buffer.document().is_dirty()
    }

    /// Whether nothing would be lost by replacing this document.
    pub fn is_unused(&self) -> bool {
        self.file.is_none() && !self.is_dirty() && self.buffer.document().text().is_empty()
    }

    pub fn has_changed_on_disk(&self) -> bool {
        self.file.as_ref().is_some_and(File::has_changed)
    }

    /// Writes the file. Does nothing for a document without one.
    pub fn save(&mut self) -> Result<(), FileError> {
        self.write(File::save)
    }

    /// Writes the file even if another program changed it.
    pub fn overwrite(&mut self) -> Result<(), FileError> {
        self.write(File::overwrite)
    }

    pub fn save_as(&mut self, path: &Path) -> Result<(), FileError> {
        self.file = Some(File::create(path, self.buffer.document().text().as_str())?);
        self.buffer.edit(|document| document.mark_saved());
        Ok(())
    }

    /// Replaces the text with the version on disk, as one undo step.
    pub fn reload(&mut self) -> Result<(), FileError> {
        let Some(file) = &self.file else { return Ok(()) };
        let (text, file) = File::open(file.path())?;
        self.file = Some(file);
        self.buffer.edit(|document| {
            let caret = Selection::caret(document.selection().head.min(text.len()));
            let all = 0..document.text().len();
            document.apply(Transaction::replace(all, text), EditKind::Command);
            document.select(caret);
            document.mark_saved();
        });
        Ok(())
    }

    /// The unsaved text, if it changed since the last call.
    pub fn draft_to_keep(&mut self) -> Option<Draft> {
        let document = self.buffer.document();
        let revision = Some(document.revision());
        if !document.is_dirty() || self.kept_revision == revision {
            return None;
        }
        self.kept_revision = revision;
        Some(Draft {
            path: self.path().map(Path::to_owned),
            text: self.buffer.document().text().as_str().to_owned(),
        })
    }

    fn write(
        &mut self,
        write: impl FnOnce(&mut File, &str) -> Result<(), FileError>,
    ) -> Result<(), FileError> {
        let Some(file) = &mut self.file else { return Ok(()) };
        write(file, self.buffer.document().text().as_str())?;
        self.buffer.edit(|document| document.mark_saved());
        Ok(())
    }
}
