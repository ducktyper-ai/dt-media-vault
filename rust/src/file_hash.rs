use std::ffi::OsStr;
use std::fs::File;
use std::io::{self, Read};
use std::os::unix::ffi::OsStrExt;

use rustix::fd::BorrowedFd;
use rustix::fs::{self, AtFlags, FileType, Stat};

use crate::roots::{open_regular, FileIdentity};
use crate::rows::MAX_SAFE_BYTES;

#[derive(Debug, PartialEq, Eq)]
pub struct HashedFile {
    pub asset_id: String,
    pub size_bytes: u64,
    pub inode: u64,
    pub modified_seconds: i64,
    pub modified_nanoseconds: u32,
}

/// Hashes a single regular file relative to an open directory. The caller's
/// no-follow stat must still match the open descriptor and the directory entry.
#[allow(clippy::unnecessary_cast)]
pub fn hash_regular_file(
    parent: BorrowedFd<'_>,
    name: &OsStr,
    expected: &Stat,
) -> io::Result<HashedFile> {
    let bytes = name.as_bytes();
    if matches!(bytes, b"" | b"." | b"..") || bytes.contains(&b'/') || bytes.contains(&0) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "file name must be a single directory entry",
        ));
    }
    let size = u64::try_from(expected.st_size)
        .ok()
        .filter(|&size| size <= MAX_SAFE_BYTES)
        .filter(|_| FileType::from_raw_mode(expected.st_mode) == FileType::RegularFile)
        .ok_or_else(|| io::Error::other("file is not a supported regular input"))?;
    if expected.st_ctime == 0 && expected.st_ctime_nsec == 0 {
        return Err(io::Error::other(
            "filesystem did not report file change time",
        ));
    }

    let (fd, opened) = open_regular(parent, name, expected)?;
    if !same_snapshot(expected, &opened) {
        return Err(io::Error::other(
            "file identity or change metadata changed before hashing",
        ));
    }

    let mut file = File::from(fd);
    let mut hash = blake3::Hasher::new();
    hash.update_reader((&mut file).take(size + 1))?;
    if hash.count() != size
        || !fs::fstat(&file).is_ok_and(|after| same_snapshot(expected, &after))
        || !fs::statat(parent, name, AtFlags::SYMLINK_NOFOLLOW)
            .is_ok_and(|after| same_snapshot(expected, &after))
    {
        return Err(io::Error::other(
            "file identity or change metadata changed while hashing",
        ));
    }

    Ok(HashedFile {
        asset_id: format!("blake3:{}", hash.finalize()),
        size_bytes: size,
        inode: FileIdentity::from(opened).inode,
        modified_seconds: opened.st_mtime as i64,
        modified_nanoseconds: opened.st_mtime_nsec as u32,
    })
}

fn same_snapshot(first: &Stat, second: &Stat) -> bool {
    FileIdentity::from(*first) == FileIdentity::from(*second)
        && first.st_mode == second.st_mode
        && first.st_size == second.st_size
        && first.st_mtime == second.st_mtime
        && first.st_mtime_nsec == second.st_mtime_nsec
        && first.st_ctime == second.st_ctime
        && first.st_ctime_nsec == second.st_ctime_nsec
}
