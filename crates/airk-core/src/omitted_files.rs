// SPDX-License-Identifier: Apache-2.0
//! Files that indexing leaves out of one source root because of their format.
//!
//! A root with no [`OmittedFiles`] has not been examined, which differs from a
//! root examined and found to omit nothing. A file that the folder's own rules
//! exclude is never counted or named. Counts are complete. Paths are a bounded
//! sample, so a format may hold more files than paths.
use crate::index_catalog::relative_path;
use anyhow::ensure;
use serde::{Deserialize, Deserializer, Serialize, de::Error as _};

/// Distinct extensions, per source root. Files with any further extension count
/// under `""`.
pub const MAX_OMITTED_FORMATS: usize = 64;
/// Named files, per format.
pub const MAX_OMITTED_PATHS: usize = 64;
/// All named paths together, per source root.
pub const MAX_OMITTED_PATH_BYTES: usize = 256 * 1024;
const MAX_EXTENSION_BYTES: usize = 16;

/// Binary document formats that no adapter reads (judged by name in setup preview).
pub const OMITTED_DOCUMENT_EXTENSIONS: &[&str] = &[
    "doc", "docm", "dot", "dotm", "dotx", "epub", "odp", "ods", "odt", "pdf", "pot", "potm",
    "potx", "pps", "ppsm", "ppsx", "ppt", "pptm", "xls", "xlsb", "xlsm", "xlt", "xltm", "xltx",
];

/// Formats that are never plain text (binary documents, images, audio, video,
/// archives, programs/libraries/databases, and fonts). Every other omitted file
/// may be non-UTF-8 text, so status surfaces advise saving it as UTF-8 if it is
/// a text file. Sorted lowercase ASCII; kept equal to `KNOWN_BINARY_EXTENSIONS`
/// in `packages/admin/src/omissions.ts`.
pub const KNOWN_BINARY_EXTENSIONS: &[&str] = &[
    "7z", "a", "aac", "aif", "aiff", "apk", "app", "avi", "avif", "bmp", "bz2", "cab", "class",
    "cur", "deb", "dll", "dmg", "doc", "docm", "docx", "dot", "dotm", "dotx", "dylib", "ear",
    "eot", "epub", "exe", "flac", "flv", "gif", "gz", "heic", "heif", "ico", "iso", "jar", "jpeg",
    "jpg", "jxl", "lib", "lz4", "m4a", "m4v", "mid", "midi", "mkv", "mov", "mp3", "mp4", "mpeg",
    "mpg", "msi", "o", "odp", "ods", "odt", "oga", "ogg", "opus", "otf", "pdb", "pdf", "png",
    "pot", "potm", "potx", "pps", "ppsm", "ppsx", "ppt", "pptm", "pptx", "psd", "pyc", "pyo",
    "rar", "rpm", "so", "sqlite", "sqlite3", "tar", "tgz", "tif", "tiff", "ttc", "ttf", "vsix",
    "war", "wasm", "wav", "webm", "webp", "whl", "wma", "wmv", "woff", "woff2", "xls", "xlsb",
    "xlsm", "xlsx", "xlt", "xltm", "xltx", "xz", "zip", "zst",
];

/// Whether `extension` (without leading dot) is a known non-text binary format.
pub fn is_known_binary_extension(extension: &str) -> bool {
    !extension.is_empty()
        && KNOWN_BINARY_EXTENSIONS
            .binary_search(&extension.to_ascii_lowercase().as_str())
            .is_ok()
}

/// `extension` is lowercase and has no dot. `""` means no usable extension, or
/// one beyond [`MAX_OMITTED_FORMATS`]. `paths` are relative to the source root.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OmittedFormat {
    pub extension: String,
    pub files: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub paths: Vec<String>,
}

/// `formats` ascend by extension with no repeats, and each `paths` ascends. Each
/// sampled path is in its extension's named row if that row exists. The unnamed
/// row holds paths without a usable extension and, when all 64 named rows are
/// occupied, paths whose extensions have no named row. No path occurs in two rows.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OmittedFiles {
    #[serde(deserialize_with = "formats")]
    pub formats: Vec<OmittedFormat>,
}

impl OmittedFiles {
    pub fn files(&self) -> u64 {
        self.formats
            .iter()
            .fold(0, |sum, format| sum.saturating_add(format.files))
    }

