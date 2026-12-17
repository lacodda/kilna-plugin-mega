//! MEGAcmd, called one step at a time.
//!
//! MEGAcmd is a client and a server: the client hands each command to the
//! server, starting it first when it is not running. A server started so
//! inherits the client's output - and a caller reading that output through
//! pipes waits for an end that never comes, for as long as the server runs.
//! So the client writes to files, and the plugin waits for the client alone
//! and reads the files.
//!
//! Every call takes a slot first ([`crate::slots`]): the server turns
//! clients away when too many come at once, and one turned away is asked
//! again, a little later each time.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use crate::slots;
use crate::words::Words;

/// What MEGAcmd answers when it finds nothing at a path.
pub const NOT_FOUND: i32 = 53;

/// How many times a call the server turned away is made in all.
const BUSY_TRIES: u32 = 6;

/// How long the first wait after a call turned away is; each next is twice
/// as long, about fifteen seconds in all.
const BUSY_WAIT: Duration = Duration::from_millis(500);

/// What the client says when the server would not take it: Windows' error
/// 231, all of the server's pipes busy.
const TURNED_AWAY: &str = "Failed to access server";

/// How often a running command's output is read for how far it is.
const LOOK_EVERY: Duration = Duration::from_millis(250);

/// Keep kilna's pipes to this plugin out of what MEGAcmd starts.
///
/// The plugin's stdin, stdout and stderr are kilna's pipes, handed down
/// inheritable; every program the plugin starts would inherit them, and a
/// MEGAcmd server the client starts would hold them open for as long as it
/// runs. kilna ends a run when the plugin exits all the same, but its pipes
/// stay half-open behind it. So the plugin's own handles go no further.
#[cfg(windows)]
pub fn keep_pipes_home() {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::{HANDLE_FLAG_INHERIT, SetHandleInformation};
    for handle in [
        std::io::stdin().as_raw_handle(),
        std::io::stdout().as_raw_handle(),
        std::io::stderr().as_raw_handle(),
    ] {
        if handle.is_null() {
            continue;
        }
        // SAFETY: the handle is this process's own standard handle, open for
        // its whole life; only its inherit flag changes. A handle that is not
        // one - no console, nothing attached - fails the call, which changes
        // nothing.
        #[allow(unsafe_code)]
        unsafe {
            SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0);
        }
    }
}

#[cfg(not(windows))]
pub fn keep_pipes_home() {}

/// MEGAcmd's client on this machine.
pub struct Mega {
    client: PathBuf,
}

/// What one command said.
#[derive(Debug)]
pub struct Said {
    pub code: i32,
    pub out: String,
    pub err: String,
}

impl Said {
    /// Whether MEGAcmd found nothing at the path it was given.
    pub fn not_found(&self) -> bool {
        self.code == NOT_FOUND || self.err.contains("Couldn't find")
    }

    /// Whether the server turned the client away, too busy with others to
    /// take it: the command was never run, and may be asked again.
    pub fn turned_away(&self) -> bool {
        self.err.contains(TURNED_AWAY) || self.out.contains(TURNED_AWAY)
    }

    /// Whether MEGA keeps no picture of the file: a sound, a text, a file
    /// sent by a client that made none. MEGAcmd ends the failure with
    /// `: Not found`.
    pub fn no_picture(&self) -> bool {
        self.reason()
            .trim_end_matches(']')
            .trim_end()
            .ends_with(": Not found")
    }

    /// The last line MEGAcmd said on stderr - or else on stdout - that is
    /// not a bar, for a failure's reason.
    pub fn reason(&self) -> String {
        let last = |text: &str| {
            text.lines()
                .map(str::trim)
                .rfind(|line| !line.is_empty() && !line.starts_with("TRANSFERRING"))
                .map(str::to_owned)
        };
        last(&self.err)
            .or_else(|| last(&self.out))
            .unwrap_or_else(|| format!("exit code {}", self.code))
    }
}

