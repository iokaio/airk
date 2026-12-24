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
    Antigravity,
    Grok,
    /// AIRK's own connection test (`airk mcp test`). Any program can use its
    /// name, so its calls are counted under it and never left out.
    ConnectionTest,
}

impl ClientFamily {
    /// Normalize informational labels; arbitrary client strings are never stored.
    /// A label is what the program calls itself. It proves nothing about it.
    pub fn from_label(label: &str) -> Self {
        match label.to_ascii_lowercase().as_str() {
            "cli" => Self::Cli,
            "vscode" | "visual studio code" | "visual studio code - insiders" => Self::Vscode,
            "claude" | "claude-code" | "claude_code" => Self::ClaudeCode,
            "codex" | "codex-mcp-client" => Self::Codex,
            "cursor" | "cursor-vscode" => Self::Cursor,
            "gemini" | "gemini-cli-mcp-client" => Self::Gemini,
            "cline" => Self::Cline,
            "roo" | "roo code" => Self::Roo,
            "junie" => Self::Junie,
            "copilot-cli" => Self::CopilotCli,
            "opencode" => Self::OpenCode,
            "kilo" | "kilo code" => Self::Kilo,
            "amazon-q" => Self::AmazonQ,
            "windsurf" => Self::Windsurf,
            "airk-explorer" => Self::Explorer,
            "airk-workbench" => Self::Workbench,
            "antigravity" | "google antigravity" => Self::Antigravity,
            "grok" | "grok-cli" | "grok cli" => Self::Grok,
            crate::agent_clients::check::CLIENT => Self::ConnectionTest,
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

    /// `seen` says whether a run of that client has shown the label. The others
    /// come from what is known about it, and a wrong one shows as Other.
    #[test]
    fn each_client_label_names_one_family() {
        for (label, family, seen) in [
            ("claude-code", ClientFamily::ClaudeCode, false),
            ("codex-mcp-client", ClientFamily::Codex, false),
            ("cursor-vscode", ClientFamily::Cursor, false),
            ("gemini-cli-mcp-client", ClientFamily::Gemini, false),
            ("Visual Studio Code", ClientFamily::Vscode, false),
            ("Visual Studio Code - Insiders", ClientFamily::Vscode, false),
            ("Cline", ClientFamily::Cline, false),
            ("Roo Code", ClientFamily::Roo, false),
            ("Kilo Code", ClientFamily::Kilo, false),
            ("opencode", ClientFamily::OpenCode, false),
            ("antigravity", ClientFamily::Antigravity, false),
            ("grok-cli", ClientFamily::Grok, false),
            ("airk-connection-test", ClientFamily::ConnectionTest, true),
            // Only a whole label counts, so a longer name is no agent's.
            ("codex-mcp-client-2", ClientFamily::Unknown, true),
            ("C:/private/agent.exe", ClientFamily::Unknown, true),
            ("", ClientFamily::Unknown, true),
        ] {
            assert_eq!(ClientFamily::from_label(label), family, "{label} {seen}");
        }
    }
}
