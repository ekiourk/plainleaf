//! Keeps one process per user. Later launches hand their files to it.

use std::{
    io::{self, BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver},
    thread,
};

use interprocess::local_socket::{ListenerOptions, Name, Stream, prelude::*};

/// Longer messages are cut off and ignored.
const LONGEST: u64 = 1024 * 1024;

pub enum Claim {
    /// Nothing else runs. Files from later launches arrive here.
    First(Receiver<Vec<PathBuf>>),
    HandedOver,
}

/// Hands `files` to the running instance, or becomes it. `folder` must belong
/// to the user.
pub fn claim(folder: &Path, files: &[PathBuf]) -> Claim {
    let (requests, received) = mpsc::channel();
    let Ok(mut message) = serde_json::to_vec(files) else {
        // A name that isn't Unicode can't be sent, so this launch opens it.
        return Claim::First(received);
    };
    message.push(b'\n');
    if send(folder, &message).is_ok() {
        return Claim::HandedOver;
    }
    match listen(folder) {
        Ok(listener) => {
            thread::spawn(move || {
                for stream in listener.incoming().filter_map(Result::ok) {
                    let Some(files) = read(stream) else { continue };
                    if requests.send(files).is_err() {
                        return;
                    }
                }
            });
        }
        // Without a socket each launch runs on its own.
        Err(error) => eprintln!("plainleaf: other launches won't reach this one: {error}"),
    }
    Claim::First(received)
}

/// Sends raw bytes to the running instance.
pub fn send(folder: &Path, message: &[u8]) -> io::Result<()> {
    let mut stream = Stream::connect(name(folder)?)?;
    stream.write_all(message)?;
    stream.flush()
}

fn listen(folder: &Path) -> io::Result<interprocess::local_socket::Listener> {
    std::fs::create_dir_all(folder)?;
    // Nobody answered, so a socket that still exists is left from a crash.
    #[cfg(unix)]
    let _ = std::fs::remove_file(socket(folder));
    ListenerOptions::new().name(name(folder)?).create_sync()
}

fn read(stream: Stream) -> Option<Vec<PathBuf>> {
    let mut line = String::new();
    BufReader::new(stream.take(LONGEST)).read_line(&mut line).ok()?;
    serde_json::from_str(&line).ok()
}

#[cfg(unix)]
fn socket(folder: &Path) -> PathBuf {
    folder.join("plainleaf.sock")
}

#[cfg(unix)]
fn name(folder: &Path) -> io::Result<Name<'static>> {
    use interprocess::local_socket::{GenericFilePath, ToFsName};
    socket(folder).to_fs_name::<GenericFilePath>()
}

/// Pipes share one namespace, so the name is made from the user's folder.
#[cfg(windows)]
fn name(folder: &Path) -> io::Result<Name<'static>> {
    use std::hash::{DefaultHasher, Hash, Hasher};

    use interprocess::local_socket::{GenericNamespaced, ToNsName};
    let mut hasher = DefaultHasher::new();
    folder.hash(&mut hasher);
    format!("plainleaf-{:x}", hasher.finish()).to_ns_name::<GenericNamespaced>()
}
