//! kilna-plugin-mega: keeps a kilna space's files in MEGA.
//!
//! A kilna storage plugin: an executable named `kilna-plugin-*`, run once
//! per call. `--manifest` names the service; `run` reads one storage command
//! from stdin - `put`, `get`, `list`, `stat` or `remove` - does it with
//! MEGAcmd, under the session MEGAcmd is logged in with, and answers on
//! stdout with what MEGA lists. The plugin keeps no password and no state of
//! its own.

mod listing;
mod mega;
mod protocol;
mod slots;
mod storage;
mod words;

use std::io::Read;
use std::process::ExitCode;

use protocol::{Invocation, Outcome};
use words::Words;

fn main() -> ExitCode {
    match std::env::args().nth(1).as_deref() {
        Some("--manifest") => {
            println!("{}", protocol::manifest());
            ExitCode::SUCCESS
        }
        Some("run") => match serde_json::to_string(&run()) {
            Ok(line) => {
                println!("{line}");
                ExitCode::SUCCESS
            }
            Err(cause) => {
                eprintln!("could not write the outcome: {cause}");
                ExitCode::FAILURE
            }
        },
        Some("--version") => {
            println!("kilna-plugin-mega {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!(
                "kilna-plugin-mega {}: a kilna plugin. kilna runs it as `--manifest` and `run`.",
                env!("CARGO_PKG_VERSION")
            );
            ExitCode::from(2)
        }
    }
}

/// One call: read, do, answer. A failure is answered as `error`, in words a
/// person can act on, rather than as a crash.
fn run() -> Outcome {
    let mut input = String::new();
    if let Err(cause) = std::io::stdin().read_to_string(&mut input) {
        return Outcome::failed(format!("could not read the invocation: {cause}"));
    }
    let invocation: Invocation = match serde_json::from_str(&input) {
        Ok(invocation) => invocation,
        Err(cause) => return Outcome::failed(format!("could not read the invocation: {cause}")),
    };
    let words = Words::of(invocation.language.as_deref());
    mega::keep_pipes_home();
    if invocation.target.as_deref() != Some("storage") {
        return Outcome::failed(words.unknown(&invocation.command));
    }
    let folder = invocation
        .settings
        .get("megacmd")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    let answered = mega::Mega::locate(folder, words)
        .and_then(|mega| storage::answer(&mega, words, &invocation.command, &invocation.subject));
    match answered {
        Ok(entries) => Outcome::entries(entries),
        Err(error) => Outcome::failed(error),
    }
}
