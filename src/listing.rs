//! What MEGAcmd's `ls -l` and `ls -lR` print, read as entries.
//!
//! A listing is sections, each headed by the folder it is of - `/a/b: ` -
//! and rows under them: `FLAGS VERS SIZE DATE TIME NAME`, the name being
//! the rest of the line, spaces and all. A folder's row has `d` for its
//! first flag and `-` for its size. `ls -l` on a file prints its row with no
//! section above it.

use crate::protocol::Entry;

/// One row of a listing.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Row {
    folder: bool,
    size: Option<u64>,
    name: String,
}

/// Every file and folder a listing of `listed` shows, by its whole path.
///
/// A row under no section is of `listed` itself when its name is `listed`'s
/// own - `ls -l` on a file - and in `listed` otherwise.
pub fn entries(listed: &str, output: &str) -> Vec<Entry> {
    let listed = listed.trim_end_matches('/');
    let own = listed.rsplit('/').next().unwrap_or_default();
    let mut section: Option<String> = None;
    let mut found = Vec::new();
    for line in output.lines() {
        if let Some(folder) = section_of(line) {
            section = Some(folder);
            continue;
        }
        let Some(row) = row_of(line) else {
            continue;
        };
        let path = match &section {
            Some(folder) => join(folder, &row.name),
            None if row.name == own && !row.folder => listed.to_owned(),
            None => join(listed, &row.name),
        };
        found.push(Entry {
            path,
            size: row.size,
            folder: row.folder,
        });
    }
    found
}

/// Whether a listing of `listed` is of a folder: it heads a section with it.
pub fn is_folder(listed: &str, output: &str) -> bool {
    let listed = listed.trim_end_matches('/');
    let listed = if listed.is_empty() { "/" } else { listed };
    output
        .lines()
        .filter_map(section_of)
        .any(|folder| folder == listed)
}

/// Whether a listing of a folder shows nothing in it. Read the other way
/// round from [`entries`]: a line that is neither blank, nor the column
/// heads, nor a folder's name is something, whatever it says - a row this
/// plugin cannot read must not pass for an empty folder.
pub fn holds_nothing(output: &str) -> bool {
    output.lines().map(str::trim).all(|line| {
        line.is_empty()
            || line.starts_with("FLAGS ")
            || line.ends_with(':') && row_of(line).is_none()
    })
}

fn join(folder: &str, name: &str) -> String {
    format!("{}/{name}", folder.trim_end_matches('/'))
}

/// The folder a section is of: a line from `/` that ends at a colon.
fn section_of(line: &str) -> Option<String> {
    let line = line.trim_end();
    let folder = line.strip_suffix(':')?;
    folder.starts_with('/').then(|| folder.to_owned())
}

/// A row: four flags, the versions, the size, the date, the time and the
/// name. The column heads, a section's name and anything else are none.
fn row_of(line: &str) -> Option<Row> {
    let (tokens, name) = split_fields(line, 5)?;
    let [flags, _versions, size, date, time] = tokens.as_slice() else {
        return None;
    };
    let flagged = flags.len() == 4 && flags.chars().all(|c| c == '-' || c.is_ascii_lowercase());
    let dated = date.len() >= 8 && date.chars().next().is_some_and(|c| c.is_ascii_digit());
    let timed = time.len() == 8 && time.as_bytes().get(2) == Some(&b':');
    if !flagged || !dated || !timed || name.is_empty() {
        return None;
    }
    let folder = flags.starts_with('d');
    let size = if folder { None } else { size.parse().ok() };
    if !folder && size.is_none() {
        return None;
    }
    Some(Row {
        folder,
        size,
        name: name.to_owned(),
    })
}

/// The first `count` words of `line`, and the rest after the one space that
/// follows them, as it is.
fn split_fields(line: &str, count: usize) -> Option<(Vec<&str>, &str)> {
    let mut tokens = Vec::with_capacity(count);
    let mut rest = line;
    for _ in 0..count {
        rest = rest.trim_start();
        let end = rest.find(char::is_whitespace)?;
        tokens.push(&rest[..end]);
        rest = &rest[end..];
    }
    Some((tokens, rest.strip_prefix(' ').unwrap_or(rest)))
}

/// The tags of the transfers MEGAcmd's `transfers` lists as moving `path`,
/// from or to: a row is `TYPE TAG SOURCEPATH DESTINYPATH PROGRESS STATE`,
/// and either path may hold spaces, so a row is matched by the path itself,
/// whole - followed by a space, as no longer path that begins with it is.
pub fn transfers_of(output: &str, path: &str) -> Vec<String> {
    let whole = format!("{path} ");
    output
        .lines()
        .filter(|line| line.contains(&whole) || line.trim_end().ends_with(path))
        .filter_map(|line| {
            let tag = line.split_whitespace().nth(1)?;
            tag.bytes()
                .all(|b| b.is_ascii_digit())
                .then(|| tag.to_owned())
        })
        .collect()
}