    /// Count one file, and name it while the bounds allow. The first files
    /// recorded are the ones named.
    pub fn record(&mut self, path: &str) {
        let mut wanted = extension(path);
        let found = |formats: &[OmittedFormat], wanted: &str| {
            formats.binary_search_by(|format| format.extension.as_str().cmp(wanted))
        };
        let mut position = found(&self.formats, &wanted);
        let named = self.formats.iter().filter(|f| !f.extension.is_empty());
        if position.is_err() && !wanted.is_empty() && named.count() >= MAX_OMITTED_FORMATS {
            wanted.clear();
            position = found(&self.formats, &wanted);
        }
        let position = position.unwrap_or_else(|position| {
            self.formats.insert(
                position,
                OmittedFormat {
                    extension: wanted,
                    files: 0,
                    paths: Vec::new(),
                },
            );
            position
        });
        let held: usize = self.path_bytes();
        let format = &mut self.formats[position];
        format.files = format.files.saturating_add(1);
        if format.paths.len() < MAX_OMITTED_PATHS
            && held.saturating_add(path.len()) <= MAX_OMITTED_PATH_BYTES
            && relative_path(path, false).is_ok()
            && let Err(place) = format
                .paths
                .binary_search_by(|held| held.as_str().cmp(path))
        {
            format.paths.insert(place, path.to_owned());
        }
    }

    fn path_bytes(&self) -> usize {
        self.formats
            .iter()
            .flat_map(|format| &format.paths)
            .map(String::len)
            .sum()
    }
}

/// The lowercase extension that a file is reported under.
pub fn extension(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.rsplit_once('.')
        .filter(|(stem, extension)| {
            !stem.is_empty()
                && (1..=MAX_EXTENSION_BYTES).contains(&extension.len())
                && extension.bytes().all(|byte| byte.is_ascii_alphanumeric())
        })
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .unwrap_or_default()
}

fn formats<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<OmittedFormat>, D::Error> {
    let rows = OmittedFiles {
        formats: Vec::deserialize(deserializer)?,
    };
    checked(&rows).map_err(D::Error::custom)?;
    Ok(rows.formats)
}

fn checked(rows: &OmittedFiles) -> anyhow::Result<()> {
    let named = rows.formats.iter().filter(|f| !f.extension.is_empty());
    ensure!(
        named.count() <= MAX_OMITTED_FORMATS && rows.path_bytes() <= MAX_OMITTED_PATH_BYTES,
        "too many omitted file rows"
    );
    ensure!(
        rows.formats
            .windows(2)
            .all(|pair| pair[0].extension < pair[1].extension),
        "omitted formats must ascend by extension"
    );
    for format in &rows.formats {
        ensure!(
            format.extension.len() <= MAX_EXTENSION_BYTES
                && format
                    .extension
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit()),
            "invalid omitted format extension"
        );
        ensure!(
            format.files >= 1
                && format.paths.len() <= MAX_OMITTED_PATHS
                && format.paths.len() as u64 <= format.files,
            "invalid omitted file count"
        );
        ensure!(
            format.paths.windows(2).all(|pair| pair[0] < pair[1]),
            "omitted paths must ascend with no repeats"
        );
        for path in &format.paths {
            relative_path(path, false)?;
            ensure!(
                holds(rows, format, &extension(path)),
                "an omitted path is under another format"
            );
        }
    }
    Ok(())
}

