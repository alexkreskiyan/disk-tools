//! How much of a file no other file holds, where a volume lets files share blocks.
//!
//! An APFS clone reports its full size, and removing it frees only what was
//! written since. The volume counts a file's **private** bytes, and that count is
//! the only one that promises anything. The clone id does not: a clone written to
//! gets an id of its own and goes on holding the blocks it did not touch, so even
//! a plan with every file of one id may leave their blocks held.

use std::path::Path;

/// The bytes that go when this file alone goes, or `None` where nobody counts
/// them: another system, another file system, or a file that cannot be asked.
#[cfg(not(target_os = "macos"))]
pub(crate) fn private_size(_: &Path, _: u64) -> Option<u64> {
    None
}

/// The bytes of `allocated` that go when this file alone goes, or `None` where
/// nobody counts them: another file system, or a file that cannot be asked.
#[cfg(target_os = "macos")]
pub(crate) fn private_size(path: &Path, allocated: u64) -> Option<u64> {
    let asked = ask(path)?;
    // Where files cannot share, the answer is zeroes and not a refusal.
    if asked.clone_id == 0 {
        return None;
    }
    // The bytes of a compressed file lie outside what is counted as private. It
    // is unpacked by the first write, so its blocks are never shared in part.
    if asked.flags & libc::UF_COMPRESSED != 0 {
        return Some(if asked.clones > 1 { 0 } else { allocated });
    }
    Some(asked.private.min(allocated))
}

#[cfg(target_os = "macos")]
struct Asked {
    flags: u32,
    private: u64,
    clone_id: u64,
    clones: u32,
}

/// One call, one fixed answer: no pointer arithmetic, and the buffer is a struct
/// the kernel is told the size of.
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
fn ask(path: &Path) -> Option<Asked> {
    use std::ffi::CString;
    use std::mem::size_of;
    use std::os::unix::ffi::OsStrExt;

    /// Not in `libc`; from `sys/attr.h`.
    const ATTR_CMNEXT_CLONE_REFCNT: u32 = 0x1000;
    const WANTED: u32 =
        libc::ATTR_CMNEXT_PRIVATESIZE | libc::ATTR_CMNEXT_CLONEID | ATTR_CMNEXT_CLONE_REFCNT;

    /// In the order `getattrlist(2)` packs them, on four bytes.
    #[repr(C, packed(4))]
    struct Answer {
        length: u32,
        given: [u32; 5],
        flags: u32,
        private: i64,
        clone_id: u64,
        clones: u32,
    }

    let path = CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut wanted = libc::attrlist {
        bitmapcount: libc::ATTR_BIT_MAP_COUNT,
        reserved: 0,
        commonattr: libc::ATTR_CMN_RETURNED_ATTRS | libc::ATTR_CMN_FLAGS,
        volattr: 0,
        dirattr: 0,
        fileattr: 0,
        forkattr: WANTED,
    };
    let mut answer = Answer {
        length: 0,
        given: [0; 5],
        flags: 0,
        private: 0,
        clone_id: 0,
        clones: 0,
    };
    // SAFETY: `path` ends in a zero and outlives the call; the kernel reads one
    // `attrlist` and writes at most `size_of::<Answer>()` bytes into `answer`,
    // which is plain integers and valid whatever is written.
    let failed = unsafe {
        libc::getattrlist(
            path.as_ptr(),
            (&raw mut wanted).cast(),
            (&raw mut answer).cast(),
            size_of::<Answer>(),
            libc::FSOPT_ATTR_CMN_EXTENDED | libc::FSOPT_NOFOLLOW,
        )
    };
    // What is not given is not left blank but left out, which moves the rest.
    let whole = answer.length as usize == size_of::<Answer>() && answer.given[4] == WANTED;
    (failed == 0 && whole).then(|| Asked {
        flags: answer.flags,
        private: u64::try_from(answer.private).unwrap_or(0),
        clone_id: answer.clone_id,
        clones: answer.clones,
    })
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use std::fs::{self, File};
    use std::io::{Seek, SeekFrom, Write};
    use std::os::unix::fs::MetadataExt;
    use std::process::Command;

    const MB: u64 = 1024 * 1024;

    fn clone(from: &Path, to: &Path) {
        let done = Command::new("cp").arg("-c").args([from, to]).status();
        assert!(done.expect("cp").success());
    }

    fn private(path: &Path) -> Option<u64> {
        let allocated = fs::metadata(path).expect("stat").blocks() * 512;
        private_size(path, allocated)
    }

    /// The case that rules the clone id out as a promise: `a` and `b` are all the
    /// files of their id, and `c` still holds most of their blocks.
    #[test]
    fn a_clone_holds_only_what_was_written_since() {
        let dir = tempfile::tempdir().expect("tempdir");
        let [a, b, c] = ["a", "b", "c"].map(|name| dir.path().join(name));
        fs::write(&a, vec![7; 4 * MB as usize]).expect("write");
        File::open(&a).and_then(|it| it.sync_all()).expect("sync");
        assert_eq!(private(&a), Some(4 * MB), "nobody shares it yet");

        clone(&a, &b);
        clone(&a, &c);
        assert_eq!(private(&a), Some(0));

        let mut file = File::options().write(true).open(&c).expect("open");
        file.seek(SeekFrom::Start(0)).expect("seek");
        file.write_all(&vec![9; MB as usize]).expect("write");
        file.sync_all().expect("sync");
        assert_eq!(private(&c), Some(MB));
        assert_eq!(private(&a), Some(0));
        assert_eq!(private(&b), Some(0));
    }

    #[test]
    fn a_file_that_is_not_there_is_not_counted() {
        assert_eq!(private_size(Path::new("/no/such/file"), 1), None);
    }
}
