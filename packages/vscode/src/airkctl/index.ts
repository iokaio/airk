// SPDX-License-Identifier: Apache-2.0
//! The typed `airk` facade: the extension's only runtime channel to the AIRK
//! service and its only process starter. The views receive this facade; none of
//! them spawns, opens a pipe, socket or HTTP connection, or reads service
//! credentials or state.
import * as path from 'node:path';
import type { ServiceStatus } from '../generated/i2';
import { CommandError, commandResult, type CommandResult } from './reply';
import { airkctlEnvironment, exitClass, spawnBounded, splitErrorLine, type ProcessResult, type Spawner } from './runner';
import { AirkctlSession, SessionError, type SessionOptions } from './session';
import { deriveState, executable, waitingForService, type AirkctlState, type Failure, type Observations } from './states';
import { compatibility, EXTENSION_REQUIREMENTS, parseVersionDocument, VersionDocumentInvalid } from './version';
import { AirkctlVerifier, type Verification, type VerifyHost } from './verify';
import { decodeReplacementNotice, MAX_REPLACEMENT_NOTICE_BYTES, replacementNoticePath } from './install';

export { AirkctlSession } from './session';
export { CommandError, type CommandResult } from './reply';
export type { AirkctlState, Failure } from './states';

export interface AirkctlOptions {
    readonly clientVersion: string;
    readonly verifyHost: VerifyHost;
    readonly spawner?: Spawner;
    /** Workspace trust and the native-execution setting (the existing gate). */
    readonly gate: () => 'workspace_untrusted' | 'native_execution_disabled' | undefined;
    readonly session?: Omit<SessionOptions, 'clientVersion'>;
    readonly log?: (line: string) => void;
    /** Lifecycle timer interval; 0 turns the timer off (tests drive `poll`). Default 1 s. */
    readonly noticePollMs?: number;
    /** Unix milliseconds; tests inject a clock. */
    readonly now?: () => number;
}

const STATUS_POLL_MS = 5000;
const SERVICE_JOB_ADVISORY = 'A Windows job may stop AIRK when the program that started it closes, even with Keep running on.';

function publicReply(result: ProcessResult): CommandResult {
    return commandResult(result.exitCode, result.stdout.toString('utf8'), result.timedOut ? 'timeout' : result.overflow ? 'overflow' : undefined);
}

type VerifiedInstall = Verification & { state: 'verified' };

function sameInstallation(left: VerifiedInstall | undefined, right: VerifiedInstall): boolean {
    return left !== undefined && left.pointer.install_id === right.pointer.install_id
        && left.airkctl === right.airkctl && left.sha256 === right.sha256
        && left.record.version === right.record.version && left.identity === right.identity;
}

export class Airkctl {
    private readonly verifier: AirkctlVerifier;
    private readonly spawner: Spawner;
    private verified?: VerifiedInstall;
    private bindingEpoch = 0;
    private current: AirkctlState = { kind: 'checking' };
    private readonly listeners = new Set<(state: AirkctlState) => void>();
    private checking?: Promise<AirkctlState>;
    /** The program folder of the replacement notice in force, if any. */
    private replacing?: string;
    private noticeTimer?: ReturnType<typeof setInterval>;
    private polling?: Promise<void>;
    private nextStatusCheck = 0;
    private readInterrupted = false;
    private disposed = false;
    readonly session: AirkctlSession;

    constructor(private readonly options: AirkctlOptions) {
        this.verifier = new AirkctlVerifier(options.verifyHost);
        this.spawner = options.spawner ?? spawnBounded;
        this.session = new AirkctlSession({ ...options.session, clientVersion: options.clientVersion, contracts: EXTENSION_REQUIREMENTS.supported }, () => {
            this.requireConsent();
            if (this.replacing !== undefined) { throw new AirkctlUnavailable('updating'); }
            if (!executable(this.current)) { throw new AirkctlUnavailable(this.current.kind); }
        });
        this.session.onEvent(event => {
            if (event.kind === 'resync' && event.reason === 'service_restarted') this.noteReadInterruption();
        });
        const every = options.noticePollMs ?? 1000;
        if (every > 0) {
            this.noticeTimer = setInterval(() => {
                void this.poll().catch(error => this.options.log?.(`AIRK lifecycle check failed: ${String(error)}`));
            }, every);
            this.noticeTimer.unref?.();
        }
    }

