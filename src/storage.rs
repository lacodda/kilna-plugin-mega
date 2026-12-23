//! The storage commands kilna asks, done with MEGAcmd: the five every
//! storage plugin answers, `cancel`, `picture`, `move` and `prune`.
//!
//! What the plugin answers is what MEGA lists, never what a command said it
//! did: MEGAcmd may end a transfer at 100% without finishing it, and answer
//! a file already queued with a failure. kilna asks again on its own after
//! a `put`, and reads a file brought back itself; the plugin's part is to
//! wait until MEGA lists what it was asked for, and to say what it lists.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::listing;
use crate::mega::{Mega, Said};
use crate::protocol::{Entry, Fault, Outcome, Stop, progress};
use crate::words::Words;

/// What MEGAcmd answers when it has no session.
const NOT_LOGGED_IN: i32 = 57;

/// How often MEGA is asked again for a file it has not listed yet.
const ASK_EVERY: Duration = Duration::from_secs(3);

/// How long a file sent may take to be listed once MEGAcmd has let go of it.
const LISTED_WITHIN: Duration = Duration::from_secs(600);

/// One storage command, answered with what MEGA lists - or, for a picture,
/// with the file written.
pub fn answer(mega: &Mega, words: Words, command: &str, subject: &Value) -> Result<Outcome, Fault> {
    let text = |field: &str| {
        subject
            .get(field)
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| words.bad_subject(field))
    };
    let entries = match command {
        "put" => {
            let size = subject
                .get("size")
                .and_then(Value::as_u64)
                .ok_or_else(|| words.bad_subject("size"))?;
            put(
                mega,
                words,
                Path::new(&text("local")?),
                &text("remote")?,
                size,
            )
        }
        "get" => get(mega, words, &text("remote")?, Path::new(&text("local")?)),
        "list" => list(mega, words, &text("remote")?),
        "stat" => stat(mega, words, &text("remote")?),
        "remove" => remove(mega, words, &text("remote")?),
        "move" => move_file(mega, words, &text("from")?, &text("to")?),
        "prune" => prune(mega, words, &text("remote")?, &text("above")?),
        "cancel" => cancel(mega, words, subject),
        "picture" => {
            let size = Picture::of(&text("size")?).ok_or_else(|| words.bad_subject("size"))?;
            return picture(
                mega,
                words,
                &text("remote")?,
                size,
                Path::new(&text("local")?),
            );
        }
        other => Err(words.unknown(other).into()),
    }?;
    Ok(Outcome::entries(entries))
}

/// Which picture of a file kilna asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Picture {
    /// A square of 200 px, about 8 KB: for a tile.
    Thumb,
    /// Up to 1000 px on its longer side, about 70 KB: to look at.
    Preview,
}

impl Picture {
    fn of(size: &str) -> Option<Self> {
        match size {
            "thumb" => Some(Self::Thumb),
            "preview" => Some(Self::Preview),
            _ => None,
        }
    }

    /// The MEGAcmd command that brings it.
    fn command(self) -> &'static str {
        match self {
            Self::Thumb => "thumbnail",
            Self::Preview => "preview",
        }
    }
}

/// The picture MEGA keeps of `remote`, written to `local` - without the
/// file itself. MEGA keeps one of a picture and of a video, a frame of it,
/// when the client that sent the file made it; of a sound, a text or a file
/// sent without one it keeps none, and that is no failure: the answer names
/// no file. Neither is a file no longer there.
///
/// Written to a name of the plugin's own first, and moved to `local` whole:
/// a tile never draws half a picture.
fn picture(
    mega: &Mega,
    words: Words,
    remote: &str,
    size: Picture,
    local: &Path,
) -> Result<Outcome, Fault> {
    let fail = |cause: std::io::Error| words.failed(words.step("picture"), &cause.to_string());
    if let Some(folder) = local
        .parent()
        .filter(|folder| !folder.as_os_str().is_empty())
    {
        std::fs::create_dir_all(folder).map_err(fail)?;
    }
    let landing = landing_of(local);
    let _ = std::fs::remove_file(&landing);
    let said = plain(mega, &[size.command(), remote, &native(&landing)])?;
    let written = std::fs::metadata(&landing).map_or(0, |meta| meta.len());
    if said.code != 0 || written == 0 {
        let _ = std::fs::remove_file(&landing);
        if said.code == 0 || said.no_picture() || said.not_found() {
            return Ok(Outcome::default());
        }
        return Err(failure(words, "picture", &said));
    }
    if let Err(cause) = std::fs::rename(&landing, local) {
        let _ = std::fs::remove_file(&landing);
        return Err(fail(cause).into());
    }
    Ok(Outcome::files(vec![local.to_string_lossy().into_owned()]))
}

