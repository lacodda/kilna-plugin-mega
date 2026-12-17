//! At most two MEGAcmd clients at once, whoever runs them.
//!
//! MEGAcmd's server answers only a few clients at a time. With four calls
//! at once it turned some away - "Failed to access server: 231", its pipe
//! busy - and transfers that had nothing to do with them failed too. So every
//! call of every copy of the plugin first takes one of [`SLOTS`] slots: a
//! file in the temporary folder, locked for as long as the call runs. The
//! system lets go of the lock when the plugin ends, however it ends, so a
//! plugin kilna stopped holds no slot.

use std::fs::{File, OpenOptions, TryLockError};
use std::path::Path;
use std::time::Duration;

/// How many MEGAcmd clients may run at once.
pub const SLOTS: usize = 2;

/// How long a call waits before it looks for a free slot again.
const LOOK_AGAIN: Duration = Duration::from_millis(100);

/// A slot held: let go when dropped.
pub struct Slot {
    _held: Option<File>,
}

/// Take a slot, waiting for one to come free.
pub fn take() -> Slot {
    take_in(&std::env::temp_dir())
}

/// Take a slot among the lock files in `dir`. A folder where no slot can be
/// locked at all - none can be made there, or its disk locks nothing - lets
/// the call go without one: a limit that cannot be kept must not stop every
/// call.
fn take_in(dir: &Path) -> Slot {
    loop {
        let mut busy = false;
        for slot in 0..SLOTS {
            let path = dir.join(format!("kilna-plugin-mega-slot-{slot}.lock"));
            let Ok(file) = OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(false)
                .open(&path)
            else {
                continue;
            };
            match file.try_lock() {
                Ok(()) => return Slot { _held: Some(file) },
                Err(TryLockError::WouldBlock) => busy = true,
                Err(TryLockError::Error(_)) => {}
            }
        }
        if !busy {
            return Slot { _held: None };
        }
        std::thread::sleep(LOOK_AGAIN);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn a_third_call_waits_until_one_of_two_lets_go() {
        let dir =
            std::env::temp_dir().join(format!("kilna-plugin-mega-slots-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let first = take_in(&dir);
        let second = take_in(&dir);
        assert!(first._held.is_some() && second._held.is_some());

        let (said, heard) = mpsc::channel();
        let waiting = dir.clone();
        let third = std::thread::spawn(move || {
            let slot = take_in(&waiting);
            said.send(()).unwrap();
            slot
        });
        assert!(
            heard.recv_timeout(Duration::from_millis(400)).is_err(),
            "a third client ran beside two"
        );
        drop(first);
        heard
            .recv_timeout(Duration::from_secs(5))
            .expect("a slot let go is taken");
        drop(third.join().unwrap());
        drop(second);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_folder_that_holds_no_lock_lets_the_call_go() {
        let missing = std::env::temp_dir()
            .join("kilna-plugin-mega-no-such-folder")
            .join("deeper");
        let slot = take_in(&missing);
        assert!(slot._held.is_none());
    }
}