    /** The replacement notice in force (I4 `replacing.json` beside the pointer), or undefined. */
    private async notice(): Promise<string | undefined> {
        const host = this.options.verifyHost;
        const file = replacementNoticePath(host.home, host.platform);
        try {
            const facts = await host.lstat(file);
            if (!facts || facts.kind !== 'file') { return undefined; }
            return decodeReplacementNotice(await host.read(file, MAX_REPLACEMENT_NOTICE_BYTES), (this.options.now ?? Date.now)()).program;
        } catch { return undefined; }
    }
    /**
     * Release airk during setup. Recheck local readiness after setup or when
     * a verified service is stopped or temporarily unavailable. Status cannot
     * start the service; an external start is observed through the same check.
     */
    poll(): Promise<void> {
        if (this.disposed) { return Promise.resolve(); }
        this.polling ??= (async () => {
            const program = await this.notice();
            if (this.disposed) { return; }
            if (program !== undefined && this.replacing === undefined) {
                this.replacing = program;
                this.options.log?.(`The AIRK installation is being updated (${program}); releasing airk.`);
                this.forget();
                this.publish({ extensionVersion: this.options.clientVersion, replacing: program });
            } else if (program === undefined && this.replacing !== undefined) {
                this.replacing = undefined;
                this.options.log?.('The AIRK update finished; reconnecting.');
                await this.check();
            } else if (program === undefined && (this.readInterrupted || waitingForService(this.current))) {
                const now = (this.options.now ?? Date.now)();
                if (now >= this.nextStatusCheck) {
                    this.nextStatusCheck = now + STATUS_POLL_MS;
                    this.readInterrupted = false;
                    await this.check();
                }
            }
        })().finally(() => { this.polling = undefined; });
        return this.polling;
    }
    /** A read lost service contact. The lifecycle timer will observe readiness without replaying it. */
    noteReadInterruption(): void { if (this.current.kind === 'ready') { this.readInterrupted = true; } }

    get state(): AirkctlState { return this.current; }

    /** The verified installation, after a successful check. */
    get installation(): (Verification & { state: 'verified' }) | undefined { return this.verified; }
    onDidChangeState(listener: (state: AirkctlState) => void): { dispose(): void } {
        this.listeners.add(listener); return { dispose: () => { this.listeners.delete(listener); } };
    }

