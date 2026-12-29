use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::files::write_atomically;

const RECENT_FILES: usize = 10;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

/// How the document is shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Layout {
    Source,
    Split,
    Preview,
    #[default]
    Visual,
}

/// Choices kept between launches.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub appearance: Appearance,
    pub layout: Layout,
    pub text_size: u32,
    pub load_remote_images: bool,
    /// Whether Source shows line numbers.
    pub show_line_numbers: bool,
    pub show_sidebar: bool,
    pub show_outline: bool,
    /// The source's share of the split view, in thousandths.
    pub split: u32,
    pub folder: Option<PathBuf>,
    pub recent_files: Vec<PathBuf>,
    /// Shortcuts the user changed, by command. An empty one is turned off.
    pub shortcuts: BTreeMap<String, String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            appearance: Appearance::default(),
            layout: Layout::default(),
            text_size: 16,
            load_remote_images: false,
            show_line_numbers: true,
            show_sidebar: false,
            show_outline: true,
            split: 500,
            folder: None,
            recent_files: vec![],
            shortcuts: BTreeMap::new(),
        }
    }
}

impl Settings {
    /// Reads the settings. A damaged file is set aside and defaults are used.
    pub fn load(path: &Path) -> Self {
        let Ok(bytes) = fs::read(path) else { return Self::default() };
        let mut settings: Self = serde_json::from_slice(&bytes).unwrap_or_else(|_| {
            let mut aside = path.as_os_str().to_owned();
            aside.push(".bad");
            // If this fails too, the next save simply replaces the file.
            let _ = fs::rename(path, aside);
            Self::default()
        });
        settings.set_text_size(settings.text_size);
        settings.set_split(settings.split);
        settings
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        write_atomically(path, &serde_json::to_vec_pretty(self)?)
    }

    pub fn set_text_size(&mut self, size: u32) {
        self.text_size = size.clamp(10, 40);
    }

    /// Leaves room for both views.
    pub fn set_split(&mut self, split: u32) {
        self.split = split.clamp(200, 800);
    }

    pub fn remember_file(&mut self, path: &Path) {
        self.recent_files.retain(|recent| recent != path);
        self.recent_files.insert(0, path.to_owned());
        self.recent_files.truncate(RECENT_FILES);
    }
}
