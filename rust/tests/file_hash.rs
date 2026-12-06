#![cfg(unix)]

use std::ffi::OsStr;
use std::fs::{self, File};
use std::os::unix::fs::symlink;

use media_vault_planner::hash_regular_file;
use rustix::fd::AsFd;
use rustix::fs::{statat, AtFlags};

#[test]
fn hashes_stable_file_bytes_and_retains_observed_identity() {
    let scratch = tempfile::tempdir().unwrap();
    let dir = File::open(scratch.path()).unwrap();
    let path = scratch.path().join("clip.mov");
    fs::write(&path, b"abc").unwrap();
    let name = OsStr::new("clip.mov");
    let before = statat(&dir, name, AtFlags::SYMLINK_NOFOLLOW).unwrap();

    let result = hash_regular_file(dir.as_fd(), name, &before).unwrap();

    assert_eq!(
        result.asset_id,
        "blake3:6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85"
    );
    assert_eq!(result.size_bytes, 3);
    assert_eq!(i128::from(result.inode), i128::from(before.st_ino));
    assert_eq!(
        i128::from(result.modified_seconds),
        i128::from(before.st_mtime)
    );
    assert_eq!(
        i128::from(result.modified_nanoseconds),
        i128::from(before.st_mtime_nsec)
    );
    assert_eq!(fs::read(path).unwrap(), b"abc");
}

#[test]
fn rejects_changed_files_and_unreported_change_time() {
    let scratch = tempfile::tempdir().unwrap();
    let dir = File::open(scratch.path()).unwrap();
    let path = scratch.path().join("clip.mov");
    fs::write(&path, b"abc").unwrap();
    let name = OsStr::new("clip.mov");
    let before = statat(&dir, name, AtFlags::SYMLINK_NOFOLLOW).unwrap();
    fs::write(&path, b"different bytes").unwrap();

    let error = hash_regular_file(dir.as_fd(), name, &before).unwrap_err();
    assert!(error.to_string().contains("changed before hashing"));
    let mut no_change_time = statat(&dir, name, AtFlags::SYMLINK_NOFOLLOW).unwrap();
    no_change_time.st_ctime = 0;
    no_change_time.st_ctime_nsec = 0;
    let error = hash_regular_file(dir.as_fd(), name, &no_change_time).unwrap_err();
    assert!(error
        .to_string()
        .contains("did not report file change time"));
}

#[test]
fn accepts_only_single_regular_entries() {
    let scratch = tempfile::tempdir().unwrap();
    let dir = File::open(scratch.path()).unwrap();
    fs::write(scratch.path().join("clip.mov"), b"abc").unwrap();
    symlink("clip.mov", scratch.path().join("alias")).unwrap();
    let name = OsStr::new("alias");
    let symlink_stat = statat(&dir, name, AtFlags::SYMLINK_NOFOLLOW).unwrap();

    let error = hash_regular_file(dir.as_fd(), name, &symlink_stat).unwrap_err();
    assert!(error.to_string().contains("not a supported regular input"));
    let error = hash_regular_file(dir.as_fd(), OsStr::new("sub/file"), &symlink_stat).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
}