/// A failure in words - and whether it is of MEGA as a whole: no session, no
/// room or traffic left, no answer. The next file would fail the same way.
fn failure(words: Words, command: &str, said: &Said) -> Fault {
    let reason = said.reason();
    let low = reason.to_lowercase();
    if said.code == NOT_LOGGED_IN || low.contains("not logged in") {
        return Fault::of_settings(words.not_logged_in());
    }
    let stop = if low.contains("quota") {
        Some(Stop::Quota)
    } else if low.contains("unable to connect") || low.contains("couldn't connect") {
        Some(Stop::Unreachable)
    } else {
        None
    };
    Fault {
        said: words.failed(words.step(command), &reason),
        stop,
    }
}

/// Call off every transfer MEGAcmd's server still has under way from or to
/// `path`. The server goes on moving a file once the client that asked for
/// it is gone - kilna stopped the run, or kilna itself stopped - so each
/// transfer starts by calling off what is left of the one before it.
fn call_off(mega: &Mega, path: &str) -> Result<(), Fault> {
    let listed = plain(mega, &["transfers", "--path-display-size=10000"])?;
    for tag in listing::transfers_of(&listed.out, path) {
        plain(mega, &["transfers", "-c", &tag])?;
    }
    Ok(())
}

/// What kilna asks after it stopped a `put` or a `get`: the transfer called
/// off in MEGAcmd's server, and a file half brought back taken away.
fn cancel(mega: &Mega, words: Words, subject: &Value) -> Result<Vec<Entry>, Fault> {
    let stopped = subject.get("command").and_then(Value::as_str);
    let local = subject
        .get("subject")
        .and_then(|inner| inner.get("local"))
        .and_then(Value::as_str)
        .map(Path::new)
        .ok_or_else(|| words.bad_subject("local"))?;
    match stopped {
        Some("get") => {
            let landing = landing_of(local);
            call_off(mega, &native(&landing))?;
            let _ = std::fs::remove_file(&landing);
        }
        Some("put") => call_off(mega, &native(local))?,
        _ => return Err(words.bad_subject("command").into()),
    }
    Ok(Vec::new())
}

/// A call with no bar to follow.
fn plain(mega: &Mega, args: &[&str]) -> Result<Said, Fault> {
    Ok(mega.call(args, &mut |_| {})?)
}

/// A local path as MEGAcmd takes it. On Windows the client reads a path
/// as `\\?\`-prefixed, where a forward slash is no separator - and kilna
/// hands a path in whatever slashes the space's folder was set with.
fn native(local: &Path) -> String {
    let text = local.to_string_lossy();
    if cfg!(windows) {
        text.replace('/', "\\")
    } else {
        text.into_owned()
    }
}

/// The folder a path is in, from `/`.
fn parent_of(remote: &str) -> &str {
    match remote.trim_end_matches('/').rfind('/') {
        Some(0) | None => "/",
        Some(cut) => &remote[..cut],
    }
}

fn name_of(remote: &str) -> &str {
    remote
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or_default()
}

/// Send `local` to `remote`, and answer with what MEGA then lists there.
fn put(
    mega: &Mega,
    words: Words,
    local: &Path,
    remote: &str,
    size: u64,
) -> Result<Vec<Entry>, Fault> {
    let folder = parent_of(remote);
    // One folder made before the file goes: files sent into a folder that
    // is not there yet each make one, and MEGA keeps folders of one name
    // side by side.
    if folder != "/" {
        let made = plain(mega, &["mkdir", "-p", folder])?;
        if made.code != 0 && !made.reason().contains("already exists") {
            return Err(failure(words, "mkdir", &made));
        }
    }
    let local_text = native(local);
    call_off(mega, &local_text)?;
    let into = format!("{folder}/");
    let mut on_said = |said: &str| {
        if let Some(share) = listing::share_of(said) {
            progress(share, words.sending());
        }
    };
    let sent = mega.call(&["put", "-c", &local_text, &into], &mut on_said)?;
    // A file MEGAcmd has queued already is answered as a failure; it is on
    // its way all the same.
    let queued = sent.reason().contains("Already exists");
    if sent.code != 0 && !queued {
        return Err(failure(words, "put", &sent));
    }
    // Sent under its name on the disk; named as kilna asked when the two
    // differ.
    let sent_as = format!(
        "{}/{}",
        folder.trim_end_matches('/'),
        local
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default()
    );
    if sent_as != remote && listed(mega, words, remote)?.is_empty() {
        let moved = plain(mega, &["mv", &sent_as, remote])?;
        if moved.code != 0 {
            return Err(failure(words, "put", &moved));
        }
    }
    wait_listed(mega, words, remote, size)
}

