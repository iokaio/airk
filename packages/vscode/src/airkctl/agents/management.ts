// SPDX-License-Identifier: Apache-2.0
import type { AgentManagementMessage } from '../../management/contracts';
import type { Airkctl } from '..';

export function isAgentManagementMessage(message: { readonly type: string }): message is AgentManagementMessage {
    return message.type.startsWith('agent-');
}

/** Use the verified owner one-shot for writes the framed session refuses. */
export function runAgentCommand(airkctl: Pick<Airkctl, 'oneShotJson' | 'session'>, argv: readonly string[], stdin?: string): Promise<unknown> {
    if (argv[0] === 'settings' && argv[1] === 'apply') {
        if (stdin === undefined) throw new Error('Missing reviewed agent settings request.');
        return airkctl.oneShotJson(argv, { input: stdin });
    }
    if (argv[0] === 'settings' && argv[1] === 'permission'
        || argv[0] === 'agents' && ['skills', 'sessions'].includes(argv[1])
        || argv[0] === 'workbench' && argv[1] === 'clients') return airkctl.oneShotJson(argv);
    return airkctl.session.json(argv);
}

export function parseAgentManagementMessage(row: Record<string, unknown>): AgentManagementMessage | undefined {
    const count = Object.keys(row).length;
    const isAgent = (value: unknown): value is import('../../generated/i2').AgentCli =>
        typeof value === 'string' && ['claude','codex','copilot','grok','agy','gemini'].includes(value);
    switch (row.type) {
        case 'agent-skills': case 'agent-level':
            if (count === 2 && isAgent(row.agent)) return { type: row.type, agent: row.agent };
            break;
        case 'agent-skill-change': {
            const v = object(row.change);
            if (count === 2 && v && Object.keys(v).length === 4 && isAgent(v.agent) && typeof v.skill === 'string'
                && /^airk-workbench-[a-z0-9-]{1,64}$/.test(v.skill) && typeof v.expected_revision === 'string' && /^[0-9a-f]{64}$/.test(v.expected_revision)
                && (v.action === 'install' || v.action === 'update' || v.action === 'remove' || v.action === 'restore'))
                return { type: row.type, change: { agent: v.agent, skill: v.skill, action: v.action, expected_revision: v.expected_revision } };
            break;
        }
        case 'agent-level-change': {
            const u = object(row.update), c = object(u?.change);
            if (count !== 2 || !u || !c || Object.keys(u).length !== 3 || !isAgent(u.agent)
                || typeof u.expected_revision !== 'string' || !/^(absent|[a-f0-9]{16})$/.test(u.expected_revision)) break;
            const change = c.action === 'save' && Object.keys(c).length === 2 && (c.level === 'full_access' || c.level === 'automatic' || c.level === 'ask_before_editing') ? { action: c.action, level: c.level } as const
                : Object.keys(c).length === 1 && (c.action === 'clear' || c.action === 'acknowledge_full_access' || c.action === 'revoke_full_access') ? { action: c.action } as const : undefined;
            if (change) return { type: row.type, update: { agent: u.agent, expected_revision: u.expected_revision, change } };
            break;
        }
        case 'agent-connect': {
            const reviewed = connectionReview(row.reviewed);
            if (count === 4 && reviewed && (row.client === 'claude' || row.client === 'codex' || row.client === 'vscode')
                && projectPath(row.project) && reviewed.folders.includes(row.project))
                return { type: row.type, client: row.client, project: row.project, reviewed };
            break;
        }
        case 'agent-manual':
            if (count === 3 && (row.client === 'claude' || row.client === 'codex' || row.client === 'vscode')
                && projectPath(row.project)) return { type: row.type, client: row.client, project: row.project };
            break;
        case 'agent-repair':
        case 'agent-disconnect': {
            const reviewed = connectionReview(row.reviewed);
            if (count === 2 && reviewed) return { type: row.type, reviewed };
            break;
        }
        case 'agent-clients':
            if (count === 1) return { type: row.type };
            break;
        case 'agent-hooks':
            if (count === 3 && (row.client === 'claude' || row.client === 'codex' || row.client === 'copilot')
                && (row.action === 'status' || row.action === 'install' || row.action === 'repair' || row.action === 'remove'))
                return { type: row.type, client: row.client, action: row.action };
            break;
        case 'agent-sessions': {
            if (typeof row.index !== 'string' || !/^idx_[0-9a-f]{32}$/.test(row.index)) break;
            const expected = 2 + Number(row.after !== undefined) + Number(row.session !== undefined) + Number(row.review !== undefined);
            if (count !== expected || (row.after !== undefined && (!nativeId(row.after) || row.session !== undefined))
                || (row.session !== undefined && !nativeId(row.session))
                || (row.review !== undefined && (!nativeId(row.review) || row.session === undefined))) break;
            return { type: row.type, index: row.index, after: row.after, session: row.session, review: row.review } as AgentManagementMessage;
        }
        case 'agent-silence':
            if (count === 2 && row.action === 'list') return { type: row.type, action: row.action };
            if (count === 3 && (row.action === 'add' || row.action === 'remove') && projectPath(row.project))
                return { type: row.type, action: row.action, project: row.project };
            break;
    }
    return undefined;
}

function connectionReview(value: unknown): import('../../management/pageState').AgentConnectionReviewScope | undefined {
    const row = object(value);
    if (!row || Object.keys(row).some(key => key !== 'folders' && key !== 'installation')
        || !Array.isArray(row.folders) || !row.folders.length || !row.folders.every(projectPath)
        || (row.installation !== undefined && (typeof row.installation !== 'string' || !row.installation || row.installation.length > 128))) return;
    return { folders: row.folders, ...(row.installation === undefined ? {} : { installation: row.installation }) };
}

function nativeId(value: unknown): value is string {
    return typeof value === 'string' && /^[0-9a-f]{32}$/.test(value) && /[1-9a-f]/.test(value);
}

function projectPath(value: unknown): value is string {
    return typeof value === 'string' && value.length > 0 && value.length <= 4096;
}

/** The editor and the direct CLI send the same request bytes to the owner pipe. */
export function settingsApplyInput(body: unknown): string {
    const outer = object(body);
    const action = object(outer?.agent_settings_apply);
    const request = object(action?.request);
    if (!outer || !action || !request || Object.keys(outer).length !== 1 || Object.keys(action).length !== 1
        || typeof request.expected_revision !== 'string' || !/^(absent|[0-9a-f]{16})$/.test(request.expected_revision))
        throw new Error('Agent policy changes require the exact native request and the revision that was read.');
    return JSON.stringify(request);
}

function object(value: unknown): Record<string, unknown> | undefined {
    return value && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : undefined;
}

export function agentManagementConfirmation(message: AgentManagementMessage): string | undefined {
    switch (message.type) {
        case 'agent-level-change': return message.update.change.action === 'acknowledge_full_access'
            ? 'Full access lets the agent edit files and run commands without asking. Acknowledge this risk?' : undefined;
        case 'agent-repair': return 'Repair AIRK entries in the open workspace?';
        case 'agent-hooks': return message.action === 'status' ? undefined : `Run ${message.action} on ${message.client} user-level AIRK hooks?`;
        case 'agent-silence': return message.action === 'list' ? undefined
            : `Change AIRK hook silence for ${message.project}?`;
        default: return undefined;
    }
}
