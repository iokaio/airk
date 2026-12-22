// SPDX-License-Identifier: Apache-2.0
//! The Management page's narrow translation from I3 Agent setup to owner CLI
//! arguments. Settings, destinations and review identities belong to Rust.
import type { FailureEnvelope, SkillClient, SkillOperation, StartupChange, SuccessEnvelope } from './generated/i3';
type ApiResult = { kind: 'ok'; status: number; envelope: SuccessEnvelope }
    | { kind: 'failed'; status: number; envelope: FailureEnvelope }
    | { kind: 'no_session' };
import { CALLS } from './adminCalls';
import { SKILL_NAME_PATTERN } from './generated/skillName';
import type { CommandResult } from './airkctl/reply';
import { captureAdminBody } from './adminUiContract';

type Command = (args: readonly string[], timeout: number, signal?: AbortSignal) => Promise<CommandResult>;
type Invocation = {
    args: string[];
    preview?: true;
    apply?: string;
    confirm?: string;
};
const clients: readonly SkillClient[] = ['codex', 'claude', 'vscode', 'copilot', 'grok', 'antigravity'];
const own = (value: unknown): Record<string, unknown> | null =>
    value !== null && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : null;
function fields(row: Record<string, unknown>, ...names: string[]): boolean {
    return Object.keys(row).length === names.length && names.every(name => Object.hasOwn(row, name));
}
function client(value: unknown): value is SkillClient { return clients.some(name => name === value); }
const skillName = new RegExp(SKILL_NAME_PATTERN);
function skill(value: unknown): value is string { return typeof value === 'string' && skillName.exec(value)?.[0] === value; }
function id(value: unknown): value is string { return typeof value === 'string' && /^[a-z0-9_]{1,128}$/.test(value); }
function scope(value: unknown): value is string { return typeof value === 'string' && /^(?:idx|prj)_[a-f0-9]{32}$/.test(value); }
function change(value: unknown): value is StartupChange {
    const row = own(value);
    return row !== null && fields(row, 'setting', 'to') && (row.setting === 'login' || row.setting === 'keep_running') && typeof row.to === 'boolean';
}
function selection(value: unknown): string[] | null {
    const row = own(value);
    if (!row) return null;
    if (fields(row, 'kind') && (row.kind === 'all' || row.kind === 'recommended')) return [row.kind === 'all' ? '--all' : '--recommended'];
    return fields(row, 'kind', 'names') && row.kind === 'names' && Array.isArray(row.names)
        && row.names.length > 0 && row.names.length <= 64 && row.names.every(skill) ? row.names : null;
}

function skills(operation: string, row: Record<string, unknown>): Invocation | null {
    if (!client(row.client) || (row.shared !== undefined && typeof row.shared !== 'boolean')) return null;
    const shared = row.shared === true ? ['--shared'] : [];
    switch (operation) {
        case CALLS.skillsList:
            return fields(row, 'client', 'shared') ? { args: ['skills', 'list', '--client', row.client, ...shared] } : null;
        case CALLS.skillsCompare:
            return fields(row, 'client', 'shared', 'name') && skill(row.name) ? { args: ['skills', 'compare', row.client, row.name, ...shared] } : null;
    }
    const action = row.action as SkillOperation['action'];
    if (action !== 'install' && action !== 'update' && action !== 'remove') return null;
    const selected = selection(row.selection);
    if (!selected) return null;
    const args = ['skills', action, row.client, ...selected, ...shared];
    if (operation === CALLS.skillsPreview && fields(row, 'client', 'action', 'selection', 'shared')) return { args, preview: true };
    if (operation === CALLS.skillsApply && fields(row, 'client', 'action', 'selection', 'shared', 'request_id', 'confirm')
        && id(row.request_id) && (row.confirm === null || folderConfirmation(row.confirm))) {
        return { args, apply: row.request_id, ...(row.confirm === null ? {} : { confirm: row.confirm }) };
    }
    return null;
}
function folderConfirmation(value: unknown): value is string {
    return typeof value === 'string' && value.length > 0 && value.length <= 4096 && !value.includes('\0');
}

