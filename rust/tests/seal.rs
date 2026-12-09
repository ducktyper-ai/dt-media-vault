use media_vault_planner::{
    plan_rows, seal_plan, DestinationMatch, Layout, PlanIssue, PlanMetadata, RootIdentity,
    SourceObservation,
};

fn metadata() -> PlanMetadata<'static> {
    PlanMetadata {
        ingest: RootIdentity {
            root_id: "ingest",
            device: 12,
            inode: u64::MAX,
        },
        archive: RootIdentity {
            root_id: "archive",
            device: 31,
            inode: 41,
        },
        recording_date: "2026-12-06",
        device_id: "",
        project_id: "proj<&>\u{2028}\u{2029}\\\"\t",
    }
}

#[test]
fn matches_go_v1_canonical_bytes_and_digest() {
    let asset = format!("blake3:{}", "a".repeat(64));
    let metadata = metadata();
    let layout = Layout::new(metadata.recording_date, metadata.device_id).unwrap();
    let observations = vec![
        SourceObservation {
            path: "z&.mov",
            asset_id: &asset,
            size_bytes: 3,
            inode: 29,
            modified_at: "2026-12-06T12:00:01Z",
        },
        SourceObservation {
            path: "A<é>.mov",
            asset_id: &asset,
            size_bytes: 3,
            inode: 23,
            modified_at: "2026-12-06T12:00:00.123Z",
        },
    ];
    let issues = vec![PlanIssue {
        path: "notes".into(),
        reason: "example <conflict>\u{2028}reason".into(),
    }];
    let skipped = vec![PlanIssue {
        path: ".DS_Store".into(),
        reason: "macOS metadata file".into(),
    }];
    let plan = plan_rows(&layout, observations, issues, skipped, |_, _| {
        Ok(DestinationMatch::Missing)
    })
    .unwrap();

    let sealed = seal_plan(&metadata, &plan).unwrap();
    let fixture = include_bytes!("fixtures/go-plan-v1.json");
    let expected_digest = "fbc5a36faaf94f4c9f1797122df3f19e6161345d76f0de9e26b779345debd9db";
    assert_eq!(sealed.canonical_json, fixture);
    assert_eq!(sealed.plan_sha256, expected_digest);
}

#[test]
fn encodes_empty_arrays_and_null_metadata() {
    let layout = Layout::new("", "").unwrap();
    let metadata = PlanMetadata {
        recording_date: "",
        project_id: "",
        ..metadata()
    };
    let plan = plan_rows(&layout, Vec::new(), Vec::new(), Vec::new(), |_, _| {
        panic!("an empty plan must not inspect the archive")
    })
    .unwrap();
    let sealed = seal_plan(&metadata, &plan).unwrap();
    let json: serde_json::Value = serde_json::from_slice(&sealed.canonical_json).unwrap();

    for key in ["recording_date", "device_id", "project_id"] {
        assert!(json.get(key).unwrap().is_null());
    }
    for key in ["rows", "issues", "skipped"] {
        assert_eq!(json[key].as_array().unwrap().len(), 0);
    }
    assert_eq!(json["complete"], false);
}
