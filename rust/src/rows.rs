use std::collections::HashMap;

use crate::{Layout, LayoutError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceObservation<'a> {
    pub path: &'a str,
    pub asset_id: &'a str,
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
    Conflict(String),
    DuplicateOf(&'a str),
}

#[derive(Debug, PartialEq, Eq)]
pub struct PlannedRow<'a> {
    pub source: SourceObservation<'a>,
    pub target: String,
    pub action: RowAction<'a>,
}

/// Assigns targets in source path order. The earliest path for each asset
/// owns its destination, and duplicates reuse that target without inspecting
/// the archive again, including when the first row reports a conflict.
///
/// The caller supplies the destination check. An error from that check is
/// retained on the conflicting row so later assets can still be planned.
pub fn assign_targets<'a>(
    layout: &Layout<'_>,
    mut observations: Vec<SourceObservation<'a>>,
    mut inspect: impl FnMut(&str, &str) -> Result<DestinationMatch, String>,
) -> Result<Vec<PlannedRow<'a>>, LayoutError> {
    observations.sort_by_key(|source| source.path);
    let mut rows: Vec<PlannedRow<'a>> = Vec::with_capacity(observations.len());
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
                Ok(DestinationMatch::Missing) => RowAction::Copy,
                Ok(DestinationMatch::SameContent) => RowAction::Reuse,
                Err(reason) => RowAction::Conflict(reason),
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
    Ok(rows)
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
        .map(|(path, asset_id)| SourceObservation { path, asset_id })
        .collect();
        let mut inspected = Vec::new();

        let rows = assign_targets(&layout, observations, |target, asset_id| {
            inspected.push(target.to_owned());
            if asset_id == copy {
                Ok(DestinationMatch::Missing)
            } else if asset_id == reuse {
                Ok(DestinationMatch::SameContent)
            } else {
                Err("existing content has a different digest".into())
            }
        })
        .unwrap();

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
        assert_eq!(
            rows[3].action,
            RowAction::Conflict("existing content has a different digest".into())
        );
        assert_eq!(rows[4].action, RowAction::DuplicateOf("c.mov"));
        assert_eq!(rows[4].target, rows[3].target);
        assert_eq!(
            inspected.iter().collect::<Vec<_>>(),
            [&rows[0].target, &rows[2].target, &rows[3].target]
        );
    }
}
