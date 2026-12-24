//! One `clean` at a time.
//!
//! A scheduled run and one typed by hand would plan the same directories and then
//! report each other's work as failures. The lock is the system's, on an open
//! file, so a run that was killed leaves nothing to tidy.

use std::fs::File;
use std::path::Path;

/// Held until dropped.
pub enum Taken {
    /// `None` where no lock could be made. That is no reason not to clean.
    Ours(Option<File>),
    /// Another `clean` has it.
    Theirs,
}

pub fn take(dir: Option<&Path>) -> Taken {
    let file = dir.and_then(|dir| {
        std::fs::create_dir_all(dir).ok()?;
        let mut options = File::options();
        options.create(true).truncate(false).write(true);
        options.open(dir.join("clean.lock")).ok()
    });
    let Some(file) = file else {
        return Taken::Ours(None);
    };
    // Named in full: std has a method of this name past our MSRV.
    match fs4::fs_std::FileExt::try_lock_exclusive(&file) {
        Ok(true) => Taken::Ours(Some(file)),
        Ok(false) => Taken::Theirs,
        Err(_) => Taken::Ours(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_second_waits_for_the_first_to_be_gone() {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = dir.path().join("not/there/yet");
        let first = take(Some(&state));
        assert!(matches!(first, Taken::Ours(Some(_))));
        assert!(matches!(take(Some(&state)), Taken::Theirs));
        drop(first);
        // On Linux a process another test is starting has a copy of the file until it
        // execs, and the lock lives as long as that: gone in a moment, not at once.
        let since = std::time::Instant::now();
        while !matches!(take(Some(&state)), Taken::Ours(Some(_))) {
            assert!(since.elapsed().as_secs() < 5, "still held");
            std::thread::yield_now();
        }
        assert!(matches!(take(None), Taken::Ours(None)));
    }
}