    /** Re-run discovery: gate, verification, version handshake and service
     * status. On request ("Check again") and on bounded recovery. */
    check(): Promise<AirkctlState> {
        if (this.checking) return this.checking;
        this.checking = this.observe()
            .catch(error => {
                // Reacquire once if the canonical installation changed during the probe.
                if (error instanceof AirkctlUnavailable && error.reason === 'installation_changed') { return this.observe(); }
                throw error;
            })
            .catch(error => {
                // The notice appeared during this check: settle on `updating`.
                if (error instanceof AirkctlUnavailable && error.reason === 'updating') { return this.publish({ extensionVersion: this.options.clientVersion }); }
                if (error instanceof AirkctlUnavailable && error.reason === 'installation_changed') { return this.publish({ extensionVersion: this.options.clientVersion }); }
                if (error instanceof AirkctlUnavailable && (error.reason === 'workspace_untrusted' || error.reason === 'native_execution_disabled')) {
                    this.forget();
                    return this.publish({ extensionVersion: this.options.clientVersion, gate: error.reason });
                }
                throw error;
            })
            .finally(() => { this.checking = undefined; });
        return this.checking;
    }
    private async observe(): Promise<AirkctlState> {
        const observed: { -readonly [K in keyof Observations]: Observations[K] } = { extensionVersion: this.options.clientVersion };
        const gate = this.options.gate();
        if (gate) { this.forget(); return this.publish({ ...observed, gate }); }
        const replacing = await this.notice();
        if (replacing !== undefined) {
            this.replacing = replacing; this.forget();
            return this.publish({ ...observed, replacing });
        }
        this.replacing = undefined;
        const verification = await this.verifier.verify();
        this.requireConsent();
        observed.verification = verification;
        if (verification.state !== 'verified') { this.forget(); return this.publish(observed); }
        if (this.verified && !sameInstallation(this.verified, verification)) {
            this.forget();
            this.publish(observed);
        }
        this.verified = verification;
        const version = await this.run(['version'], 15_000);
        if (version.error) {
            // An `airk` that does not know `--json` is older than this extension needs.
            observed.version = version.class === 'usage' ? { older: verification.record.version } : { invalid: version.error.code };
            return this.publish(observed);
        }
        try {
            const document = parseVersionDocument(version.data);
            if (document.executable_sha256 && document.executable_sha256 !== verification.sha256) {
                observed.version = { invalid: 'version_document_digest_mismatch' };
                return this.publish(observed);
            }
            observed.version = { document, compatibility: compatibility(document) };
        } catch (error) {
            observed.version = { invalid: error instanceof VersionDocumentInvalid ? error.code : 'version_document_malformed' };
            return this.publish(observed);
        }
        // The reducer requests status only once it has a compatible, identified version.
        if (deriveState(observed).kind !== 'checking') { return this.publish(observed); }
        const status = await this.run(['service', 'status'], 15_000);
        if (!status.error) {
            observed.status = { value: status.data as ServiceStatus };
        } else if (status.class === 'service_missing' && ['service_unavailable', 'service_channel_disconnected'].includes(status.error.code)) {
            // process() fenced this probe to the canonical installation before and
            // after the command. Loss of contact can only establish stopped.
            observed.status = { value: { schema: 'airkctl-service-status/1',
                installation: { state: 'complete', install_id: verification.pointer.install_id }, service: { state: 'not_running' } } };
        } else {
            observed.status = { error: status.error };
        }
        return this.publish(observed);
    }
    private forget(): void { this.bindingEpoch++; this.verified = undefined; this.session.unbind(); }
    private publish(observed: Observations): AirkctlState {
        // A check that started before the notice appeared cannot clear it.
        const next = deriveState(this.replacing !== undefined && observed.replacing === undefined ? { ...observed, replacing: this.replacing } : observed);
        const prior = this.current;
        this.current = next;
        if (this.disposed) { return next; }
        const installation = observed.verification;
        if (executable(next) && installation?.state === 'verified') {
            this.session.bind({ path: installation.airkctl, sha256: installation.sha256, version: installation.record.version,
                installId: installation.pointer.install_id });
        } else if (this.session.verifiedImage()) {
            this.bindingEpoch++;
            this.session.unbind();
        }
        if (next.kind === 'stopped' && prior.kind === 'stopped' && next.version === prior.version) { return next; }
        if (next.kind === 'refused' && prior.kind === 'refused' && next.version === prior.version
            && JSON.stringify(next.error) === JSON.stringify(prior.error)) { return next; }
        for (const listener of [...this.listeners]) { try { listener(next); } catch { /* Listener failures stay local. */ } }
        return next;
    }

    /** One public command. The complete `airk.cli/1` result returns, also for a failure. */
    async command(argv: readonly string[], timeoutMs = 60_000, signal?: AbortSignal): Promise<CommandResult> {
        this.requireRunnable();
        return this.run(argv, timeoutMs, signal);
    }
    /** The `data` of a public command; a failure throws its complete result. */
    async data(argv: readonly string[], timeoutMs = 60_000): Promise<unknown> {
        const result = await this.command(argv, timeoutMs);
        if (result.error) { throw new CommandError(argv, result); }
        return result.data;
    }
    /** `service setup-receipt` is a private setup command: a bare document and one error line. */
    async setupReceipt(timeoutMs = 60_000): Promise<unknown> {
        this.requireRunnable();
        const argv = ['service', 'setup-receipt'], result = await this.process([...argv, '--output', 'json'], timeoutMs);
        const klass = result.timedOut || result.overflow ? 'internal' : exitClass(result.exitCode);
        if (klass === 'success') { try { return JSON.parse(result.stdout.toString('utf8')) as unknown; } catch { /* Reported below. */ } }
        const { stderr, error } = splitErrorLine(result.stderr.toString('utf8'));
        throw new CommandError(argv, { exitCode: result.exitCode, class: klass === 'success' ? 'internal' : klass, error: error
            ? { code: error.code, message: error.message, retryable: error.retryable }
            : { code: klass, message: stderr.slice(-4096) || 'AIRK did not report its setup receipt.', retryable: false } });
    }
    private requireRunnable(): void {
        this.requireConsent();
        if (this.replacing !== undefined) { throw new AirkctlUnavailable('updating'); }
        if (!executable(this.current)) { throw new AirkctlUnavailable(this.current.kind); }
    }
    private requireConsent(): void {
        if (this.disposed) { throw new AirkctlUnavailable('disposed'); }
        const gate = this.options.gate();
        if (gate) { throw new AirkctlUnavailable(gate); }
    }

