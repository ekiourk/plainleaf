use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use plainleaf_app::files::list_folder;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub name: String,
    pub path: PathBuf,
    pub depth: usize,
    pub is_folder: bool,
    pub is_open: bool,
}

/// The Markdown files of a folder, as a tree.
#[derive(Default)]
pub struct Sidebar {
    root: Option<PathBuf>,
    open: HashSet<PathBuf>,
    rows: Vec<Row>,
}

impl Sidebar {
    pub fn root(&self) -> Option<&Path> {
        self.root.as_deref()
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    pub fn show(&mut self, root: Option<PathBuf>) {
        if self.root != root {
            self.root = root;
            self.open.clear();
        }
        self.refresh();
    }

    /// Opens or closes a folder.
    pub fn toggle(&mut self, folder: &Path) {
        if !self.open.remove(folder) {
            self.open.insert(folder.to_owned());
        }
        self.refresh();
    }

    /// Reads the open folders again.
    pub fn refresh(&mut self) {
        let mut rows = vec![];
        if let Some(root) = &self.root {
            self.collect(root, 0, &mut rows);
        }
        self.rows = rows;
    }

    fn collect(&self, folder: &Path, depth: usize, rows: &mut Vec<Row>) {
        // A folder that can't be read is shown empty.
        for entry in list_folder(folder).unwrap_or_default() {
            let is_open = entry.is_folder && self.open.contains(&entry.path);
            let path = entry.path.clone();
            rows.push(Row {
                name: entry.name,
                path: entry.path,
                depth,
                is_folder: entry.is_folder,
                is_open,
            });
            if is_open {
                self.collect(&path, depth + 1, rows);
            }
        }
    }
}
