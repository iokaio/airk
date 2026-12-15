// SPDX-License-Identifier: Apache-2.0
//! Explorer and Workbench evidence reads over the window session: each MCP
//! `tools/call` becomes `airk tools call <tool> --args <json> --output json`
//! with the reviewed selection named explicitly (plan §8.1 "All reads go
//! through the airk session"). `tools call` prints the unchanged MCP result
//! envelope, so the Explorer keeps the complete native result (read parity).
//! A read under the window search scope names no selection: while the window
//! holds a W4 grant the session reads it with `selection: Window` and
//! re-selects once on revision drift (contracts §3.7, Q4).
import type { AirkctlSession, InvokeResult } from './session';
import { MAX_INVOKE_ARG_BYTES, SessionError } from './session';
import type { LaunchSpec } from '../model';
import type { ReadRouteView } from '../explorerContracts';
import type { WindowSelection } from '../generated/i2';

/** The subset of the former MCP session the evidence client uses. */
export interface ToolTransport {
    request(method: 'tools/call', params: { name: string; arguments: Record<string, unknown> }, timeoutMs: number): Promise<unknown>;
    /** Exact public authority before dispatch; absence supplies no retry authority. */
    readScope?(): unknown;
    readonly closed: boolean;
    close(): void;
}
export class ToolCallError extends Error {
    constructor(readonly code: 'timeout' | 'overloaded' | 'rpc' | 'unavailable' | 'too_large' | 'service_restarted' | 'service_unavailable',
        message: string, readonly result?: InvokeResult) {
        super(message); this.name = 'ToolCallError';
    }
    get retryable(): boolean { return this.code === 'service_restarted' || this.code === 'service_unavailable'; }
}
/** The reviewed selection a read names. Exactly one form is sent; `window`
 * names none, so the read runs under the window's search scope. `open`
 * (U105) names indexes and index sets explicitly (`--index`/`--set`): the
 * service's open read path under local-user rules, which names no project
 * or session, so it takes precedence over every other form. */
export interface ToolSelection {
    readonly open?: { readonly indexes: readonly string[]; readonly sets: readonly string[] };
    readonly workspace?: string;
    readonly window?: boolean;
    readonly requireWindowScope?: WindowSelection;
    readonly requireWindowGrant?: string;
    readonly project?: string;
}
export function selectionArguments(selection: ToolSelection): string[] {
    if (selection.open) { return [...selection.open.indexes.flatMap(name => ['--index', name]), ...selection.open.sets.flatMap(name => ['--set', name])]; }
    if (selection.workspace) { return ['--workspace', selection.workspace]; }
    if (selection.window) {
        if (selection.requireWindowGrant) return ['--require-window-grant', selection.requireWindowGrant];
        return selection.requireWindowScope ? ['--require-window-scope', JSON.stringify(selection.requireWindowScope)] : [];
    }
    if (selection.project) { return ['--service-project', selection.project]; }
    return [];
}

/** The selection one evidence read names for its launch spec. A Workbench entry naming indexes and
 * index sets reads them explicitly (U105, `--index`/`--set`); the Workbench's window-scope entry always
 * reads under the window scope; ordinary Explorer and Workbench project entries read under it while granted, and otherwise name
 * its selected project (U77, §3.7). */
export function evidenceSelection(spec: LaunchSpec, client: 'airk-explorer' | 'airk-workbench', windowActive: boolean, route?: ReadRouteView): ToolSelection {
    if (spec.openSelection) { return { open: { indexes: [...spec.openSelection.indexes], sets: [...spec.openSelection.sets] } }; }
    if (route && ['checking', 'failed', 'not_readable'].includes(route.state)) {
        throw new ToolCallError('unavailable', route.message ?? 'AIRK is still checking the folders of this window, or could not read them. Try again.');
    }
    if (client === 'airk-workbench' && spec.windowScope?.grantAnchor) {
        return { window: true, requireWindowGrant: spec.windowScope.grantAnchor };
    }
    if (route?.state === 'workspace' && route.workspace) { return { workspace: route.workspace }; }
    if (spec.windowScope || windowActive) { return { window: true }; }
    return spec.service?.project ? { project: spec.service.project } : {};
}

const object = (value: unknown): Record<string, unknown> | undefined => value && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : undefined;
/** The native error code of a failed read: the `airk` error line, the
 * printed result's `error.code`, or the code in an MCP error envelope's text. */