/// The `""` row also takes the extensions that a full table has no row for.
fn holds(rows: &OmittedFiles, format: &OmittedFormat, extension: &str) -> bool {
    format.extension == extension
        || format.extension.is_empty()
            && rows.formats.len() > MAX_OMITTED_FORMATS
            && rows.formats.iter().all(|row| row.extension != extension)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_counts_each_format_and_names_its_files() {
        let mut report = OmittedFiles::default();
        for path in [
            "b/Policy.PDF",
            "a/plan.pdf",
            "notes/old.doc",
            "bin/tool",
            ".hidden",
            "odd.na-me",
        ] {
            report.record(path);
        }
        assert_eq!(report.files(), 6);
        assert_eq!(
            serde_json::to_string(&report).unwrap(),
            concat!(
                r#"{"formats":[{"extension":"","files":3,"paths":[".hidden","bin/tool","odd.na-me"]},"#,
                r#"{"extension":"doc","files":1,"paths":["notes/old.doc"]},"#,
                r#"{"extension":"pdf","files":2,"paths":["a/plan.pdf","b/Policy.PDF"]}]}"#
            )
        );
    }

    #[test]
    fn counts_stay_complete_when_paths_reach_their_bound() {
        let mut report = OmittedFiles::default();
        for number in 0..70 {
            report.record(&format!("scan-{number:03}.pdf"));
        }
        assert_eq!(report.formats.len(), 1);
        assert_eq!(report.formats[0].files, 70);
        assert_eq!(report.formats[0].paths.len(), 64);
        assert_eq!(report.formats[0].paths[63], "scan-063.pdf");

        let mut long = OmittedFiles::default();
        let folder = "d".repeat(4000);
        for format in ["aa", "bb"] {
            for number in 0..40 {
                long.record(&format!("{folder}/{number:02}.{format}"));
            }
        }
        // 4,006 bytes each, and 65 of them fit in 262,144 bytes.
        assert_eq!(long.formats[0].paths.len(), 40);
        assert_eq!(long.formats[1].paths.len(), 25);
        assert_eq!(long.files(), 80);
    }

    #[test]
    fn formats_beyond_the_bound_share_the_unnamed_row() {
        let mut report = OmittedFiles::default();
        for number in 0..66 {
            report.record(&format!("file.x{number:02}"));
        }
        report.record("again.x00");
        assert_eq!(report.formats.len(), 65);
        assert_eq!(report.formats[0].extension, "");
        assert_eq!(report.formats[0].files, 2);
        assert_eq!(report.formats[0].paths, ["file.x64", "file.x65"]);
        assert_eq!(report.formats[1].extension, "x00");
        assert_eq!(report.formats[1].files, 2);
        let wire = serde_json::to_vec(&report).unwrap();
        assert_eq!(
            serde_json::from_slice::<OmittedFiles>(&wire).unwrap(),
            report
        );
    }

    /// 64 named rows, then the unnamed row with one path given by the caller.
    fn full_table(unnamed: &str) -> String {
        let named: Vec<_> = (0..64)
            .map(|number| format!(r#"{{"extension":"x{number:02}","files":1}}"#))
            .collect();
        format!(
            r#"{{"formats":[{{"extension":"","files":1,"paths":["{unnamed}"]}},{}]}}"#,
            named.join(",")
        )
    }

    #[test]
    fn the_unnamed_row_holds_only_extensions_without_a_row() {
        let decode = |text: String| serde_json::from_str::<OmittedFiles>(&text);
        assert_eq!(decode(full_table("file.x64")).unwrap().files(), 65);
        assert!(decode(full_table("file.x00")).is_err());
        assert!(decode(full_table("tool")).is_ok());
    }

    #[test]
    fn stored_rows_outside_the_stated_form_are_refused() {
        let decode = |text: &str| serde_json::from_str::<OmittedFiles>(text);
        assert_eq!(
            decode(r#"{"formats":[]}"#).unwrap(),
            OmittedFiles::default()
        );
        for refused in [
            "{}",
            r#"{"formats":null}"#,
            r#"{"formats":[],"more":1}"#,
            r#"{"formats":[{"extension":"PDF","files":1}]}"#,
            r#"{"formats":[{"extension":"pdf","files":0}]}"#,
            r#"{"formats":[{"extension":"pdf","files":1},{"extension":"doc","files":1}]}"#,
            r#"{"formats":[{"extension":"pdf","files":1},{"extension":"pdf","files":1}]}"#,
            r#"{"formats":[{"extension":"pdf","files":1,"paths":["a.pdf","b.pdf"]}]}"#,
            r#"{"formats":[{"extension":"pdf","files":2,"paths":["b.pdf","a.pdf"]}]}"#,
            r#"{"formats":[{"extension":"pdf","files":1,"paths":["../a.pdf"]}]}"#,
            // A path under another format, and one path in two rows.
            r#"{"formats":[{"extension":"pdf","files":1,"paths":["a.doc"]}]}"#,
            r#"{"formats":[{"extension":"pdf","files":1,"paths":["tool"]}]}"#,
            r#"{"formats":[{"extension":"doc","files":1,"paths":["a.pdf"]},{"extension":"pdf","files":1,"paths":["a.pdf"]}]}"#,
            r#"{"formats":[{"extension":"","files":1,"paths":["a.pdf"]},{"extension":"pdf","files":1,"paths":["a.pdf"]}]}"#,
            // Only a full table sends a named extension to the unnamed row.
            r#"{"formats":[{"extension":"","files":1,"paths":["a.pdf"]}]}"#,
        ] {
            assert!(decode(refused).is_err(), "{refused}");
        }
    }

    #[test]
    fn known_binary_extensions_are_sorted_unique_and_cover_omitted_documents() {
        assert!(
            KNOWN_BINARY_EXTENSIONS
                .windows(2)
                .all(|pair| pair[0] < pair[1]),
            "KNOWN_BINARY_EXTENSIONS must be strictly sorted"
        );
        for extension in OMITTED_DOCUMENT_EXTENSIONS {
            assert!(
                is_known_binary_extension(extension),
                "omitted document .{extension} must be in KNOWN_BINARY_EXTENSIONS"
            );
        }
        assert!(is_known_binary_extension("PDF"));
        assert!(!is_known_binary_extension(""));
        assert!(!is_known_binary_extension("csv"));
        assert!(!is_known_binary_extension("reg"));
    }
}