/// Ask MEGA for `remote` until it lists it at `size`, or long enough that
/// it will not: then whatever it lists, for kilna to judge.
fn wait_listed(mega: &Mega, words: Words, remote: &str, size: u64) -> Result<Vec<Entry>, Fault> {
    let until = Instant::now() + LISTED_WITHIN;
    loop {
        let there = listed(mega, words, remote)?;
        let whole = there
            .iter()
            .any(|entry| !entry.folder && entry.size == Some(size));
        if whole || Instant::now() >= until {
            return Ok(there);
        }
        progress(1.0, words.finishing());
        std::thread::sleep(ASK_EVERY);
    }
}

/// What MEGA lists at `remote` itself: the file, the folder, or nothing.
fn listed(mega: &Mega, words: Words, remote: &str) -> Result<Vec<Entry>, Fault> {
    let said = plain(mega, &["ls", "-l", remote])?;
    if said.not_found() {
        return Ok(Vec::new());
    }
    if said.code != 0 {
        return Err(failure(words, "stat", &said));
    }
    if listing::is_folder(remote, &said.out) {
        return Ok(vec![Entry {
            path: remote.to_owned(),
            size: None,
            folder: true,
        }]);
    }
    Ok(listing::entries(remote, &said.out)
        .into_iter()
        .filter(|entry| entry.path == remote)
        .collect())
}

/// Bring `remote` to `local`, exactly that name.
///
/// MEGAcmd writes beside a file already at its target, as `name (1)`; so it
/// writes to a name of the plugin's own, and the file takes `local` only
/// once it is whole. What a stopped call left of the same file - under way
/// in the server, or written - is called off and taken away first.
fn get(mega: &Mega, words: Words, remote: &str, local: &Path) -> Result<Vec<Entry>, Fault> {
    let fail = |cause: std::io::Error| words.failed(words.step("get"), &cause.to_string());
    if let Some(folder) = local
        .parent()
        .filter(|folder| !folder.as_os_str().is_empty())
    {
        std::fs::create_dir_all(folder).map_err(fail)?;
    }
    let landing = landing_of(local);
    call_off(mega, &native(&landing))?;
    let _ = std::fs::remove_file(&landing);
    let mut on_said = |said: &str| {
        if let Some(share) = listing::share_of(said) {
            progress(share, words.fetching());
        }
    };
    let got = mega.call(&["get", remote, &native(&landing)], &mut on_said);
    let landed = match got {
        Ok(said) if said.code == 0 => {
            std::fs::rename(&landing, local).map_err(|cause| fail(cause).into())
        }
        Ok(said) => Err(failure(words, "get", &said)),
        Err(error) => Err(error.into()),
    };
    if landed.is_err() {
        let _ = std::fs::remove_file(&landing);
    }
    landed.map(|()| Vec::new())
}

/// Where a file being brought back lands first: beside its place, under a
/// name that begins with a dot - one kilna never lists - and is the same
/// for every call about the same file, so the next call finds what a
/// stopped one left.
fn landing_of(local: &Path) -> PathBuf {
    let mut name = std::ffi::OsString::from(".");
    name.push(local.file_name().unwrap_or_default());
    name.push(".mega");
    local.with_file_name(name)
}

/// Every file and folder under `remote`; nothing when MEGA has no such
/// folder.
fn list(mega: &Mega, words: Words, remote: &str) -> Result<Vec<Entry>, Fault> {
    let said = plain(mega, &["ls", "-lR", remote])?;
    if said.not_found() {
        return Ok(Vec::new());
    }
    if said.code != 0 {
        return Err(failure(words, "list", &said));
    }
    Ok(listing::entries(remote, &said.out))
}

fn stat(mega: &Mega, words: Words, remote: &str) -> Result<Vec<Entry>, Fault> {
    listed(mega, words, remote)
}

