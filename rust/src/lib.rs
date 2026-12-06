//! Pure archive planning rules shared with the Go planner during the port.

#[cfg(unix)]
mod file_hash;
#[cfg(unix)]
mod roots;
mod rows;
#[cfg(unix)]
mod scan;
mod seal;

#[cfg(unix)]
pub use file_hash::{hash_regular_file, HashedFile};
#[cfg(unix)]
pub use roots::{admit_roots, AdmittedRoot, RootSpec, MARKER};
pub use rows::{
    plan_rows, DestinationMatch, PlanIssue, PlannedRow, PlannedRows, RowAction, SourceObservation,
};

#[cfg(unix)]
pub use scan::{scan_ingest, ScannedFile, SourceScan};
pub use seal::{seal_plan, PlanMetadata, RootIdentity, SealedPlan};

use std::{error::Error, fmt};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutError {
    Date,
    Device,
    AssetId,
}

impl fmt::Display for LayoutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Date => "date must be YYYY-MM-DD",
            Self::Device => "device must be a safe lowercase identifier",
            Self::AssetId => "asset ID must be blake3:<64 lowercase hex digits>",
        })
    }
}

impl Error for LayoutError {}

/// Validated directory components for a proposed archive path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout<'a> {
    date: &'a str,
    device: &'a str,
}

impl<'a> Layout<'a> {
    pub fn new(date: &'a str, device: &'a str) -> Result<Self, LayoutError> {
        let date = if date.is_empty() {
            "undated"
        } else if valid_date(date) {
            date
        } else {
            return Err(LayoutError::Date);
        };

        let device = if device.is_empty() {
            "unknown-device"
        } else if device.len() <= 64
            && device != "."
            && device != ".."
            && device.bytes().all(|byte| safe_byte(byte) || byte == b'.')
        {
            device
        } else {
            return Err(LayoutError::Device);
        };
        Ok(Self { date, device })
    }

    /// Returns an archive-relative path without accessing the filesystem.
    pub fn target_path(&self, source: &str, asset_id: &str) -> Result<String, LayoutError> {
        let digest = asset_id
            .strip_prefix("blake3:")
            .filter(|digest| {
                digest.len() == 64
                    && digest
                        .bytes()
                        .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
            })
            .ok_or(LayoutError::AssetId)?;

        // Go's path.Base names an empty source ".".
        let name = if source.is_empty() {
            "."
        } else {
            source
                .trim_end_matches('/')
                .rsplit('/')
                .next()
                .unwrap_or_default()
        };
        // Go uses simple Unicode lowercase mappings before filtering to ASCII.
        let lower: String = name
            .chars()
            .map(|character| character.to_lowercase().next().unwrap_or(character))
            .collect();
        let (raw_stem, suffix) = match lower.rfind('.') {
            Some(index) => lower.split_at(index),
            None => (lower.as_str(), ""),
        };

        let mut portable = String::new();
        let mut in_replacement = false;
        for byte in raw_stem.bytes() {
            if safe_byte(byte) {
                portable.push(char::from(byte));
                in_replacement = false;
            } else if !in_replacement {
                portable.push('-');
                in_replacement = true;
            }
        }

        let stem = portable.trim_matches(['-', '_']);
        let stem = if stem.is_empty() {
            "asset"
        } else {
            &stem[..stem.len().min(72)]
        };
        let suffix = if suffix.len() <= 12 && suffix.trim_start_matches('.').bytes().all(safe_byte)
        {
            suffix
        } else {
            ""
        };
        Ok(format!(
            "Originals/{}/{}/{}--{}{}",
            self.device, self.date, stem, digest, suffix
        ))
    }
}

fn safe_byte(byte: u8) -> bool {
    byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'_' | b'-')
}

fn valid_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || !bytes[..4]
            .iter()
            .chain(&bytes[5..7])
            .chain(&bytes[8..])
            .all(u8::is_ascii_digit)
    {
        return false;
    }
    let decimal = |digits: &[u8]| {
        digits
            .iter()
            .fold(0u32, |value, digit| value * 10 + u32::from(digit - b'0'))
    };
    let year = decimal(&bytes[..4]);
    let month = decimal(&bytes[5..7]);
    let day = decimal(&bytes[8..]);
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let limit = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => 0,
    };
    (1..=limit).contains(&day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_go_archive_layout() {
        let digest = "a".repeat(64);
        for line in include_str!("../../testdata/archive-layout.tsv").lines() {
            let mut fields = line.split('\t');
            let source = fields.next().unwrap();
            let date = fields.next().unwrap();
            let device = fields.next().unwrap();
            let expected = fields.next().unwrap().replace("{digest}", &digest);
            assert_eq!(
                Layout::new(date, device)
                    .unwrap()
                    .target_path(source, &format!("blake3:{digest}"))
                    .unwrap(),
                expected,
                "{source}"
            );
        }
    }

    #[test]
    fn validates_layout_components_and_asset_id() {
        for date in [
            "1900-02-29",
            "2026-04-31",
            "2026-1-01",
            "2026-11-00",
            "é026-12-06",
        ] {
            assert_eq!(Layout::new(date, ""), Err(LayoutError::Date), "{date}");
        }
        for device in [".", "..", "CAM", "one/two", &"x".repeat(65)] {
            assert_eq!(
                Layout::new("", device),
                Err(LayoutError::Device),
                "{device}"
            );
        }
        let layout = Layout::new("", "").unwrap();
        for asset_id in [
            "sha256:abc".to_string(),
            format!("blake3:{}", "G".repeat(64)),
        ] {
            assert_eq!(
                layout.target_path("test.mov", &asset_id),
                Err(LayoutError::AssetId)
            );
        }
    }
}
