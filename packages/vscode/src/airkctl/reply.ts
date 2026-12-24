// SPDX-License-Identifier: Apache-2.0
//! The `airk.cli/1` document that a public command writes with `--json`. Its
//! types come from the Rust owner (crates/airkctl/src/contract/reply.rs); this
//! module only checks what types cannot express.
import type { CliError, CliReply, ExitClass } from '../generated/i2';
import { exitClass, MAX_ERROR_MESSAGE_CHARS } from './runner';

export const CLI_SCHEMA = 'airk.cli/1';

/** What one command did. `error` is present exactly when it did not succeed. */
export interface CommandResult {
    readonly exitCode: number | null; readonly class: ExitClass;
    /** The complete native document; on failure, only what the caller may see. */
    readonly data?: unknown;
    readonly error?: CliError;
}

const record = (value: unknown): value is Record<string, unknown> => !!value && typeof value === 'object' && !Array.isArray(value);
const text = (value: unknown) => typeof value === 'string' && value.length > 0 && [...value].length <= MAX_ERROR_MESSAGE_CHARS;
const optional = (value: unknown, valid: (value: unknown) => boolean) => value === undefined || value === null || valid(value);

function errorValid(value: unknown): value is CliError {
    return record(value) && typeof value.code === 'string' && /^[a-z0-9_]{1,128}$/.test(value.code) && typeof value.retryable === 'boolean'
        && typeof value.message === 'string' && [...value.message].length <= MAX_ERROR_MESSAGE_CHARS
        && optional(value.hint, text) && optional(value.job_id, text) && optional(value.request_id, text)
        && optional(value.retry_after_ms, item => Number.isSafeInteger(item) && (item as number) >= 0);
}
/** Decode one document. Members this build does not know are ignored; a broken one is refused. */
export function decodeReply(stdout: string): CliReply | undefined {
    let value: unknown;
    try { value = JSON.parse(stdout); } catch { return undefined; }
    if (!record(value) || value.schema !== CLI_SCHEMA || typeof value.command !== 'string' || typeof value.ok !== 'boolean') { return undefined; }
    const failed = value.error !== undefined && value.error !== null;
    if (value.ok === failed || (value.ok ? value.data === undefined || value.data === null : !errorValid(value.error))) { return undefined; }
    return value as unknown as CliReply;
}

/** The exit code gives the class and the document gives the rest. Neither alone proves a success. */
export function commandResult(exitCode: number | null, stdout: string, stopped?: 'timeout' | 'overflow'): CommandResult {
    const broken = (code: string, message: string): CommandResult => ({ exitCode, class: 'internal', error: { code, message, retryable: false } });
    if (stopped === 'timeout') { return broken('command_timeout', 'AIRK did not finish in time. Check its status before you try again.'); }
    if (stopped === 'overflow') { return broken('command_output_too_large', 'The AIRK reply was larger than this extension accepts.'); }
    const klass = exitClass(exitCode), reply = decodeReply(stdout);
    if (!reply) {
        // An older `airk` does not know `--json`, so its parser refuses the command line.
        return klass === 'usage' ? { exitCode, class: klass, error: { code: 'usage', message: 'This AIRK does not accept the command.', retryable: false } }
            : broken('cli_reply_invalid', 'AIRK did not return a readable reply.');
    }
    if (reply.ok !== (klass === 'success')) { return broken('cli_reply_invalid', 'The AIRK reply and its exit code disagree.'); }
    return { exitCode, class: klass, ...(reply.data === undefined || reply.data === null ? {} : { data: reply.data }), ...(reply.error ? { error: reply.error } : {}) };
}

/** A command that did not succeed, with its complete result. */
export class CommandError extends Error {
    readonly error: CliError;
    constructor(readonly argv: readonly string[], readonly result: CommandResult) {
        const error = result.error ?? { code: result.class, message: `airk ${argv[0] ?? ''} ended with ${result.class}.`, retryable: false };
        super(error.message);
        this.name = 'CommandError'; this.error = error;
    }
    get code(): string { return this.error.code; }
    get retryable(): boolean { return this.error.retryable; }
}
