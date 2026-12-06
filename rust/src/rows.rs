use std::collections::HashMap;

use crate::{Layout, LayoutError};

const MAX_SAFE_BYTES: u64 = (1 << 53) - 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceObservation<'a> {
    pub path: &'a str,
    pub asset_id: &'a str,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DestinationMatch {
    Missing,
    SameContent,
}

#[derive(Debug, PartialEq, Eq)]
pub enum RowAction<'a> {
    Copy,
    Reuse,
    Conflict,
    DuplicateOf(&'a str),
}

#[derive(Debug, PartialEq, Eq)]
pub struct PlannedRow<'a> {
    pub source: SourceObservation<'a>,
    pub target: String,
    pub action: RowAction<'a>,
}

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct PlanIssue {
    pub path: String,
    pub reason: String,
}

#[derive(Debug, PartialEq, Eq)]
pub struct PlannedRows<'a> {
    pub rows: Vec<PlannedRow<'a>>,
    pub issues: Vec<PlanIssue>,
    pub skipped: Vec<PlanIssue>,
    pub source_bytes: u64,
    pub proposed_copy_bytes: u64,
    pub complete: bool,
}

/// Finalizes the observed rows and diagnostics. Apply the safe byte limit in
/// scan order, then assign destinations in source path order. Duplicates
/// reuse the first row's target without consulting the archive again.
pub fn plan_rows<'a>(
    layout: &Layout<'_>,
    mut observations: Vec<SourceObservation<'a>>,
    mut issues: Vec<PlanIssue>,
    mut skipped: Vec<PlanIssue>,
    mut inspect: impl FnMut(&str, &str) -> Result<DestinationMatch, String>,
) -> Result<PlannedRows<'a>, LayoutError> {
    let mut source_bytes = 0;
    observations.retain(|source| {
        let reason = if source.size_bytes > MAX_SAFE_BYTES {
            "file is not a supported regular input"
        } else if source.size_bytes > MAX_SAFE_BYTES - source_bytes {
            "total byte count exceeds the plan limit"
        } else {
            source_bytes += source.size_bytes;
            return true;
        };
        issues.push(PlanIssue {
            path: source.path.into(),
            reason: reason.into(),
        });
        false
    });

    observations.sort_by_key(|source| source.path);
    let mut rows: Vec<PlannedRow<'a>> = Vec::with_capacity(observations.len());
    let mut proposed_copy_bytes = 0;
    let mut first_by_asset: HashMap<&str, usize> = HashMap::new();

    for source in observations {
        let (target, action) = if let Some(&first_index) = first_by_asset.get(source.asset_id) {
            let first = &rows[first_index];
            (
                first.target.clone(),
                RowAction::DuplicateOf(first.source.path),
            )
        } else {
            let target = layout.target_path(source.path, source.asset_id)?;
            let action = match inspect(&target, source.asset_id) {
                Ok(DestinationMatch::Missing) => {
                    proposed_copy_bytes += source.size_bytes;
                    RowAction::Copy
                }
                Ok(DestinationMatch::SameContent) => RowAction::Reuse,
                Err(reason) => {
                    issues.push(PlanIssue {
                        path: target.clone(),
                        reason: format!("destination: {reason}"),
                    });
                    RowAction::Conflict
                }
            };
            first_by_asset.insert(source.asset_id, rows.len());
            (target, action)
        };
        rows.push(PlannedRow {
            source,
            target,
            action,
        });
    }
    issues.sort();
    skipped.sort();
    Ok(PlannedRows {
        complete: !rows.is_empty() && issues.is_empty(),
        rows,
        issues,
        skipped,
        source_bytes,
        proposed_copy_bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorts_paths_and_inspects_only_the_first_row_for_each_asset() {
        let copy = format!("blake3:{}", "a".repeat(64));
        let reuse = format!("blake3:{}", "b".repeat(64));
        let conflict = format!("blake3:{}", "c".repeat(64));
        let layout = Layout::new("2026-12-06", "cam-a").unwrap();
        let observations = [
            ("z.mov", conflict.as_str()),
            ("b.mov", reuse.as_str()),
            ("a.mov", copy.as_str()),
            ("c.mov", conflict.as_str()),
            ("A.mov", copy.as_str()),
        ]
        .into_iter()
        .map(|(path, asset_id)| SourceObservation {
            path,
            asset_id,
            size_bytes: 3,
        })
        .collect();
        let mut inspected = Vec::new();

        let planned = plan_rows(
            &layout,
            observations,
            Vec::new(),
            Vec::new(),
            |target, asset_id| {
                inspected.push(target.to_owned());
                if asset_id == copy {
                    Ok(DestinationMatch::Missing)
                } else if asset_id == reuse {
                    Ok(DestinationMatch::SameContent)
                } else {
                    Err("existing content has a different digest".into())
                }
            },
        )
        .unwrap();

        let rows = &planned.rows;
        assert_eq!(planned.source_bytes, 15);
        assert_eq!(planned.proposed_copy_bytes, 3);
        assert!(!planned.complete);
        assert_eq!(
            rows.iter().map(|row| row.source.path).collect::<Vec<_>>(),
            ["A.mov", "a.mov", "b.mov", "c.mov", "z.mov"]
        );
        assert_eq!(
            rows[0].target,
            format!("Originals/cam-a/2026-12-06/a--{}.mov", "a".repeat(64))
        );
        assert_eq!(rows[0].action, RowAction::Copy);
        assert_eq!(rows[1].action, RowAction::DuplicateOf("A.mov"));
        assert_eq!(rows[1].target, rows[0].target);
        assert_eq!(rows[2].action, RowAction::Reuse);
        assert_eq!(rows[3].action, RowAction::Conflict);
        assert_eq!(
            planned.issues,
            [PlanIssue {
                path: rows[3].target.clone(),
                reason: "destination: existing content has a different digest".into(),
            }]
        );
        assert_eq!(rows[4].action, RowAction::DuplicateOf("c.mov"));
        assert_eq!(rows[4].target, rows[3].target);
        assert_eq!(
            inspected.iter().collect::<Vec<_>>(),
            [&rows[0].target, &rows[2].target, &rows[3].target]
        );
    }

    #[test]
    fn applies_the_byte_limit_before_sorting_and_orders_diagnostics() {
        let asset = format!("blake3:{}", "a".repeat(64));
        let layout = Layout::new("", "").unwrap();
        let observations = vec![
            SourceObservation {
                path: "z.mov",
                asset_id: &asset,
                size_bytes: MAX_SAFE_BYTES,
            },
            SourceObservation {
                path: "a.mov",
                asset_id: &asset,
                size_bytes: 1,
            },
            SourceObservation {
                path: "bad.mov",
                asset_id: &asset,
                size_bytes: MAX_SAFE_BYTES + 1,
            },
        ];
        let issues = vec![
            PlanIssue {
                path: "c".into(),
                reason: "z".into(),
            },
            PlanIssue {
                path: "c".into(),
                reason: "a".into(),
            },
        ];
        let skipped = vec![
            PlanIssue {
                path: "z/.DS_Store".into(),
                reason: "macOS metadata file".into(),
            },
            PlanIssue {
                path: ".DS_Store".into(),
                reason: "macOS metadata file".into(),
            },
        ];
        let planned = plan_rows(&layout, observations, issues, skipped, |_, _| {
            Ok(DestinationMatch::Missing)
        })
        .unwrap();
        assert_eq!(planned.rows.len(), 1);
        assert_eq!(planned.rows[0].source.path, "z.mov");
        assert_eq!(planned.source_bytes, MAX_SAFE_BYTES);
        assert_eq!(planned.proposed_copy_bytes, MAX_SAFE_BYTES);
        assert!(!planned.complete);
        assert_eq!(
            planned
                .issues
                .iter()
                .map(|issue| (issue.path.as_str(), issue.reason.as_str()))
                .collect::<Vec<_>>(),
            [
                ("a.mov", "total byte count exceeds the plan limit"),
                ("bad.mov", "file is not a supported regular input"),
                ("c", "a"),
                ("c", "z"),
            ]
        );
        assert_eq!(planned.skipped[0].path, ".DS_Store");
    }

    #[test]
    fn requires_a_row_but_allows_skipped_files() {
        let asset = format!("blake3:{}", "a".repeat(64));
        let layout = Layout::new("", "").unwrap();
        let skipped = || {
            vec![PlanIssue {
                path: ".DS_Store".into(),
                reason: "macOS metadata file".into(),
            }]
        };
        let empty = plan_rows(&layout, Vec::new(), Vec::new(), skipped(), |_, _| {
            panic!("an empty plan must not inspect the archive")
        })
        .unwrap();
        assert!(!empty.complete);
        let observations = vec![SourceObservation {
            path: "a.mov",
            asset_id: &asset,
            size_bytes: 3,
        }];
        let planned = plan_rows(&layout, observations, Vec::new(), skipped(), |_, _| {
            Ok(DestinationMatch::SameContent)
        })
        .unwrap();
        assert!(planned.complete);
        assert_eq!(planned.proposed_copy_bytes, 0);
    }
}