/// How far a transfer is, from the last bar MEGAcmd drew: `(3/9 MB: 33.33 %)`.
pub fn share_of(said: &str) -> Option<f64> {
    let end = said.rfind(" %)")?;
    let number = said[..end].rsplit([' ', ':']).next()?;
    // Hundredths of a percent, as MEGAcmd draws them: 20.83% is 0.2083,
    // not the nearest double's twenty digits.
    number
        .parse::<f64>()
        .ok()
        .map(|percent| (percent * 100.0).round() / 10_000.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `ls -lR /kilna-plugin-test`, as MEGAcmd 2 printed it on Windows.
    const TREE: &str = "/kilna-plugin-test: \n\
        FLAGS VERS      SIZE            DATE       NAME\n\
        kilna-plugin-test:\n\
        d---    -            - 14Dec2026 15:35:04 Dusk\n\
        d---    -            - 14Dec2026 15:35:16 Песня ё\n\
        \n\
        /kilna-plugin-test/Dusk:\n\
        d---    -            - 14Dec2026 15:35:04 2026-12\n\
        \n\
        /kilna-plugin-test/Dusk/2026-12:\n\
        ----    1          200 14Dec2026 15:35:03 take.wav\n\
        \n\
        /kilna-plugin-test/Песня ё:\n\
        ----    2           18 14Dec2026 15:35:03 заметка  two spaces.txt\n";

    fn file(path: &str, size: u64) -> Entry {
        Entry {
            path: path.into(),
            size: Some(size),
            folder: false,
        }
    }

    fn folder(path: &str) -> Entry {
        Entry {
            path: path.into(),
            size: None,
            folder: true,
        }
    }

    #[test]
    fn a_folder_is_empty_only_when_every_line_is_a_heading() {
        let heads = "/a/v1: \r\nFLAGS VERS      SIZE            DATE       NAME\r\na/v1:\r\n";
        assert!(holds_nothing(heads));
        for row in [
            "----    1            4 22Dec2026 21:56:59 take.wav",
            "----    1            4 22Dec2026 21:56:59 a name that ends so:",
            "d---    -            - 22Dec2026 21:56:58 v2",
            "a row of a MEGAcmd to come",
        ] {
            assert!(!holds_nothing(&format!("{heads}{row}\r\n")), "{row}");
        }
    }

    #[test]
    fn a_tree_is_every_file_and_folder_in_it_by_its_whole_path() {
        assert_eq!(
            entries("/kilna-plugin-test", TREE),
            vec![
                folder("/kilna-plugin-test/Dusk"),
                folder("/kilna-plugin-test/Песня ё"),
                folder("/kilna-plugin-test/Dusk/2026-12"),
                file("/kilna-plugin-test/Dusk/2026-12/take.wav", 200),
                file("/kilna-plugin-test/Песня ё/заметка  two spaces.txt", 18),
            ]
        );
        assert!(is_folder("/kilna-plugin-test", TREE));
        assert!(is_folder("/kilna-plugin-test/", TREE));
    }

    #[test]
    fn a_file_listed_alone_is_itself() {
        let said = "FLAGS VERS      SIZE            DATE       NAME\n\
                    ----    1          200 14Dec2026 15:35:03 take.wav\n";
        let listed = "/kilna-plugin-test/Dusk/2026-12/take.wav";
        assert_eq!(entries(listed, said), vec![file(listed, 200)]);
        assert!(!is_folder(listed, said));
    }

    #[test]
    fn an_empty_folder_is_a_folder_with_nothing_in_it() {
        let said =
            "/kilna-plugin-test/Песня ё: \nFLAGS VERS      SIZE            DATE       NAME\n";
        assert!(entries("/kilna-plugin-test/Песня ё", said).is_empty());
        assert!(is_folder("/kilna-plugin-test/Песня ё", said));
    }

    #[test]
    fn what_is_not_a_row_is_left_out() {
        for line in [
            "FLAGS VERS      SIZE            DATE       NAME",
            "kilna-plugin-test:",
            "[2026-12-14_18-35-30.538617 cmd ERR  Couldn't find \"/x\"]",
            "TRANSFERRING ||####||(0/0 KB: 100.00 %)",
            "",
        ] {
            assert_eq!(row_of(line), None, "{line}");
        }
    }

    #[test]
    fn a_transfer_is_found_by_the_whole_path_it_moves() {
        let said = "TYPE TAG SOURCEPATH                     DESTINYPATH                     PROGRESS            STATE \n\
            \u{25bc}    285 /kilna-plugin-test/big/big.bin C:\\Work\\Dusk\\.take one.wav.part.mega 0.00% of   40.00 MB ACTIVE\n\
            \u{25b2}    322 C:\\Work\\Dusk\\take one.wav /kilna-plugin-test/Dusk/take one.wav 12.50% of   60.00 MB ACTIVE\n\
            \u{25b2}    323 C:\\Work\\Dusk\\take one.wav.bak /kilna-plugin-test/Dusk/take one.wav.bak 0.00% of   1.00 MB QUEUED\n";
        assert_eq!(
            transfers_of(said, "C:\\Work\\Dusk\\.take one.wav.part.mega"),
            vec!["285"]
        );
        assert_eq!(
            transfers_of(said, "C:\\Work\\Dusk\\take one.wav"),
            vec!["322"]
        );
        assert!(transfers_of(said, "C:\\Work\\Dusk\\other.wav").is_empty());
        assert!(transfers_of("", "C:\\Work").is_empty());
    }

    #[test]
    fn the_last_bar_says_how_far() {
        let said =
            "TRANSFERRING ||###.....||(3/9 MB: 33.33 %) TRANSFERRING ||######||(9/9 MB: 66.50 %) ";
        assert_eq!(share_of(said), Some(0.665));
        assert_eq!(
            serde_json::to_string(&share_of("(1/5 MB: 20.83 %)")).unwrap(),
            "0.2083"
        );
        assert_eq!(share_of("nothing drawn yet"), None);
    }
}
