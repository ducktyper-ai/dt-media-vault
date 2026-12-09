use std::io::{self, Write};

use serde::{Serialize, Serializer};
use sha2::{Digest, Sha256};

use crate::{PlanIssue, PlannedRow, PlannedRows, RowAction};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct RootIdentity<'a> {
    pub root_id: &'a str,
    pub device: u64,
    pub inode: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlanMetadata<'a> {
    pub ingest: RootIdentity<'a>,
    pub archive: RootIdentity<'a>,
    pub recording_date: &'a str,
    pub device_id: &'a str,
    pub project_id: &'a str,
}

#[derive(Debug, PartialEq, Eq)]
pub struct SealedPlan {
    pub canonical_json: Vec<u8>,
    pub plan_sha256: String,
}

/// Encodes schema v1 in the Go planner's field order and hashes those bytes.
pub fn seal_plan(
    metadata: &PlanMetadata<'_>,
    planned: &PlannedRows<'_>,
) -> Result<SealedPlan, serde_json::Error> {
    let wire = WirePlan {
        schema_version: 1,
        ingest: metadata.ingest,
        archive: metadata.archive,
        recording_date: optional(metadata.recording_date),
        device_id: optional(metadata.device_id),
        project_id: optional(metadata.project_id),
        complete: planned.complete,
        source_bytes: planned.source_bytes,
        proposed_copy_bytes: planned.proposed_copy_bytes,
        rows: &planned.rows,
        issues: &planned.issues,
        skipped: &planned.skipped,
    };

    let mut canonical_json = Vec::new();
    wire.serialize(&mut serde_json::Serializer::with_formatter(
        &mut canonical_json,
        GoJson,
    ))?;
    let plan_sha256 = format!("{:x}", Sha256::digest(&canonical_json));
    Ok(SealedPlan {
        canonical_json,
        plan_sha256,
    })
}

fn optional(value: &str) -> Option<&str> {
    (!value.is_empty()).then_some(value)
}

#[derive(Serialize)]
struct WirePlan<'a> {
    schema_version: u8,
    ingest: RootIdentity<'a>,
    archive: RootIdentity<'a>,
    recording_date: Option<&'a str>,
    device_id: Option<&'a str>,
    project_id: Option<&'a str>,
    complete: bool,
    source_bytes: u64,
    proposed_copy_bytes: u64,
    rows: &'a [PlannedRow<'a>],
    issues: &'a [PlanIssue],
    skipped: &'a [PlanIssue],
}

impl Serialize for PlannedRow<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct WireRow<'a> {
            source_relative_path: &'a str,
            asset_id: &'a str,
            size_bytes: u64,
            source_inode: u64,
            modified_at: &'a str,
            archive_relative_path: &'a str,
            action: &'a str,
            #[serde(skip_serializing_if = "Option::is_none")]
            duplicate_of: Option<&'a str>,
        }

        let (action, duplicate_of) = match self.action {
            RowAction::Copy => ("copy", None),
            RowAction::Reuse => ("reuse", None),
            RowAction::Conflict => ("conflict", None),
            RowAction::DuplicateOf(path) => ("duplicate", (!path.is_empty()).then_some(path)),
        };
        WireRow {
            source_relative_path: self.source.path,
            asset_id: self.source.asset_id,
            size_bytes: self.source.size_bytes,
            source_inode: self.source.inode,
            modified_at: self.source.modified_at,
            archive_relative_path: &self.target,
            action,
            duplicate_of,
        }
        .serialize(serializer)
    }
}

// encoding/json.Marshal escapes these characters even inside valid UTF-8.
struct GoJson;

impl serde_json::ser::Formatter for GoJson {
    fn write_string_fragment<W: Write + ?Sized>(
        &mut self,
        writer: &mut W,
        fragment: &str,
    ) -> io::Result<()> {
        let mut start = 0;
        for (index, ch) in fragment.match_indices(['<', '>', '&', '\u{2028}', '\u{2029}']) {
            writer.write_all(&fragment.as_bytes()[start..index])?;
            writer.write_all(match ch {
                "<" => br"\u003c",
                ">" => br"\u003e",
                "&" => br"\u0026",
                "\u{2028}" => br"\u2028",
                _ => br"\u2029",
            })?;
            start = index + ch.len();
        }
        writer.write_all(&fragment.as_bytes()[start..])
    }
}
