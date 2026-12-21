// SPDX-License-Identifier: Apache-2.0
use serde::{Deserialize, Serialize};

#[derive(
    Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ClientFamily {
    Unknown,
    NativeScheduler,
    Cli,
    Vscode,
    ClaudeCode,
    Codex,
    Cursor,
    Gemini,
    Cline,
    Roo,
    Junie,
    CopilotCli,
    OpenCode,
    Kilo,
    AmazonQ,
    Windsurf,
    /// Historical VS Code evidence-session client. Kept last so
    /// existing variant ordering, and therefore report key order, is unchanged.
    Explorer,
    Workbench,
}

impl ClientFamily {
    /// Normalize informational labels; arbitrary client strings are never stored.
    pub fn from_label(label: &str) -> Self {
        match label.to_ascii_lowercase().as_str() {
            "cli" => Self::Cli,
            "vscode" => Self::Vscode,
            "claude" | "claude-code" | "claude_code" => Self::ClaudeCode,
            "codex" => Self::Codex,
            "cursor" => Self::Cursor,
            "gemini" => Self::Gemini,
            "cline" => Self::Cline,
            "roo" => Self::Roo,
            "junie" => Self::Junie,
            "copilot-cli" => Self::CopilotCli,
            "opencode" => Self::OpenCode,
            "kilo" => Self::Kilo,
            "amazon-q" => Self::AmazonQ,
            "windsurf" => Self::Windsurf,
            "airk-explorer" => Self::Explorer,
            "airk-workbench" => Self::Workbench,
            _ => Self::Unknown,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum UsageOperation {
    Changes,
    Search,
    ReadFile,
    ListFiles,
    Status,
    FileInfo,
    Outline,
    Symbols,
    Imports,
    DocumentFacts,
    References,
    Context,
    Capabilities,
    CodeFacts,
    Relationships,
    Coverage,
    Parse,
    /// `airk_covering_tests` (agent tools, `agent_assist/CONTRACT.md`). Appended last so the
    /// existing variants keep their order in reports.
    CoveringTests,
    /// `airk_find_code` and `airk_related_code`, the two agent tools (decisions A9 and A10).
    FindCode,
    RelatedCode,
    ReadDocument,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TokenizerAlgorithm {
    Utf8ByteBpeV1,
    HuggingFaceBpe,
    HuggingFaceWordPiece,
    HuggingFaceUnigram,
    HuggingFaceWordLevel,
    ClientReported,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct TokenizerIdentity {
    pub algorithm: TokenizerAlgorithm,
    /// Exact local definition identity, not a hash of any measured text.
    pub definition_sha256: String,
    pub model_revision_sha256: String,
}

#[cfg(test)]
mod tests {
    use super::ClientFamily;

    #[test]
    fn explorer_label_maps_to_its_own_family_without_changing_others() {
        assert_eq!(
            ClientFamily::from_label("airk-explorer"),
            ClientFamily::Explorer
        );
        assert_eq!(
            ClientFamily::from_label("AIRK-Explorer"),
            ClientFamily::Explorer
        );
        // Only the exact reserved label is accepted; a bare word stays unknown.
        assert_eq!(ClientFamily::from_label("explorer"), ClientFamily::Unknown);
        assert_eq!(ClientFamily::from_label("vscode"), ClientFamily::Vscode);
        assert_eq!(
            ClientFamily::from_label("claude-code"),
            ClientFamily::ClaudeCode
        );
        assert_eq!(
            serde_json::to_value(ClientFamily::Explorer).unwrap(),
            "explorer"
        );
        assert_eq!(
            serde_json::from_value::<ClientFamily>(serde_json::json!("explorer")).unwrap(),
            ClientFamily::Explorer
        );
        assert!(ClientFamily::Windsurf < ClientFamily::Explorer);
    }
}