impl Mega {
    /// A client that is not there: for what is answered before any call.
    #[cfg(test)]
    pub fn nowhere() -> Self {
        Self {
            client: PathBuf::from("no-such-megacmd-client"),
        }
    }

    /// The client in `folder`, or where MEGAcmd's installer puts it.
    pub fn locate(folder: &str, words: Words) -> Result<Self, String> {
        let candidates = candidates(folder.trim());
        candidates
            .iter()
            .find(|path| path.is_file())
            .map(|client| Self {
                client: client.clone(),
            })
            .ok_or_else(|| {
                words.not_installed(
                    &candidates
                        .iter()
                        .map(|path| path.display().to_string())
                        .collect::<Vec<_>>()
                        .join(", "),
                )
            })
    }

    /// Run one command, telling `on_said` what it writes to stderr as it
    /// writes it - where MEGAcmd draws its bars. A call the server turned
    /// away is made again, after a wait twice as long each time; what the
    /// last one said is the answer.
    pub fn call(&self, args: &[&str], on_said: &mut dyn FnMut(&str)) -> Result<Said, String> {
        let mut wait = BUSY_WAIT;
        let mut tries = 1;
        loop {
            let said = {
                let _slot = slots::take();
                self.call_once(args, on_said)?
            };
            if !said.turned_away() || tries == BUSY_TRIES {
                return Ok(said);
            }
            std::thread::sleep(wait);
            wait *= 2;
            tries += 1;
        }
    }

    fn call_once(&self, args: &[&str], on_said: &mut dyn FnMut(&str)) -> Result<Said, String> {
        let out_path = scratch("out");
        let err_path = scratch("err");
        let said = self.call_into(args, &out_path, &err_path, on_said);
        // A server the call started may hold the files open: they are
        // removed once it lets go, or left in the temporary folder.
        let _ = std::fs::remove_file(&out_path);
        let _ = std::fs::remove_file(&err_path);
        said
    }

    fn call_into(
        &self,
        args: &[&str],
        out_path: &Path,
        err_path: &Path,
        on_said: &mut dyn FnMut(&str),
    ) -> Result<Said, String> {
        let out = File::create(out_path).map_err(|cause| cause.to_string())?;
        let err = File::create(err_path).map_err(|cause| cause.to_string())?;
        let mut command = Command::new(&self.client);
        command
            .args(args)
            .stdin(Stdio::null())
            .stdout(out)
            .stderr(err);
        quiet(&mut command);
        let mut child = command
            .spawn()
            .map_err(|cause| format!("{}: {cause}", self.client.display()))?;
        let mut reader = File::open(err_path).map_err(|cause| cause.to_string())?;
        let mut read_to = 0u64;
        let mut follow = |reader: &mut File| {
            if reader.seek(SeekFrom::Start(read_to)).is_ok() {
                let mut fresh = Vec::new();
                if let Ok(count) = reader.read_to_end(&mut fresh)
                    && count > 0
                {
                    read_to += count as u64;
                    on_said(&String::from_utf8_lossy(&fresh));
                }
            }
        };
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) => {
                    follow(&mut reader);
                    std::thread::sleep(LOOK_EVERY);
                }
                Err(cause) => return Err(cause.to_string()),
            }
        };
        follow(&mut reader);
        Ok(Said {
            code: status.code().unwrap_or(-1),
            out: read(out_path),
            err: read(err_path),
        })
    }
}

fn read(path: &Path) -> String {
    std::fs::read(path)
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .unwrap_or_default()
}

/// A file of this call's own in the temporary folder.
fn scratch(kind: &str) -> PathBuf {
    static CALLS: AtomicU32 = AtomicU32::new(0);
    let call = CALLS.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        "kilna-plugin-mega-{}-{call}.{kind}",
        std::process::id()
    ))
}