/// Into MEGA's rubbish bin, from where it can still be brought back. A file
/// already gone is gone.
fn remove(mega: &Mega, words: Words, remote: &str) -> Result<Vec<Entry>, Fault> {
    if name_of(remote).is_empty() {
        return Err(words.bad_subject("remote").into());
    }
    let moved = plain(mega, &["mv", remote, "//bin/"])?;
    if moved.code != 0 && !moved.not_found() {
        return Err(failure(words, "remove", &moved));
    }
    Ok(Vec::new())
}

/// Move `from` to `to` inside MEGA, its bytes never coming down, the
/// folder `to` is in made first; and answer with what MEGA then lists at
/// `to`. Never onto a file there already: kilna asks only when `to` is
/// free, and one found there is answered as it is, for kilna to judge.
fn move_file(mega: &Mega, words: Words, from: &str, to: &str) -> Result<Vec<Entry>, Fault> {
    if name_of(from).is_empty() {
        return Err(words.bad_subject("from").into());
    }
    if name_of(to).is_empty() {
        return Err(words.bad_subject("to").into());
    }
    let there = listed(mega, words, to)?;
    if !there.is_empty() {
        return Ok(there);
    }
    let folder = parent_of(to);
    if folder != "/" {
        let made = plain(mega, &["mkdir", "-p", folder])?;
        if made.code != 0 && !made.reason().contains("already exists") {
            return Err(failure(words, "mkdir", &made));
        }
    }
    let moved = plain(mega, &["mv", from, to])?;
    if moved.code != 0 {
        return Err(failure(words, "move", &moved));
    }
    listed(mega, words, to)
}

/// The folders to look at, the lowest first: `remote`, then each one over
/// it, short of `above`. None when `remote` is not under `above`.
fn up_to<'a>(remote: &'a str, above: &str) -> Vec<&'a str> {
    let top = format!("{}/", above.trim_end_matches('/'));
    let mut folders = Vec::new();
    let mut folder = remote.trim_end_matches('/');
    while folder.starts_with(&top) && folder.len() > top.len() {
        folders.push(folder);
        folder = parent_of(folder);
    }
    folders
}

