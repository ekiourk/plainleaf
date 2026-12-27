//! Reading and writing documents without losing anything.

use std::{
    fmt, fs,
    hash::{DefaultHasher, Hash, Hasher},
    io::{self, Write},
    path::{Path, PathBuf},
};

use tempfile::NamedTempFile;

const BYTE_ORDER_MARK: &str = "\u{FEFF}";
const EXTENSIONS: [&str; 4] = ["md", "markdown", "mdown", "mkd"];

#[derive(Debug)]
pub enum FileError {
    NotUtf8,
    /// Someone else wrote the file since it was opened or saved here.
    ChangedOnDisk,
    Io(io::Error),
}

impl fmt::Display for FileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotUtf8 => f.write_str("This file isn’t UTF-8 text, so PlainLeaf can’t open it."),
            Self::ChangedOnDisk => f.write_str("The file was changed by another program."),
            Self::Io(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for FileError {}

impl From<io::Error> for FileError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// A file on disk, as it was when last opened or saved.
#[derive(Clone, Debug)]
pub struct File {
    path: PathBuf,
    has_mark: bool,
    contents: u64,
}

impl File {
    pub fn open(path: &Path) -> Result<(String, Self), FileError> {
        let path = std::path::absolute(path)?;
        let bytes = fs::read(&path)?;
        let contents = fingerprint(&bytes);
        let text = String::from_utf8(bytes).map_err(|_| FileError::NotUtf8)?;
        let (text, has_mark) = match text.strip_prefix(BYTE_ORDER_MARK) {
            Some(rest) => (rest.to_owned(), true),
            None => (text, false),
        };
        Ok((text, Self { path, has_mark, contents }))
    }

    /// Writes a new file, replacing any that exists.
    pub fn create(path: &Path, text: &str) -> Result<Self, FileError> {
        let mut file = Self { path: std::path::absolute(path)?, has_mark: false, contents: 0 };
        file.overwrite(text)?;
        Ok(file)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Whether the file on disk differs from the last known contents.
    pub fn has_changed(&self) -> bool {
        fs::read(&self.path).is_ok_and(|bytes| fingerprint(&bytes) != self.contents)
    }

    /// Writes `text` unless another program changed the file.
    pub fn save(&mut self, text: &str) -> Result<(), FileError> {
        match fs::read(&self.path) {
            Ok(bytes) if fingerprint(&bytes) != self.contents => Err(FileError::ChangedOnDisk),
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error.into()),
            _ => self.overwrite(text),
        }
    }

    pub fn overwrite(&mut self, text: &str) -> Result<(), FileError> {
        let mark = if self.has_mark { BYTE_ORDER_MARK } else { "" };
        let bytes = [mark.as_bytes(), text.as_bytes()].concat();
        write_atomically(&self.path, &bytes)?;
        self.contents = fingerprint(&bytes);
        Ok(())
    }
}

/// Replaces a file in one step, so a crash leaves the old or the new version.
pub(crate) fn write_atomically(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let path = fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let folder = path.parent().unwrap_or(Path::new("."));
    let mut builder = tempfile::Builder::new();
    builder.prefix(".plainleaf-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        // The user's umask still applies.
        builder.permissions(fs::Permissions::from_mode(0o666));
    }
    let mut file: NamedTempFile = builder.tempfile_in(folder)?;
    file.write_all(bytes)?;
    if let Ok(metadata) = fs::metadata(&path) {
        file.as_file().set_permissions(metadata.permissions())?;
    }
    file.as_file().sync_all()?;
    file.persist(&path)?;
    Ok(())
}

fn fingerprint(bytes: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    pub is_folder: bool,
}

/// The visible subfolders and Markdown files in a folder, folders first.
pub fn list_folder(folder: &Path) -> io::Result<Vec<Entry>> {
    let mut entries: Vec<_> = fs::read_dir(folder)?
        .filter_map(Result::ok)
        .map(|entry| Entry {
            name: entry.file_name().to_string_lossy().into_owned(),
            is_folder: entry.path().is_dir(),
            path: entry.path(),
        })
        .filter(|entry| !entry.name.starts_with('.'))
        .filter(|entry| entry.is_folder || is_markdown(&entry.path))
        .collect();
    entries.sort_by_key(|entry| (!entry.is_folder, entry.name.to_lowercase()));
    Ok(entries)
}

pub fn is_markdown(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| EXTENSIONS.contains(&extension.to_ascii_lowercase().as_str()))
}
