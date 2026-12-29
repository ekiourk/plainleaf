use std::fs;

use plainleaf_app::settings::{Appearance, Settings};
use tempfile::TempDir;

#[test]
fn settings_survive_a_restart() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("deep/settings.json");
    let shortcuts = [("save".to_owned(), "f5".to_owned())].into();
    let appearance = Appearance::Dark;
    let settings = Settings { appearance, text_size: 18, shortcuts, ..Settings::default() };
    settings.save(&path).unwrap();
    assert_eq!(Settings::load(&path), settings);
}

#[test]
fn missing_settings_use_the_defaults() {
    let dir = TempDir::new().unwrap();
    assert_eq!(Settings::load(&dir.path().join("no.json")), Settings::default());
}

#[test]
fn unknown_and_missing_fields_are_accepted() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("settings.json");
    fs::write(&path, r#"{"text_size": 20, "from_the_future": true}"#).unwrap();
    assert_eq!(Settings::load(&path), Settings { text_size: 20, ..Settings::default() });
}

#[test]
fn a_damaged_file_is_set_aside() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("settings.json");
    fs::write(&path, "{oops").unwrap();
    assert_eq!(Settings::load(&path), Settings::default());
    assert_eq!(fs::read_to_string(dir.path().join("settings.json.bad")).unwrap(), "{oops");
}

#[test]
fn text_size_stays_readable() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("settings.json");
    fs::write(&path, r#"{"text_size": 4000}"#).unwrap();
    assert_eq!(Settings::load(&path).text_size, 40);
}

#[test]
fn recent_files_are_unique_newest_first_and_limited() {
    let mut settings = Settings::default();
    for index in 0..12 {
        settings.remember_file(format!("/{index}.md").as_ref());
    }
    settings.remember_file("/5.md".as_ref());
    assert_eq!(settings.recent_files.len(), 10);
    assert_eq!(settings.recent_files[0].to_str(), Some("/5.md"));
    assert_eq!(settings.recent_files[1].to_str(), Some("/11.md"));
}
