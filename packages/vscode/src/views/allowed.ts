// SPDX-License-Identifier: Apache-2.0
//! What each view may send, in one table, and the check of every field that the
//! host uses itself. An evidence or tree request passes unread, because the
//! service checks it. AdminUiHost checks the envelope of an Admin call.
import { OPERATIONS } from '../adminUiContract';
import { CALLS } from '../adminCalls';
import { SKILL_CLIENTS } from '../generated/skillName';
import { SETUP_ACTIONS } from '../setup/view';
import { APPEARANCES, type Action, type Ask, type ViewMessage, type ViewName, type ViewState } from './protocol';

interface Allowed {
    readonly messages: readonly ViewMessage['type'][];
    readonly asks: readonly Ask['kind'][];
    readonly actions: readonly Action['kind'][];
    /** Admin operations, by their names in packages/admin/src/operations.ts. */
    readonly operations: ReadonlySet<string>;
}
const named = (...names: string[]): ReadonlySet<string> => new Set(names.map(name => {
    const operation = CALLS[name];
    if (operation === undefined) { throw new Error(`No Admin operation is named ${name}.`); }
    return operation;
}));
const ALWAYS = ['ready', 'do', 'admin.session', 'admin.call'] as const;
/** The step that helps while the service cannot answer, and the setup page. */
const SERVICE = ['check', 'start', 'trust', 'enable-native', 'admin'] as const;
export const ALLOWED: Readonly<Record<ViewName, Allowed>> = {
    folders: {
        messages: ALWAYS, asks: [], actions: [...SERVICE, 'appearance', 'workbench'],
        operations: named('catalogPage', 'indexStatus', 'indexProgress', 'indexWatchState', 'policyStatus'),
    },
    /** Its reads, a refresh and a saved group. */
    workbench: {
        messages: [...ALWAYS, 'ask', 'cancel'], asks: ['evidence', 'tree', 'expression', 'open-original', 'copy'], actions: [...SERVICE, 'appearance', 'preferences', 'setup-log'],
        operations: named('catalogPage', 'catalogPreview', 'catalogApply', 'jobsEnqueue', 'jobsGet', 'jobsCancel', 'indexProgress'),
    },
    admin: {
        messages: [...ALWAYS, 'ask', 'cancel'], asks: ['copy', 'save', 'agent-setup', 'open-agent-file', 'workspace-folders'],
        actions: [...SERVICE, 'appearance', 'workbench', 'update-extension', 'setup-open', 'setup-review', 'setup-approve', 'setup-guide', 'setup-log', 'setup-later'],
        operations: OPERATIONS,
    },
};

/** The session as a view gets it. The prepared actions of the window stay with the view that can run them. */
export function sessionFor(view: ViewName, session: unknown): unknown {
    const row = record(session);
    return row && { ...row, pending: Array.isArray(row.pending) ? row.pending.filter(item => ALLOWED[view].operations.has(String(record(item)?.operation))) : row.pending };
}

type Rec = Record<string, unknown>;
export const record = (value: unknown): Rec | null => value !== null && typeof value === 'object' && !Array.isArray(value) ? value as Rec : null;
/** An object with exactly these members. */
const exact = (value: unknown, ...members: string[]): Rec | null => {
    const row = record(value);
    return row && Object.keys(row).length === members.length && members.every(name => Object.hasOwn(row, name)) ? row : null;
};
const text = (value: unknown, limit = 256): value is string => typeof value === 'string' && value !== '' && value.length <= limit;
const one = <T>(value: unknown, of: readonly T[]): boolean => (of as readonly unknown[]).includes(value);