/// Where the client may be: in the folder set, or where the installer puts
/// it on this system.
fn candidates(folder: &str) -> Vec<PathBuf> {
    let client = if cfg!(windows) {
        "MEGAclient.exe"
    } else {
        "mega-exec"
    };
    if !folder.is_empty() {
        return vec![Path::new(folder).join(client)];
    }
    let mut found = Vec::new();
    if cfg!(windows) {
        for base in ["LOCALAPPDATA", "ProgramFiles"] {
            if let Some(base) = std::env::var_os(base) {
                found.push(Path::new(&base).join("MEGAcmd").join(client));
            }
        }
    } else if cfg!(target_os = "macos") {
        found.push(PathBuf::from("/Applications/MEGAcmd.app/Contents/MacOS").join(client));
    } else {
        if let Some(path) = std::env::var_os("PATH") {
            found.extend(std::env::split_paths(&path).map(|dir| dir.join(client)));
        }
        found.push(PathBuf::from("/usr/bin").join(client));
    }
    found
}

/// No console window for the client on Windows.
#[cfg(windows)]
fn quiet(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn quiet(_: &mut Command) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn the_plugins_own_handles_are_not_handed_down() {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Foundation::{GetHandleInformation, HANDLE_FLAG_INHERIT};
        keep_pipes_home();
        for handle in [
            std::io::stdout().as_raw_handle(),
            std::io::stderr().as_raw_handle(),
        ] {
            let mut flags = 0u32;
            // SAFETY: as above - the process's own handle, read only.
            #[allow(unsafe_code)]
            let read = unsafe { GetHandleInformation(handle, &mut flags) };
            if read != 0 {
                assert_eq!(flags & HANDLE_FLAG_INHERIT, 0);
            }
        }
    }

    #[test]
    fn a_folder_set_is_the_only_place_looked() {
        let found = candidates("D:/Tools/MEGAcmd");
        assert_eq!(found.len(), 1);
        assert!(found[0].starts_with("D:/Tools/MEGAcmd"));
    }

    #[test]
    fn a_missing_client_says_where_it_was_looked_for() {
        let missing = Mega::locate("/no/such/folder", Words::English)
            .err()
            .unwrap();
        assert!(missing.contains("no"), "{missing}");
        assert!(missing.contains("MEGAcmd"), "{missing}");
    }

    #[test]
    fn a_failure_is_its_last_line_that_is_no_bar() {
        let said = Said {
            code: 1,
            out: String::new(),
            err: "[cmd ERR  Not logged in]\nTRANSFERRING ||##||(1/2 KB: 50.00 %)\n".into(),
        };
        assert_eq!(said.reason(), "[cmd ERR  Not logged in]");
        assert!(!said.not_found());
        let gone = Said {
            code: NOT_FOUND,
            out: String::new(),
            err: String::new(),
        };
        assert!(gone.not_found());
    }

    #[test]
    fn a_client_turned_away_is_told_from_a_command_that_failed() {
        let busy = Said {
            code: -1,
            out: String::new(),
            err: "Failed to access server: 231\n".into(),
        };
        assert!(busy.turned_away());
        let failed = Said {
            code: 9,
            out: String::new(),
            err: "[cmd ERR  Failed to get thumbnail /a.wav to C:\\a.jpg: Not found]".into(),
        };
        assert!(!failed.turned_away());
    }

    #[test]
    fn a_file_without_a_picture_is_told_from_one_that_is_not_there() {
        let soundless = Said {
            code: 9,
            out: String::new(),
            err: "[2026-12-17_14-41-05.324500 cmd ERR  Failed to get thumbnail /Dusk/take.wav to \\\\?\\C:\\take.jpg: Not found]\n".into(),
        };
        assert!(soundless.no_picture());
        assert!(!soundless.not_found());
        let refused = Said {
            code: 9,
            out: String::new(),
            err: "[cmd ERR  Failed to get thumbnail /a.png to C:\\a.jpg: Access denied]".into(),
        };
        assert!(!refused.no_picture());
    }
}