export function readFailureCode(result: InvokeResult): string | undefined {
    if (result.error?.code) { return result.error.code; }
    let printed: Record<string, unknown> | undefined;
    try { printed = object(JSON.parse(result.stdout)); } catch { return undefined; }
    const direct = object(printed?.error)?.code ?? (printed?.isError === true ? undefined : printed?.code);
    if (typeof direct === 'string') { return direct; }
    const text = Array.isArray(printed?.content) ? (printed!.content as unknown[]).map(object).find(part => part?.type === 'text')?.text : undefined;
    if (typeof text !== 'string') { return undefined; }
    try { const body = object(JSON.parse(text)); const code = object(body?.error)?.code ?? body?.code; return typeof code === 'string' ? code : undefined; } catch { return undefined; }
}

export interface ToolSessionHooks {
    windowReadScope?(): unknown;
    serviceReadInterrupted?(): void;
    /** A read under the window scope failed with this native code (for example `scoped_read_unavailable`). */
    windowReadFailed?(code: string): void;
}

export class AirkctlToolSession implements ToolTransport {
    private stopped = false;
    private readonly aborts = new Set<AbortController>();
    /** `selection` is read per call: the window scope can be chosen or cleared while the transport lives. */
    constructor(private readonly session: AirkctlSession, private readonly selection: ToolSelection | (() => ToolSelection), private readonly hooks: ToolSessionHooks = {}) {}
    get closed(): boolean { return this.stopped || this.session.closed; }
    readScope(): unknown {
        try {
            const selected=typeof this.selection==='function'?this.selection():this.selection;
            return selected.window?this.hooks.windowReadScope?.():undefined;
        } catch { return undefined; } // Admission still reports its exact refusal in request().
    }
    close(): void { this.stopped = true; for (const abort of this.aborts) { abort.abort(); } this.aborts.clear(); }

    private interrupted(code: 'service_restarted' | 'service_unavailable', result?: InvokeResult): ToolCallError {
        try { this.hooks.serviceReadInterrupted?.(); } catch { /* Observers never change the read's outcome. */ }
        const message = code === 'service_restarted' ? 'AIRK Service restarted during the read.' : 'AIRK Service was unavailable during the read.';
        return new ToolCallError(code, `${message} Retry once the service is ready.`, result);
    }

    async request(_method: 'tools/call', params: { name: string; arguments: Record<string, unknown> }, timeoutMs: number): Promise<unknown> {
        if (this.closed) { throw new ToolCallError('unavailable', 'The evidence session was closed.'); }
        const args = JSON.stringify(params.arguments ?? {});
        if (Buffer.byteLength(args, 'utf8') > MAX_INVOKE_ARG_BYTES) {
            throw new ToolCallError('too_large', 'The tool arguments exceed the 32 KiB session argument budget.');
        }
        const selection = typeof this.selection === 'function' ? this.selection() : this.selection;
        const argv = ['tools', 'call', params.name, '--args', args, ...selectionArguments(selection), '--output', 'json'];
        const abort = new AbortController(); this.aborts.add(abort);
        let result: InvokeResult;
        try { result = await this.session.invoke(argv, { deadlineMs: timeoutMs, signal: abort.signal }); }
        catch (error) {
            if (error instanceof SessionError) {
                if (error.code === 'service_restarted' && error.retryable) { throw this.interrupted('service_restarted'); }
                if (error.code === 'session_deadline_exceeded') { throw new ToolCallError('timeout', 'The read did not finish before its deadline.'); }
                if (error.code === 'session_busy' || error.code === 'session_queue_full') { throw new ToolCallError('overloaded', error.code); }
            }
            throw new ToolCallError('unavailable', error instanceof Error ? error.message : String(error));
        } finally { this.aborts.delete(abort); }
        // Older CLIs report an automatic start refused by saved Stop as a failed
        // start. The read can be requested again after an external start. Keep
        // the original start outcome and its retry flag for diagnostics.
        if (result.class === 'service_missing' && (result.error?.code === 'service_start_failed' || result.error?.retryable)) {
            throw this.interrupted('service_unavailable', result);
        }
        // A refused read may also come back as an MCP error envelope on a success exit.
        if (selection.window && (result.class !== 'success' || /scoped_read_unavailable|window_scope_not_granted/.test(result.stdout))) {
            const code = readFailureCode(result);
            if (code) { try { this.hooks.windowReadFailed?.(code); } catch { /* Observers never change the read's outcome. */ } }
        }
        // A failed native read prints its complete result on stdout with exit 1 (contracts §3.3).
        if (result.class === 'success' || result.class === 'refused' && result.stdout.trim().startsWith('{')) {
            try { return JSON.parse(result.stdout); } catch { /* Fall through to the error line. */ }
        }
        const error = result.error;
        if (error?.retryable && /busy|overload|capacity/.test(error.code)) { throw new ToolCallError('overloaded', error.message, result); }
        throw new ToolCallError('rpc', error ? `${error.code}: ${error.message}` : `airk tools call exited with ${result.class}`, result);
    }
}
