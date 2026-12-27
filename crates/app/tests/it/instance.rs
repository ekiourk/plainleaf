use std::{path::PathBuf, time::Duration};

use plainleaf_app::instance::{Claim, claim};
use tempfile::TempDir;

const SOON: Duration = Duration::from_secs(10);

#[test]
fn the_first_launch_becomes_the_running_one() {
    let dir = TempDir::new().unwrap();
    assert!(matches!(claim(dir.path(), &[]), Claim::First(_)));
}

#[test]
fn a_second_launch_hands_over_its_files() {
    let dir = TempDir::new().unwrap();
    let Claim::First(requests) = claim(dir.path(), &[]) else { panic!("nothing else runs") };
    let files = [PathBuf::from("/notes/a b.md"), PathBuf::from("/notes/ω.md")];
    assert!(matches!(claim(dir.path(), &files), Claim::HandedOver));
    assert_eq!(requests.recv_timeout(SOON).unwrap(), files);
}

#[test]
fn launching_without_files_is_announced_too() {
    let dir = TempDir::new().unwrap();
    let Claim::First(requests) = claim(dir.path(), &[]) else { panic!("nothing else runs") };
    claim(dir.path(), &[]);
    assert!(requests.recv_timeout(SOON).unwrap().is_empty());
}

#[cfg(unix)]
#[test]
fn a_leftover_socket_does_not_block_the_next_launch() {
    let dir = TempDir::new().unwrap();
    drop(std::os::unix::net::UnixListener::bind(dir.path().join("plainleaf.sock")).unwrap());
    assert!(matches!(claim(dir.path(), &[]), Claim::First(_)));
}

#[test]
fn a_running_instance_survives_a_broken_message() {
    let dir = TempDir::new().unwrap();
    let Claim::First(requests) = claim(dir.path(), &[]) else { panic!("nothing else runs") };
    plainleaf_app::instance::send(dir.path(), b"not json\n").unwrap();
    claim(dir.path(), &["/a.md".into()]);
    assert_eq!(requests.recv_timeout(SOON).unwrap(), [PathBuf::from("/a.md")]);
}

#[cfg(target_os = "linux")]
#[test]
fn a_file_name_that_cannot_be_sent_leaves_the_running_instance_reachable() {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
    let dir = TempDir::new().unwrap();
    let Claim::First(requests) = claim(dir.path(), &[]) else { panic!("nothing else runs") };
    let odd = PathBuf::from(OsStr::from_bytes(b"/a\xff.md"));
    assert!(matches!(claim(dir.path(), &[odd]), Claim::First(_)));
    claim(dir.path(), &["/b.md".into()]);
    assert_eq!(requests.recv_timeout(SOON).unwrap(), [PathBuf::from("/b.md")]);
}
