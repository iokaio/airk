// SPDX-License-Identifier: Apache-2.0
//! Machine-readable read-input validation shared by native transports.

/// A missing optional control differs from an explicitly null wire value.
pub fn present_value<'de, D, T>(deserializer: D) -> std::result::Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

/// Optional narrowing of a project search. Resolution belongs to the native
/// owner of the selected reader and its published source map.
#[derive(
    Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
pub struct SearchNodeFilter {
    /// Exact indexed path, including its published alias for an additional root.
    #[serde(
        default,
        deserialize_with = "present_value",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String", length(min = 1, max = 4096), regex(pattern = r"\S"))]
    pub exact_path: Option<String>,
    /// Canonical source root in the selected scope.
    #[serde(
        default,
        deserialize_with = "present_value",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String", regex(pattern = "^src_[0-9a-f]{32}$"))]
    pub source_root_id: Option<crate::index_catalog::SourceRootId>,
}

impl SearchNodeFilter {
    pub fn validate(&self) -> anyhow::Result<()> {
        if let Some(path) = &self.exact_path {
            anyhow::ensure!(!path.trim().is_empty(), "invalid exact indexed path");
            crate::index_catalog::relative_path(path, false)?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub struct ReadArgumentError {
    pub code: &'static str,
    pub field: String,
    pub message: String,
}
impl ReadArgumentError {
    pub fn new(code: &'static str, field: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code,
            field: field.into(),
            message: message.into(),
        }
    }
    pub fn receipt(&self) -> serde_json::Value {
        let (field, field_truncated) = bounded(&self.field, 256);
        let (message, message_truncated) = bounded(&self.message, 1024);
        let mut body = serde_json::json!({"error":{"code":self.code,"field":field,
            "message":message,"retryable":false}});
        if field_truncated || message_truncated {
            body["error"]["details_truncated"] = true.into();
            body["error"]["field_truncated"] = field_truncated.into();
            body["error"]["message_truncated"] = message_truncated.into();
        }
        body
    }
}
/// A line range of a document source (one that is not read as UTF-8 text)
/// that spans more than one page, block, slide, table row or worksheet row.
/// Such a source is read one location at a time, so the request's arguments
/// are invalid for it: `invalid_arguments` on field `range`, never a failed
/// read.
pub fn crossed_document_locations() -> ReadArgumentError {
    ReadArgumentError::new(
        "invalid_arguments",
        "range",
        "range crosses document locations; request one page/block/slide at a time",
    )
}
fn bounded(value: &str, maximum: usize) -> (&str, bool) {
    let mut end = value.len().min(maximum);
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    (&value[..end], end < value.len())
}
impl std::fmt::Display for ReadArgumentError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (field, field_truncated) = bounded(&self.field, 256);
        let (message, message_truncated) = bounded(&self.message, 1024);
        write!(
            formatter,
            "{field}: {message}{}",
            if field_truncated || message_truncated {
                " [truncated]"
            } else {
                ""
            }
        )
    }
}
impl std::error::Error for ReadArgumentError {}
