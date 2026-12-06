#![cfg(unix)]

use std::fs;
use std::os::unix::fs::{symlink, MetadataExt};
use std::path::{Path, PathBuf};

use media_vault_planner::{admit_roots, RootSpec, MARKER};

fn root(parent: &Path, id: &str) -> PathBuf {
    let path = parent.join(id);
    fs::create_dir(&path).unwrap();
    fs::write(path.join(MARKER), format!("{id}\n")).unwrap();
    path
}

fn spec<'a>(path: &'a Path, id: &'a str) -> RootSpec<'a> {
    RootSpec {
        path,
        id,
        device: fs::metadata(path).unwrap().dev(),
    }
}

#[test]
fn admits_siblings_and_pins_their_root_identities() {
    let scratch = tempfile::tempdir().unwrap();
    let parent = scratch.path().canonicalize().unwrap();
    let ingest = root(&parent, "ingest");
    let archive = root(&parent, "archive");
    let ingest_spec = spec(&ingest, "ingest");
    let archive_spec = spec(&archive, "archive");

    let (admitted_ingest, admitted_archive) = admit_roots(ingest_spec, archive_spec).unwrap();
    assert_eq!(admitted_ingest.identity().root_id, "ingest");
    assert_eq!(admitted_ingest.identity().device, ingest_spec.device);
    assert_eq!(
        admitted_ingest.identity().inode,
        fs::metadata(&ingest).unwrap().ino()
    );
    assert_eq!(admitted_archive.identity().root_id, "archive");
    admitted_ingest.recheck().unwrap();
    admitted_archive.recheck().unwrap();
    assert_eq!(fs::read(ingest.join(MARKER)).unwrap(), b"ingest\n");
    assert_eq!(fs::read(archive.join(MARKER)).unwrap(), b"archive\n");
}

#[test]
fn rejects_invalid_specs_bad_markers_and_symlink_ancestors() {
    let scratch = tempfile::tempdir().unwrap();
    let parent = scratch.path().canonicalize().unwrap();
    let ingest = root(&parent, "ingest");
    let archive = root(&parent, "archive");
    let ingest_spec = spec(&ingest, "ingest");
    let archive_spec = spec(&archive, "archive");

    let same_id = admit_roots(ingest_spec, ingest_spec).unwrap_err();
    assert!(same_id.to_string().contains("root IDs must differ"));
    let wrong_device = RootSpec {
        device: ingest_spec.device + 1,
        ..ingest_spec
    };
    assert!(admit_roots(wrong_device, archive_spec)
        .unwrap_err()
        .to_string()
        .contains("mounted device does not match"));

    let invalid_paths = [
        PathBuf::from("/"),
        PathBuf::from("ingest"),
        parent.join("./ingest"),
        parent.join("ingest/"),
    ];
    for path in &invalid_paths {
        let invalid = RootSpec {
            path,
            ..ingest_spec
        };
        assert!(admit_roots(invalid, archive_spec)
            .unwrap_err()
            .to_string()
            .contains("absolute canonical directory"));
    }

    let alias = parent.join("alias");
    symlink(&parent, &alias).unwrap();
    let linked_path = alias.join("ingest");
    let linked = RootSpec {
        path: &linked_path,
        ..ingest_spec
    };
    assert!(admit_roots(linked, archive_spec).is_err());

    let marker = ingest.join(MARKER);
    fs::write(&marker, b"ingest\nextra").unwrap();
    assert!(admit_roots(ingest_spec, archive_spec)
        .unwrap_err()
        .to_string()
        .contains("marker does not match"));
    fs::rename(&marker, ingest.join("stored-marker")).unwrap();
    symlink("stored-marker", marker).unwrap();
    assert!(admit_roots(ingest_spec, archive_spec)
        .unwrap_err()
        .to_string()
        .contains("expected a regular file"));
}

#[test]
fn rejects_nested_roots_and_rechecks_ancestry_even_if_the_root_inode_matches() {
    let scratch = tempfile::tempdir().unwrap();
    let parent = scratch.path().canonicalize().unwrap();
    let archive = root(&parent, "archive");
    let nested = root(&archive, "nested");
    let archive_spec = spec(&archive, "archive");
    assert!(admit_roots(spec(&nested, "nested"), archive_spec)
        .unwrap_err()
        .to_string()
        .contains("root directories must be disjoint"));

    let staging = parent.join("staging");
    fs::create_dir(&staging).unwrap();
    let ingest = root(&staging, "ingest");
    let (admitted, _) = admit_roots(spec(&ingest, "ingest"), archive_spec).unwrap();

    let previous = parent.join("previous");
    fs::rename(&staging, &previous).unwrap();
    fs::create_dir(&staging).unwrap();
    fs::rename(previous.join("ingest"), &ingest).unwrap();
    assert_eq!(
        fs::metadata(&ingest).unwrap().ino(),
        admitted.identity().inode
    );
    assert!(admitted
        .recheck()
        .unwrap_err()
        .to_string()
        .contains("changed during planning"));
}
