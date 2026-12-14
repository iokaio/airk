// SPDX-License-Identifier: Apache-2.0
export type Agent = 'codex' | 'claude' | 'copilot' | 'gemini' | 'antigravity' | 'cursor' | 'roo' | 'junie';

export function plainPath(value: string): string {
    if (value.slice(0, 8).toUpperCase() === '\\\\?\\UNC\\') { return '\\\\' + value.slice(8); }
    if (value.startsWith('\\\\?\\') && /^[A-Za-z]:/.test(value.slice(4, 6))) { return value.slice(4); }
    return value;
}
export function samePath(left: string, right: string, windows: boolean): boolean {
    const normal = (value: string) => { const plain = plainPath(value); return windows ? plain.replaceAll('/', '\\').toLowerCase() : plain; };
    return normal(left) === normal(right);
}

/** Project-relative files, in the native order (locations.rs PROJECT_FILES). */
export const PROJECT_FILES: readonly (readonly [Agent, readonly string[]])[] = [
    ['codex', ['.codex', 'config.toml']], ['claude', ['.mcp.json']], ['copilot', ['.vscode', 'mcp.json']],
    ['gemini', ['.gemini', 'settings.json']], ['antigravity', ['.agents', 'mcp_config.json']], ['cursor', ['.cursor', 'mcp.json']],
    ['roo', ['.roo', 'mcp.json']], ['junie', ['.junie', 'mcp', 'mcp.json']],
];