    private async run(argv: readonly string[], timeoutMs: number, signal?: AbortSignal): Promise<CommandResult> {
        return publicReply(await this.process([...argv, '--json'], timeoutMs, signal));
    }
    /** Run the verified image, which is verified again (cached by file identity) before and after. */
    private async process(argv: readonly string[], timeoutMs: number, signal?: AbortSignal): Promise<ProcessResult> {
        this.requireConsent();
        if (this.replacing !== undefined) { throw new AirkctlUnavailable('updating'); }
        const expected = this.verified, epoch = this.bindingEpoch;
        const verification = await this.verifier.verify();
        this.requireConsent();
        if (this.replacing !== undefined) { throw new AirkctlUnavailable('updating'); }
        if (verification.state !== 'verified' || !sameInstallation(expected, verification) || this.bindingEpoch !== epoch) {
            this.installationChanged(epoch);
        }
        signal?.throwIfAborted();
        const result = await this.spawner(verification.airkctl, argv, {
            env: airkctlEnvironment(), cwd: path.dirname(verification.airkctl),
            timeoutMs, maxStdout: 16 * 1024 * 1024, maxStderr: 64 * 1024, ...(signal && { signal }),
        });
        if (this.replacing !== undefined) { throw new AirkctlUnavailable('updating'); }
        const after = await this.verifier.verify();
        this.requireConsent();
        if (this.replacing !== undefined) { throw new AirkctlUnavailable('updating'); }
        if (after.state !== 'verified' || !sameInstallation(expected, after) || this.bindingEpoch !== epoch) {
            this.installationChanged(epoch);
        }
        // Options can carry a path or a scope, so the log names only the command.
        this.options.log?.(`airk ${argv.slice(0, 2).filter(word => !word.startsWith('-')).join(' ')}: ${result.timedOut ? 'timeout' : exitClass(result.exitCode)}`);
        return result;
    }
    private installationChanged(epoch: number): never {
        if (this.bindingEpoch === epoch) {
            this.forget();
            this.publish({ extensionVersion: this.options.clientVersion });
            if (!this.checking && !this.disposed) {
                void this.check().catch(error => this.options.log?.(`AIRK installation recheck failed: ${String(error)}`));
            }
        }
        throw new AirkctlUnavailable('installation_changed');
    }
    /** `airk service start`: the explicit Start that clears a saved Stop. */
    async start(): Promise<CommandResult & { readonly startupAdvisory?: string }> {
        this.requireRunnable();
        const output = await this.process(['service', 'start', '--json'], 60_000);
        const result = publicReply(output);
        await this.check();
        if (result.class === 'success' && output.stderr.toString('utf8').split(/\r?\n/).includes(`airk: warning: ${SERVICE_JOB_ADVISORY}`)) {
            return { ...result, startupAdvisory: SERVICE_JOB_ADVISORY };
        }
        return result;
    }

    dispose(): void {
        this.disposed = true;
        if (this.noticeTimer !== undefined) { clearInterval(this.noticeTimer); this.noticeTimer = undefined; }
        this.session.dispose(); this.listeners.clear();
    }
}

/** `airk` is not executed in this state; `reason` is the state kind or gate. */
export class AirkctlUnavailable extends Error {
    constructor(readonly reason: string) { super(`The AIRK service is unavailable: ${reason}`); this.name = 'AirkctlUnavailable'; }
}
/** The error of a command, a session request or this window, for display and copy. */
export function errorOf(error: unknown): Failure {
    if (error instanceof CommandError) { return error.error; }
    if (error instanceof AirkctlUnavailable) { return { code: error.reason, message: error.message, retryable: false }; }
    if (error instanceof SessionError) { return { code: error.code, message: error.message, retryable: error.retryable }; }
    return { code: 'internal', message: error instanceof Error ? error.message : String(error), retryable: false };
}