/// Take away the folder `remote` when it holds nothing, then each one over
/// it that this leaves empty, never `above`; and answer with the ones that
/// went. Each is asked what it holds just before it goes - and goes into the
/// rubbish bin, so that a file another client put there that moment can
/// still be brought back.
fn prune(mega: &Mega, words: Words, remote: &str, above: &str) -> Result<Vec<Entry>, Fault> {
    let folders = up_to(remote, above);
    if folders.is_empty() {
        return Err(words.bad_subject("above").into());
    }
    let mut taken = Vec::new();
    for folder in folders {
        let there = listed(mega, words, folder)?;
        // Gone already: the one over it may be empty all the same.
        let Some(entry) = there.first() else {
            continue;
        };
        if !entry.folder {
            break;
        }
        let held = plain(mega, &["ls", "-lR", folder])?;
        if held.code != 0 {
            return Err(failure(words, "list", &held));
        }
        if !listing::holds_nothing(&held.out) {
            break;
        }
        let moved = plain(mega, &["mv", folder, "//bin/"])?;
        if moved.code != 0 && !moved.not_found() {
            return Err(failure(words, "prune", &moved));
        }
        taken.push(Entry {
            path: folder.to_owned(),
            size: None,
            folder: true,
        });
    }
    Ok(taken)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_in_the_folder_above_it() {
        assert_eq!(
            parent_of("/Channels/Dusk/2026-12/take.wav"),
            "/Channels/Dusk/2026-12"
        );
        assert_eq!(parent_of("/take.wav"), "/");
        assert_eq!(name_of("/Channels/Dusk/take.wav"), "take.wav");
        assert_eq!(name_of("/"), "");
    }

    #[cfg(windows)]
    #[test]
    fn a_local_path_has_one_kind_of_slash_on_windows() {
        assert_eq!(
            native(Path::new("C:/Channels/Dusk\\take one.wav")),
            "C:\\Channels\\Dusk\\take one.wav"
        );
    }

    #[test]
    fn a_file_comes_back_beside_its_place_under_a_name_kilna_never_lists() {
        let landing = landing_of(Path::new("work/take.wav.part"));
        assert_eq!(landing.parent(), Some(Path::new("work")));
        assert_eq!(landing.file_name().unwrap(), ".take.wav.part.mega");
    }

    #[test]
    fn a_cancel_names_what_it_calls_off() {
        let mega = Mega::nowhere();
        let unnamed = serde_json::json!({ "command": "get", "subject": { "remote": "/a" } });
        assert_eq!(
            answer(&mega, Words::English, "cancel", &unnamed)
                .unwrap_err()
                .said,
            Words::English.bad_subject("local")
        );
        let unknown = serde_json::json!({ "command": "list", "subject": { "local": "a" } });
        assert_eq!(
            answer(&mega, Words::English, "cancel", &unknown)
                .unwrap_err()
                .said,
            Words::English.bad_subject("command")
        );
    }

    #[test]
    fn a_missing_session_is_said_as_one() {
        let said = Said {
            code: NOT_LOGGED_IN,
            out: String::new(),
            err: "[err: Not logged in]".into(),
        };
        assert_eq!(
            failure(Words::English, "put", &said),
            Fault::of_settings(Words::English.not_logged_in())
        );
        let other = Said {
            code: 9,
            out: String::new(),
            err: "Over quota".into(),
        };
        assert_eq!(
            failure(Words::English, "put", &other),
            Fault {
                said: "MEGA could not send the file: Over quota".into(),
                stop: Some(Stop::Quota),
            }
        );
        // One file refused says nothing of the next.
        let refused = Said {
            code: 11,
            out: String::new(),
            err: "Access denied".into(),
        };
        assert_eq!(failure(Words::English, "put", &refused).stop, None);
    }

    #[test]
    fn a_picture_names_its_size_and_where_it_goes() {
        let mega = Mega::nowhere();
        let sized =
            |size: &str| serde_json::json!({ "remote": "/a.png", "size": size, "local": "a.jpg" });
        assert_eq!(
            answer(&mega, Words::English, "picture", &sized("huge"))
                .unwrap_err()
                .said,
            Words::English.bad_subject("size")
        );
        let nowhere = serde_json::json!({ "remote": "/a.png", "size": "thumb" });
        assert_eq!(
            answer(&mega, Words::English, "picture", &nowhere)
                .unwrap_err()
                .said,
            Words::English.bad_subject("local")
        );
        assert_eq!(
            Picture::of("thumb").map(Picture::command),
            Some("thumbnail")
        );
        assert_eq!(
            Picture::of("preview").map(Picture::command),
            Some("preview")
        );
    }

    #[test]
    fn a_move_names_both_its_places_before_megacmd_is_called() {
        let mega = Mega::nowhere();
        let to_nowhere = serde_json::json!({ "from": "/a.wav" });
        assert_eq!(
            answer(&mega, Words::English, "move", &to_nowhere)
                .unwrap_err()
                .said,
            Words::English.bad_subject("to")
        );
        let from_the_top = serde_json::json!({ "from": "/", "to": "/b/a.wav" });
        assert_eq!(
            answer(&mega, Words::English, "move", &from_the_top)
                .unwrap_err()
                .said,
            Words::English.bad_subject("from")
        );
        let onto_the_top = serde_json::json!({ "from": "/a.wav", "to": "/" });
        assert_eq!(
            answer(&mega, Words::English, "move", &onto_the_top)
                .unwrap_err()
                .said,
            Words::English.bad_subject("to")
        );
    }

    #[test]
    fn folders_are_looked_at_from_the_lowest_up_to_the_one_that_stays() {
        assert_eq!(
            up_to("/Dusk/v1/takes/", "/Dusk"),
            ["/Dusk/v1/takes", "/Dusk/v1"]
        );
        assert_eq!(up_to("/v1", "/"), ["/v1"]);
        for outside in ["/Dusk", "/Dusk 2/v1", "/Dawn", "/"] {
            assert!(up_to(outside, "/Dusk").is_empty(), "{outside}");
        }
        let mega = Mega::nowhere();
        let itself = serde_json::json!({ "remote": "/Dusk", "above": "/Dusk" });
        assert_eq!(
            answer(&mega, Words::English, "prune", &itself)
                .unwrap_err()
                .said,
            Words::English.bad_subject("above")
        );
    }

    #[test]
    fn a_command_kilna_does_not_ask_is_refused_before_megacmd_is_called() {
        let mega = Mega::nowhere();
        assert!(
            answer(&mega, Words::English, "share", &Value::Null)
                .unwrap_err()
                .said
                .contains("share")
        );
        let no_size = serde_json::json!({ "local": "a.wav", "remote": "/a.wav" });
        assert_eq!(
            answer(&mega, Words::English, "put", &no_size)
                .unwrap_err()
                .said,
            Words::English.bad_subject("size")
        );
    }
}
