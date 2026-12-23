//! What kilna hands the plugin, and what the plugin hands back.
//!
//! kilna's plugin protocol 1: `--manifest` prints what the plugin offers,
//! `run` reads one invocation from stdin and prints one outcome to stdout.
//! Since kilna v0.193 a manifest may name a storage service, and kilna asks
//! such a plugin to `put`, `get`, `list`, `stat` and `remove` files, each
//! with `"target": "storage"`; what the cloud holds comes back as `entries`.
//! Since kilna v0.221 the service may offer more: this plugin offers
//! `picture`, a file's picture without the file, which comes back in `files`,
//! and - since kilna v0.257 - `move`, which takes a file to other steps in
//! MEGA, its bytes never coming down; and, since kilna v1.25, `prune`, which
//! takes away the folders a move left empty. Since kilna v0.257 a setting may be a
//! `folder`, chosen in the system's dialog: an older kilna cannot read such
//! a manifest, so this plugin needs v0.257.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

/// The protocol this plugin speaks.
pub const PROTOCOL_VERSION: u32 = 1;

/// The service this plugin keeps files in, as kilna names it.
pub const SERVICE: &str = "MEGA";

/// The storage commands it answers beyond the ones every storage plugin
/// answers.
pub const OFFERS: [&str; 3] = ["picture", "move", "prune"];

/// What `--manifest` prints.
pub fn manifest() -> Value {
    json!({
        "protocol_version": PROTOCOL_VERSION,
        "name": "MEGA",
        "version": env!("CARGO_PKG_VERSION"),
        "repository": env!("CARGO_PKG_REPOSITORY"),
        "description": "Keeps the space's files in MEGA, through MEGAcmd's own login.",
        "descriptions": { "ru": "Хранит файлы пространства в MEGA через вход MEGAcmd." },
        "storage": { "service": SERVICE, "offers": OFFERS },
        "settings": [
            {
                "key": "megacmd",
                "type": "folder",
                "default": "",
                "label": "MEGAcmd folder",
                "labels": { "ru": "Папка MEGAcmd" },
                "description": "Where MEGAcmd is installed. Empty looks where its installer puts it.",
                "descriptions": {
                    "ru": "Куда установлен MEGAcmd. Пусто - там, куда его кладёт установщик."
                },
            }
        ],
        "commands": [],
    })
}

/// One call, as kilna hands it.
#[derive(Debug, Deserialize)]
pub struct Invocation {
    pub command: String,
    #[serde(default)]
    pub target: Option<String>,
    #[serde(default)]
    pub subject: Value,
    #[serde(default)]
    pub settings: Map<String, Value>,
    /// The base of the window's language tag: `en`, `ru`.
    #[serde(default)]
    pub language: Option<String>,
}

/// A file or a folder the cloud holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Entry {
    /// Its whole path in the cloud, from `/`.
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub folder: bool,
}

/// Why a call did not do, said to a person - and to kilna, when no other
/// call would do either until something is put right.
#[derive(Debug, PartialEq, Eq)]
pub struct Fault {
    pub said: String,
    pub stop: Option<Stop>,
}

/// What stops every call and not this one alone (kilna v1.27): kilna then
/// rests its queue, and tries again by itself, rather than fail each file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stop {
    /// MEGA is not to be reached with what this machine has: MEGAcmd is not
    /// installed, or not logged in.
    SignedOut,
    /// There is no room, or no traffic, left.
    Quota,
    /// Nothing answers.
    Unreachable,
}

impl Fault {
    /// A fault of the settings, not of the file.
    pub fn of_settings(said: String) -> Self {
        Self {
            said,
            stop: Some(Stop::SignedOut),
        }
    }
}

impl From<String> for Fault {
    fn from(said: String) -> Self {
        Self { said, stop: None }
    }
}

/// What the plugin answers.
#[derive(Debug, Default, Serialize)]
pub struct Outcome {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stop: Option<Stop>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub entries: Vec<Entry>,
    /// The files the command wrote, whole paths: a picture.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
}

impl Outcome {
    pub fn entries(entries: Vec<Entry>) -> Self {
        Self {
            entries,
            ..Self::default()
        }
    }

    pub fn files(files: Vec<String>) -> Self {
        Self {
            files,
            ..Self::default()
        }
    }

    pub fn failed(fault: impl Into<Fault>) -> Self {
        let Fault { said, stop } = fault.into();
        Self {
            error: Some(said),
            stop,
            ..Self::default()
        }
    }
}

/// Say how far along a transfer is, on stderr, as kilna reads it.
pub fn progress(share: f64, message: &str) {
    eprintln!(
        "{}",
        json!({ "progress": share.clamp(0.0, 1.0), "message": message })
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_manifest_names_its_service_and_offers_no_button() {
        let manifest = manifest();
        assert_eq!(manifest["protocol_version"], 1);
        assert_eq!(manifest["storage"]["service"], "MEGA");
        assert_eq!(
            manifest["storage"]["offers"],
            json!(["picture", "move", "prune"])
        );
        assert_eq!(manifest["commands"], json!([]));
        assert_eq!(manifest["settings"][0]["key"], "megacmd");
        assert_eq!(
            manifest["settings"][0]["type"], "folder",
            "chosen in the system's dialog (kilna v0.257)"
        );
    }

    #[test]
    fn an_answer_says_only_what_it_has() {
        let said = serde_json::to_value(Outcome::entries(vec![
            Entry {
                path: "/kilna/a.wav".into(),
                size: Some(3),
                folder: false,
            },
            Entry {
                path: "/kilna/b".into(),
                size: None,
                folder: true,
            },
        ]))
        .unwrap();
        assert_eq!(
            said,
            json!({ "entries": [
                { "path": "/kilna/a.wav", "size": 3 },
                { "path": "/kilna/b", "folder": true },
            ]})
        );
        let pictured = serde_json::to_value(Outcome::files(vec!["C:/kilna/a.jpg".into()])).unwrap();
        assert_eq!(pictured, json!({ "files": ["C:/kilna/a.jpg"] }));
        assert_eq!(serde_json::to_value(Outcome::default()).unwrap(), json!({}));
        assert_eq!(
            serde_json::to_value(Outcome::failed(Fault::of_settings("no".into()))).unwrap(),
            json!({ "error": "no", "stop": "signed_out" })
        );
    }
}
