use std::ffi::OsStr;
use std::fs::File;
use std::io::{self, Read};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use rustix::fd::{AsFd, BorrowedFd, OwnedFd};
use rustix::fs::{self, AtFlags, FileType, Mode, OFlags, Stat};

use crate::{safe_byte, RootIdentity};

pub const MARKER: &str = ".media-vault-root";

pub(crate) const DIRECTORY_FLAGS: OFlags = OFlags::RDONLY
    .union(OFlags::DIRECTORY)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC);

const FILE_FLAGS: OFlags = OFlags::RDONLY
    .union(OFlags::NOFOLLOW)
    .union(OFlags::NONBLOCK)
    .union(OFlags::CLOEXEC);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RootSpec<'a> {
    pub path: &'a Path,
    pub id: &'a str,
    pub device: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FileIdentity {
    pub(crate) device: u64,
    pub(crate) inode: u64,
}

impl From<Stat> for FileIdentity {
    #[allow(clippy::unnecessary_cast)]
    fn from(stat: Stat) -> Self {
        // The native device and inode types vary by platform.
        Self {
            device: stat.st_dev as u64,
            inode: stat.st_ino as u64,
        }
    }
}

#[derive(Debug)]
pub struct AdmittedRoot<'a> {
    spec: RootSpec<'a>,
    directory: OwnedFd,
    ancestors: Vec<FileIdentity>,
    identity: RootIdentity<'a>,
}

impl<'a> AdmittedRoot<'a> {
    fn open(spec: RootSpec<'a>) -> io::Result<Self> {
        if spec.device == 0 || !valid_id(spec.id) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "root requires a valid ID and a nonzero admitted device",
            ));
        }

        let invalid_path = || {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "root path must be an absolute canonical directory below /",
            )
        };
        let path = spec.path.as_os_str().as_bytes();
        let relative = path.strip_prefix(b"/").ok_or_else(invalid_path)?;
        let parts = relative.split(|&byte| byte == b'/');
        if parts
            .clone()
            .any(|part| matches!(part, b"" | b"." | b"..") || part.contains(&0))
        {
            return Err(invalid_path());
        }

        let mut directory = fs::open("/", DIRECTORY_FLAGS, Mode::empty())?;
        let mut ancestors = Vec::new();

        for part in parts {
            directory =
                fs::openat(&directory, part, DIRECTORY_FLAGS, Mode::empty()).map_err(|err| {
                    io::Error::new(
                        io::Error::from(err).kind(),
                        format!("root {:?} unavailable: {err}", spec.id),
                    )
                })?;
            let stat = fs::fstat(&directory)?;
            ancestors.push(FileIdentity::from(stat));
        }

        let current = ancestors
            .last()
            .expect("a validated path below / has a component");
        if current.device != spec.device {
            return Err(io::Error::other(format!(
                "root {:?} unavailable: mounted device does not match",
                spec.id
            )));
        }
        verify_marker(&directory, &spec).map_err(|err| {
            io::Error::new(
                err.kind(),
                format!("root {:?} unavailable: marker: {err}", spec.id),
            )
        })?;

        let identity = RootIdentity {
            root_id: spec.id,
            device: current.device,
            inode: current.inode,
        };
        Ok(Self {
            spec,
            directory,
            ancestors,
            identity,
        })
    }

    pub fn identity(&self) -> RootIdentity<'a> {
        self.identity
    }

    /// Reopens the declared path and checks the full directory ancestry.
    pub fn recheck(&self) -> io::Result<()> {
        let current = Self::open(self.spec)?;
        if current.identity != self.identity || current.ancestors != self.ancestors {
            return Err(io::Error::other(format!(
                "root {:?} changed during planning",
                self.spec.id
            )));
        }
        Ok(())
    }
}

impl AsFd for AdmittedRoot<'_> {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.directory.as_fd()
    }
}

/// Opens the declared roots for read-only planning after checking identity,
/// marker contents, and disjoint ancestry.
pub fn admit_roots<'a>(
    ingest: RootSpec<'a>,
    archive: RootSpec<'a>,
) -> io::Result<(AdmittedRoot<'a>, AdmittedRoot<'a>)> {
    if ingest.id == archive.id {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "ingest and archive root IDs must differ",
        ));
    }

    let ingest = AdmittedRoot::open(ingest)?;
    let archive = AdmittedRoot::open(archive)?;
    if ingest.ancestors.contains(archive.ancestors.last().unwrap())
        || archive.ancestors.contains(ingest.ancestors.last().unwrap())
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "ingest and archive root directories must be disjoint",
        ));
    }
    Ok((ingest, archive))
}

fn valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id != "."
        && id != ".."
        && id.bytes().all(|byte| safe_byte(byte) || byte == b'.')
}

fn verify_marker(directory: &OwnedFd, spec: &RootSpec<'_>) -> io::Result<()> {
    let expected = fs::statat(directory, MARKER, AtFlags::SYMLINK_NOFOLLOW)?;
    let (marker, opened) = open_regular(directory.as_fd(), OsStr::new(MARKER), &expected)?;
    if FileIdentity::from(opened).device != spec.device {
        return Err(io::Error::other("marker device could not be verified"));
    }

    let mut bytes = Vec::new();
    File::from(marker).take(66).read_to_end(&mut bytes)?;
    if bytes != format!("{}\n", spec.id).as_bytes() {
        return Err(io::Error::other("marker does not match"));
    }
    Ok(())
}

pub(crate) fn open_regular(
    directory: BorrowedFd<'_>,
    name: &OsStr,
    expected: &Stat,
) -> io::Result<(OwnedFd, Stat)> {
    if FileType::from_raw_mode(expected.st_mode) != FileType::RegularFile {
        return Err(io::Error::other("expected a regular file"));
    }

    let file = fs::openat(directory, name, FILE_FLAGS, Mode::empty())?;
    let opened = fs::fstat(&file)?;
    if FileType::from_raw_mode(opened.st_mode) != FileType::RegularFile
        || FileIdentity::from(opened) != FileIdentity::from(*expected)
    {
        return Err(io::Error::other("file identity changed during open"));
    }
    Ok((file, opened))
}