/** A folder or a group by its name. The pages open the Workbench with nothing else. */
function openingAllowed(value: unknown): boolean {
    const base = exact(exact(value, 'base')?.base, 'kind', 'name');
    return value === null || base?.kind === 'named' && text(base.name, 4096);
}
function shortcutAllowed(value: unknown): boolean {
    const kind = record(value)?.kind;
    return kind === 'named' ? text(exact(value, 'kind', 'name')?.name) : (kind === 'automatic' || kind === 'none') && exact(value, 'kind') !== null;
}
/** A cited place, as `original_locator` of crates/airk-core/src/evidence_report.rs accepts it. Null: the citation names the whole file. */
function placeAllowed(value: unknown): boolean {
    if (value === null) { return true; }
    const [tag] = Object.keys(record(value) ?? {}), inner = exact(value, tag)?.[tag], count = (item: unknown, most = Number.MAX_SAFE_INTEGER) => Number.isSafeInteger(item) && (item as number) > 0 && (item as number) <= most;
    switch (tag) {
        case 'Lines': { const row = exact(inner, 'start', 'end'); return count(row?.start) && count(row?.end) && (row!.start as number) <= (row!.end as number); }
        case 'Block': case 'Slide': return count(exact(inner, 'number')?.number);
        case 'TableRow': { const row = exact(inner, 'table', 'row'); return count(row?.table) && count(row?.row); }
        case 'WorksheetRow': { const row = exact(inner, 'sheet', 'row'); return text(row?.sheet) && row!.sheet.trim() !== '' && !row!.sheet.includes('\0') && count(row?.row, 1_048_576); }
        // The place inside a script or a notebook has no selector, so the host reads the file and uses no field of it.
        case 'Mapped': return one(record(exact(inner, 'region')?.region)?.kind, ['embedded', 'notebook_cell']);
        default: return false;
    }
}
function askAllowed(view: ViewName, value: unknown): boolean {
    const kind = record(value)?.kind as Ask['kind'];
    if (!one(kind, ALLOWED[view].asks)) { return false; }
    switch (kind) {
        case 'evidence': case 'tree': case 'expression': return record(exact(value, 'kind', 'request')?.request) !== null;
        case 'copy': return typeof exact(value, 'kind', 'text')?.text === 'string';
        case 'open-agent-file': return one(exact(value, 'kind', 'client')?.client, SKILL_CLIENTS);
        case 'workspace-folders': return exact(value, 'kind') !== null;
        case 'agent-setup': {
            const row = exact(value, 'kind', 'operation', 'body');
            return text(row?.operation, 64) && record(row?.body) !== null;
        }
        case 'save': { const row = exact(value, 'kind', 'name', 'text'); return text(row?.name) && typeof row?.text === 'string'; }
        case 'open-original': {
            const row = exact(value, 'kind', 'at', 'location', 'shown'), at = exact(row?.at, 'index_id', 'source_root_id', 'path'), shown = exact(row?.shown, 'base', 'locations', 'context');
            return text(at?.index_id) && text(at?.source_root_id) && text(at?.path, 4096) && row !== null && placeAllowed(row.location)
                && record(shown?.base) !== null && record(shown?.locations) !== null && record(shown?.context) !== null;
        }
        default: return false;
    }
}
function actionAllowed(view: ViewName, value: unknown, state: ViewState): boolean {
    const kind = record(value)?.kind as Action['kind'];
    if (!one(kind, ALLOWED[view].actions)) { return false; }
    switch (kind) {
        case 'appearance': return one(exact(value, 'kind', 'value')?.value, APPEARANCES);
        case 'preferences': return record(exact(value, 'kind', 'value')?.value) !== null;
        case 'admin': { const path = exact(value, 'kind', 'path')?.path; return text(path) && /^\/admin(?:\/[a-z0-9_-][a-z0-9._-]*)*(?:#add)?$/.test(path); }
        case 'workbench': { const row = exact(value, 'kind', 'opening'); return row !== null && openingAllowed(row.opening); }
        case 'setup-approve': {
            const row = exact(value, 'kind', 'review', 'action', 'acknowledged') ?? exact(value, 'kind', 'review', 'action', 'acknowledged', 'shortcut');
            return text(row?.review) && one(row?.action, SETUP_ACTIONS) && typeof row?.acknowledged === 'boolean' && (!Object.hasOwn(row, 'shortcut') || shortcutAllowed(row.shortcut));
        }
        // It changes a setting of the user, so it needs the page that says so.
        case 'enable-native': return exact(value, 'kind') !== null && state.service.gate === 'native_execution_disabled';
        default: return exact(value, 'kind') !== null;
    }
}
/** The Workbench changes the catalog only to save a group, and starts no job but an index job. */
function callAllowed(view: ViewName, message: Rec): boolean {
    const operation = message.operation, body = record(record(message.payload)?.body);
    if (typeof operation !== 'string' || !ALLOWED[view].operations.has(operation)) { return false; }
    if (view !== 'workbench') { return true; }
    if (operation === CALLS.jobsEnqueue) { return record(body?.enqueue)?.kind === 'index'; }
    const change = operation === CALLS.catalogPreview ? record(body?.catalog_preview) : operation === CALLS.catalogApply ? record(record(body?.method)?.catalog_apply) : undefined;
    return change === undefined || one(record(record(change?.request)?.operation)?.operation, ['create_group', 'set_group_rules']);
}

/** The message, or null when this view may not send it. */
export function admitted(view: ViewName, value: unknown, state: ViewState): ViewMessage | null {
    const message = record(value), type = message?.type as ViewMessage['type'];
    if (!message || !one(type, ALLOWED[view].messages)) { return null; }
    const id = Number.isSafeInteger(message.id) && (message.id as number) > 0;
    const good = type === 'ready' ? exact(message, 'type') !== null
        : type === 'cancel' ? id && exact(message, 'type', 'id') !== null
        : type === 'ask' ? id && exact(message, 'type', 'id', 'ask') !== null && askAllowed(view, message.ask)
        : type === 'do' ? exact(message, 'type', 'action') !== null && actionAllowed(view, message.action, state)
        : type === 'admin.session' || callAllowed(view, message);
    return good ? message as unknown as ViewMessage : null;
}
