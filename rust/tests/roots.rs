#![cfg(unix)]

use std::fs;
use std::os::unix::fs::{symlink, MetadataExt};
use std::path::{Path, PathBuf};

use media_vault_planner::{admit_roots, scan_ingest, RootSpec, MARKER};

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

#[test]
fn walks_nested_ingest_and_reports_excluded_names_and_metadata() {
    let scratch = tempfile::tempdir().unwrap();
    let parent = scratch.path().canonicalize().unwrap();
    let ingest = root(&parent, "ingest");
    let archive = root(&parent, "archive");
    let nested = ingest.join("shots-é");
    fs::create_dir(&nested).unwrap();
    fs::write(nested.join("clip.mov"), b"abc").unwrap();
    fs::write(nested.join(MARKER), b"ordinary nested file").unwrap();
    fs::write(ingest.join(".DS_Store"), b"metadata").unwrap();
    fs::write(nested.join("._clip.mov"), b"metadata").unwrap();
    fs::write(nested.join("bad\nname"), b"excluded").unwrap();
    symlink("shots-é", ingest.join("linked")).unwrap();

    let (root, _) = admit_roots(spec(&ingest, "ingest"), spec(&archive, "archive")).unwrap();
    let mut result = scan_ingest(&root);
    result.files.sort_by(|a, b| a.path.cmp(&b.path));
    result.issues.sort();
    result.skipped.sort();

    // Filesystems may preserve the name in their own Unicode normalization.
    let observed_directory = fs::read_dir(&ingest)
        .unwrap()
        .find_map(|entry| {
            let entry = entry.unwrap();
            entry
                .file_type()
                .unwrap()
                .is_dir()
                .then(|| entry.file_name())
        })
        .unwrap();
    let observed_directory = observed_directory.to_str().unwrap();
    assert_eq!(
        result
            .files
            .iter()
            .map(|file| file.path.clone())
            .collect::<Vec<_>>(),
        [
            format!("{observed_directory}/{MARKER}"),
            format!("{observed_directory}/clip.mov"),
        ]
    );
    let clip = &result.files[1].file;
    assert_eq!(
        clip.asset_id,
        "blake3:6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85"
    );
    assert_eq!(clip.size_bytes, 3);
    assert_eq!(result.issues.len(), 2);
    assert_eq!(result.issues[0].path, "linked");
    assert_eq!(
        result.issues[0].reason,
        "symlink or non-regular file is outside scan scope"
    );
    assert_eq!(
        result.issues[1].path,
        format!("{observed_directory}/bad\nname")
    );
    assert_eq!(
        result.issues[1].reason,
        "filename cannot be represented unambiguously in a plan"
    );
    assert_eq!(result.skipped.len(), 2);
    assert_eq!(result.skipped[0].path, ".DS_Store");
    assert_eq!(
        result.skipped[1].path,
        format!("{observed_directory}/._clip.mov")
    );
    assert_eq!(fs::read(nested.join("clip.mov")).unwrap(), b"abc");
    assert_eq!(fs::read_dir(&archive).unwrap().count(), 1);
    root.recheck().unwrap();
}

#[test]
fn stops_at_the_go_planner_depth_limit() {
    let scratch = tempfile::tempdir().unwrap();
    let parent = scratch.path().canonicalize().unwrap();
    let ingest = root(&parent, "ingest");
    let archive = root(&parent, "archive");
    let relative = vec!["d"; 129].join("/");
    let deep = ingest.join(&relative);
    fs::create_dir_all(&deep).unwrap();
    fs::write(deep.join("outside.mov"), b"outside depth").unwrap();

    let (root, _) = admit_roots(spec(&ingest, "ingest"), spec(&archive, "archive")).unwrap();
    let result = scan_ingest(&root);

    assert!(result.files.is_empty());
    assert_eq!(result.issues.len(), 1);
    assert_eq!(result.issues[0].path, relative);
    assert_eq!(
        result.issues[0].reason,
        "directory depth exceeds plan limit"
    );
}
