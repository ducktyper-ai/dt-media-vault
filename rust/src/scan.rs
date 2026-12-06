use std::ffi::OsStr;
use std::str;

use rustix::fd::{AsFd, BorrowedFd};
use rustix::fs::{self, AtFlags, Dir, FileType, Mode};

use crate::roots::{FileIdentity, DIRECTORY_FLAGS};
use crate::{hash_regular_file, AdmittedRoot, HashedFile, PlanIssue, MARKER};

const MAX_DEPTH: usize = 128;

#[derive(Debug, PartialEq, Eq)]
pub struct ScannedFile {
    pub path: String,
    pub file: HashedFile,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct SourceScan {
    pub files: Vec<ScannedFile>,
    pub issues: Vec<PlanIssue>,
    pub skipped: Vec<PlanIssue>,
}

/// Reads the admitted ingest tree in directory enumeration order.
/// Plan finalization applies the total byte limit before sorting observations.
pub fn scan_ingest(root: &AdmittedRoot<'_>) -> SourceScan {
    let mut scan = SourceScan::default();
    scan.walk(root.as_fd(), "", root.identity().device, 0);
    scan
}

impl SourceScan {
    fn issue(&mut self, path: String, reason: impl Into<String>) {
        self.issues.push(PlanIssue {
            path,
            reason: reason.into(),
        });
    }

    fn walk(&mut self, parent: BorrowedFd<'_>, prefix: &str, device: u64, depth: usize) {
        if depth > MAX_DEPTH {
            self.issue(prefix.into(), "directory depth exceeds plan limit");
            return;
        }

        let entries =
            match Dir::read_from(parent).and_then(|dir| dir.collect::<Result<Vec<_>, _>>()) {
                Ok(entries) => entries,
                Err(err) => {
                    self.issue(prefix.into(), format!("directory read failed: {err}"));
                    return;
                }
            };

        for entry in entries {
            let entry_name = entry.file_name();
            let bytes = entry_name.to_bytes();
            if matches!(bytes, b"." | b"..") || (prefix.is_empty() && bytes == MARKER.as_bytes()) {
                continue;
            }
            let name = str::from_utf8(bytes)
                .ok()
                .filter(|name| !name.contains(['\\', '\0', '\n', '\r']));
            let Some(name) = name else {
                self.issue(
                    relative_path(prefix, &display_name(bytes)),
                    "filename cannot be represented unambiguously in a plan",
                );
                continue;
            };
            let relative = relative_path(prefix, name);

            let info = match fs::statat(parent, entry_name, AtFlags::SYMLINK_NOFOLLOW) {
                Ok(info) => info,
                Err(err) => {
                    self.issue(relative, format!("file stat failed: {err}"));
                    continue;
                }
            };
            let identity = FileIdentity::from(info);
            if identity.device != device {
                self.issue(relative, "nested volume is outside the admitted root");
                continue;
            }

            match FileType::from_raw_mode(info.st_mode) {
                FileType::Directory => {
                    let child = match fs::openat(parent, entry_name, DIRECTORY_FLAGS, Mode::empty())
                    {
                        Ok(child) => child,
                        Err(err) => {
                            self.issue(relative, format!("directory open failed: {err}"));
                            continue;
                        }
                    };
                    if !fs::fstat(&child).is_ok_and(|opened| FileIdentity::from(opened) == identity)
                    {
                        self.issue(relative, "directory identity changed before scan");
                        continue;
                    }

                    self.walk(child.as_fd(), &relative, device, depth + 1);
                    if !fs::statat(parent, entry_name, AtFlags::SYMLINK_NOFOLLOW).is_ok_and(
                        |after| {
                            FileIdentity::from(after) == identity
                                && FileType::from_raw_mode(after.st_mode) == FileType::Directory
                        },
                    ) {
                        self.issue(relative, "directory identity changed during scan");
                    }
                }
                FileType::RegularFile if name == ".DS_Store" || name.starts_with("._") => {
                    self.skipped.push(PlanIssue {
                        path: relative,
                        reason: "macOS metadata file".into(),
                    });
                }
                FileType::RegularFile => match hash_regular_file(parent, OsStr::new(name), &info) {
                    Ok(file) => self.files.push(ScannedFile {
                        path: relative,
                        file,
                    }),
                    Err(err) => self.issue(relative, err.to_string()),
                },
                _ => self.issue(
                    relative,
                    "symlink or non-regular file is outside scan scope",
                ),
            }
        }
    }
}

fn relative_path(prefix: &str, name: &str) -> String {
    if prefix.is_empty() {
        name.into()
    } else {
        format!("{prefix}/{name}")
    }
}

fn display_name(bytes: &[u8]) -> String {
    let mut displayed = String::new();
    for chunk in bytes.utf8_chunks() {
        displayed.push_str(chunk.valid());
        // Go's JSON encoder emits one replacement character per invalid byte.
        for _ in chunk.invalid() {
            displayed.push('\u{fffd}');
        }
    }
    displayed
}

#[cfg(test)]
mod tests {
    use super::display_name;

    #[test]
    fn preserves_go_replacement_count_for_partial_utf8_sequences() {
        assert_eq!(display_name(b"a\xe2\x82z"), "a\u{fffd}\u{fffd}z");
    }
}
