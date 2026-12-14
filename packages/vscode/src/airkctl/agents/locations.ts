// SPDX-License-Identifier: Apache-2.0
export type Agent = 'codex' | 'claude' | 'copilot' | 'gemini' | 'antigravity' | 'cursor' | 'roo' | 'junie';

/** Project-relative files, in the native order (locations.rs PROJECT_FILES). */
export const PROJECT_FILES: readonly (readonly [Agent, readonly string[]])[] = [
    ['codex', ['.codex', 'config.toml']], ['claude', ['.mcp.json']], ['copilot', ['.vscode', 'mcp.json']],
    ['gemini', ['.gemini', 'settings.json']], ['antigravity', ['.agents', 'mcp_config.json']], ['cursor', ['.cursor', 'mcp.json']],
    ['roo', ['.roo', 'mcp.json']], ['junie', ['.junie', 'mcp', 'mcp.json']],
];
