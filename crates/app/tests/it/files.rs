use std::fs;

use plainleaf_app::files::{self, File, FileError};
use tempfile::TempDir;

struct Disk(TempDir);

impl Disk {
    fn new() -> Self {
        Self(TempDir::new().unwrap())
    }

    fn write(&self, name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let path = self.0.path().join(name);
        fs::write(&path, bytes).unwrap();
        path
    }
}

#[test]
fn saving_unchanged_text_keeps_every_byte() {
    let disk = Disk::new();
    let original = b"\xEF\xBB\xBFa  \r\n\tb\n\n\n";
    let path = disk.write("a.md", original);
    let (text, mut file) = File::open(&path).unwrap();
    file.save(&text).unwrap();
    assert_eq!(fs::read(&path).unwrap(), original);
}

#[test]
fn a_byte_order_mark_is_not_part_of_the_text() {
    let disk = Disk::new();
    let path = disk.write("a.md", b"\xEF\xBB\xBF# a");
    assert_eq!(File::open(&path).unwrap().0, "# a");
}

#[test]
fn text_that_is_not_utf8_is_refused() {
    let disk = Disk::new();
    let path = disk.write("a.md", b"caf\xE9");
    assert!(matches!(File::open(&path), Err(FileError::NotUtf8)));
}

#[test]
fn a_missing_file_reports_the_system_error() {
    let disk = Disk::new();
    assert!(matches!(File::open(&disk.0.path().join("no.md")), Err(FileError::Io(_))));
}

#[test]
fn saving_over_a_file_changed_elsewhere_is_refused() {
    let disk = Disk::new();
    let path = disk.write("a.md", b"one");
    let (_, mut file) = File::open(&path).unwrap();
    fs::write(&path, "theirs").unwrap();
    assert!(matches!(file.save("mine"), Err(FileError::ChangedOnDisk)));
    assert_eq!(fs::read_to_string(&path).unwrap(), "theirs");
}

#[test]
fn overwriting_a_changed_file_works_when_asked_for() {
    let disk = Disk::new();
    let path = disk.write("a.md", b"one");
    let (_, mut file) = File::open(&path).unwrap();
    fs::write(&path, "theirs").unwrap();
    file.overwrite("mine").unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "mine");
    file.save("mine again").unwrap();
}

#[test]
fn a_deleted_file_is_written_again_on_save() {
    let disk = Disk::new();
    let path = disk.write("a.md", b"one");
    let (_, mut file) = File::open(&path).unwrap();
    fs::remove_file(&path).unwrap();
    file.save("two").unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "two");
}

#[test]
fn saving_leaves_no_other_files_behind() {
    let disk = Disk::new();
    let path = disk.write("a.md", b"one");
    let (_, mut file) = File::open(&path).unwrap();
    file.save("two").unwrap();
    assert_eq!(fs::read_dir(disk.0.path()).unwrap().count(), 1);
}

#[cfg(unix)]
#[test]
fn saving_keeps_permissions_and_follows_links() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let disk = Disk::new();
    let path = disk.write("real.md", b"one");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();
    let link = disk.0.path().join("link.md");
    symlink(&path, &link).unwrap();
    let (_, mut file) = File::open(&link).unwrap();
    file.save("two").unwrap();
    assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
    assert_eq!(fs::read_to_string(&path).unwrap(), "two");
    assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o640);
}

#[test]
fn a_change_on_disk_is_noticed() {
    let disk = Disk::new();
    let path = disk.write("a.md", b"one");
    let (_, file) = File::open(&path).unwrap();
    assert!(!file.has_changed());
    fs::write(&path, "two").unwrap();
    assert!(file.has_changed());
}

#[test]
fn folders_list_subfolders_then_markdown_by_name() {
    let disk = Disk::new();
    for name in ["b.md", "A.markdown", "c.txt", ".hidden.md"] {
        disk.write(name, b"");
    }
    fs::create_dir(disk.0.path().join("z")).unwrap();
    fs::create_dir(disk.0.path().join(".git")).unwrap();
    let names: Vec<_> =
        files::list_folder(disk.0.path()).unwrap().into_iter().map(|entry| entry.name).collect();
    assert_eq!(names, ["z", "A.markdown", "b.md"]);
}