function invocation(operation: string, input: unknown): Invocation | null {
    const row = own(captureAdminBody(input)?.value);
    if (!row) return null;
    switch (operation) {
        case CALLS.skillsList: case CALLS.skillsCompare: case CALLS.skillsPreview: case CALLS.skillsApply:
            return skills(operation, row);
        case CALLS.agentsStatus: return fields(row) ? { args: ['mcp', 'status', '--setup'] } : null;
        case CALLS.agentsConfig: return fields(row, 'client', 'default') && client(row.client) && (row.default === null || scope(row.default))
            ? { args: ['mcp', 'config', row.client, '--setup', ...(row.default === null ? [] : ['--in', row.default])] } : null;
        case CALLS.agentsTest:
            return fields(row, 'client') && client(row.client) ? { args: ['mcp', 'test', row.client] } : null;
        case CALLS.agentsPreview: case CALLS.agentsApply: {
            const apply = operation === CALLS.agentsApply;
            if (!fields(row, 'client', 'action', 'default', ...(apply ? ['request_id'] : [])) || !client(row.client)) return null;
            if (row.action !== 'connect' && row.action !== 'disconnect') return null;
            if (row.action === 'connect' ? !scope(row.default) : row.default !== null) return null;
            const args = ['mcp', row.action, row.client, '--setup', ...(scope(row.default) ? ['--in', row.default] : [])];
            return apply ? id(row.request_id) ? { args, apply: row.request_id } : null : { args, preview: true };
        }
        case CALLS.startup: case CALLS.startupSet: {
            const args = ['service', 'settings', '--setup'];
            if (operation === CALLS.startup && fields(row)) return { args };
            const apply = operation === CALLS.startupSet;
            if (!fields(row, 'change', ...(apply ? ['request_id'] : [])) || !change(row.change)) return null;
            args.push(row.change.setting === 'login' ? '--login' : '--keep-running', row.change.to ? 'on' : 'off');
            return apply ? id(row.request_id) ? { args, apply: row.request_id } : null : { args, preview: true };
        }
        default: return null;
    }
}

function failed(code: string, message: string, retryable = false, status = 409): ApiResult {
    const native = message.trim() && message.trim() !== code ? { native: { message } } : {};
    return { kind: 'failed', status, envelope: { schema: 'airk-admin/1', ok: false,
        error: { code, class: status === 503 ? 'unavailable' : 'refused', retryable, ...native } } };
}
const unknown = (): ApiResult => failed('service_request_outcome_unknown',
    'AIRK could not confirm the change. Check what is saved before reviewing another change.', false, 503);

/** Only a preview delivered by this Management host can authorize a save.
 * Claims are one-use, scoped to the command and discarded when access ends. */
export class AgentSetupHost {
    private readonly reviews = new Map<string, { command: string; confirm: string | null }>();
    endAccess(): void { this.reviews.clear(); }

    async call(operation: string, body: unknown, run: Command, current: () => boolean, signal: AbortSignal): Promise<ApiResult> {
        const request = invocation(operation, body);
        if (!request) return failed('admin_ui_invalid_request', 'AIRK could not read this Agent setup request.');
        if (!current() || signal.aborted) return { kind: 'no_session' };
        const { apply, preview, confirm, args } = request, command = JSON.stringify(args);
        if (apply) {
            const review = this.reviews.get(apply);
            if (!review || review.command !== command || review.confirm !== (confirm ?? null)) {
                return failed('review_required', 'Review this change again before saving.');
            }
            this.reviews.delete(apply);
        }
        const argv = [...args, ...(preview ? ['--preview'] : apply ? ['--apply', apply] : []),
            ...(confirm === undefined ? [] : ['--confirm=' + confirm])];
        let result: CommandResult;
        try {
            result = await run(argv, operation === CALLS.agentsTest ? 50_000 : 60_000, apply ? undefined : signal);
        } catch {
            return apply ? unknown() : { kind: 'no_session' };
        }
        if (!apply && (!current() || signal.aborted)) return { kind: 'no_session' };
        const data = own(result.data);
        const report = operation === CALLS.agentsTest && Array.isArray(data?.stages) && typeof data.verified === 'boolean';
        const incomplete = operation === CALLS.skillsApply && result.error?.code === 'skills_incomplete' && Array.isArray(data?.results);
        if (result.class !== 'success' && !report && !incomplete) {
            const error = result.error;
            if (apply && (result.class === 'internal' || result.class === 'outcome_unknown') && error?.code !== 'client_edit_outcome_unknown') return unknown();
            if (error) return failed(error.code, error.message, error.retryable, error.code === 'client_edit_outcome_unknown' ? 503 : 409);
            return failed('admin_ui_invalid_reply', 'AIRK could not read the reply.');
        }
        if (!data) return failed('admin_ui_invalid_reply', 'AIRK could not read the reply.');
        if (preview) {
            const review = operation === CALLS.startup ? own(data.review) : data;
            if (!review || !id(review.request_id)) return failed('admin_ui_invalid_reply', 'AIRK did not return a review.');
            if (this.reviews.size >= 32) this.reviews.delete(this.reviews.keys().next().value!);
            this.reviews.set(review.request_id, { command, confirm: typeof review.confirm === 'string' ? review.confirm : null });
        }
        return { kind: 'ok', status: 200, envelope: { schema: 'airk-admin/1', ok: true, operation, result: data } };
    }
}
