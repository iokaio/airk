// SPDX-License-Identifier: Apache-2.0
//! The typed `airk` facade: the extension's only runtime channel to the
//! AIRK Service (I2) and its only process starter (plan §4.4, §8, §10.3).
//! Features receive this facade; none of them spawns, opens a pipe, socket or
//! HTTP connection, or reads service credentials or state.
import * as path from 'node:path';
import type { ErrorLine, ServiceStatus } from '../generated/i2';
import { airkctlEnvironment, exitClass, spawnBounded, splitErrorLine, type Spawner } from './runner';
import { AirkctlCommandError, AirkctlSession, type InvokeResult, type SessionOptions } from './session';
import { deriveState, executable, waitingForService, type AirkctlState, type Observations } from './states';
import { compatibility, EXTENSION_REQUIREMENTS, parseVersionDocument, VersionDocumentInvalid } from './version';
import { AirkctlVerifier, type Verification, type VerifyHost } from './verify';
import { decodeReplacementNotice, MAX_REPLACEMENT_NOTICE_BYTES, replacementNoticePath } from './install';

export { AirkctlCommandError, AirkctlSession } from './session';
export type { AirkctlState } from './states';

/** Download page and release list (U59); the "not installed" state, the
 * Download command and the Marketplace README use these exact links. The
 * official download entry point is the explicit index.html page. */
export const DOWNLOAD_URL = 'https://airk.ioka.io/index.html';
export const RELEASES_URL = 'https://github.com/iokaio/airk/releases';

export interface AirkctlOptions {
    readonly clientVersion: string;
    readonly verifyHost: VerifyHost;
    readonly spawner?: Spawner;
    /** Workspace trust and the native-execution setting (the existing gate). */
    readonly gate: () => 'workspace_untrusted' | 'native_execution_disabled' | undefined;
    readonly session?: Omit<SessionOptions, 'clientVersion'>;
    readonly log?: (line: string) => void;
    /** Capture host state before a fresh check, then reconcile it with that check's result. */
    readonly beforeCheck?: () => ((state: AirkctlState) => Promise<void>) | undefined;
    /** Lifecycle timer interval; 0 turns the timer off (tests drive `poll`). Default 1 s. */
    readonly noticePollMs?: number;
    /** Unix milliseconds; tests inject a clock. */
    readonly now?: () => number;
}

const STATUS_POLL_MS = 5000;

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
    private commandChecks = 0;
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
                this.options.log?.(`AIRK Service is being updated (${program}); releasing airk.`);
                this.forget();
                this.publish({ extensionVersion: this.options.clientVersion, replacing: program });
            } else if (program === undefined && this.replacing !== undefined) {
                this.replacing = undefined;
                this.options.log?.('AIRK Service update finished; reconnecting.');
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
    get checkingForCommand(): boolean { return this.commandChecks > 0; }

    /** Explicit commands use current consent and refresh a non-ready observation once.
     * A caller returning from a picker can require a fresh read even when service was ready. */
    async checkForCommand(recheck = false): Promise<AirkctlState> {
        const gate = this.options.gate();
        if (gate) return { kind: 'gated', reason: gate };
        if (!recheck && this.state.kind === 'ready') return this.state;
        this.commandChecks++;
        try {
            const state = await this.check();
            const changedGate = this.options.gate();
            return changedGate ? { kind: 'gated', reason: changedGate } : state;
        } finally {
            this.commandChecks--;
        }
    }
    /** The verified installation, after a successful check. */
    get installation(): (Verification & { state: 'verified' }) | undefined { return this.verified; }
    onDidChangeState(listener: (state: AirkctlState) => void): { dispose(): void } {
        this.listeners.add(listener); return { dispose: () => { this.listeners.delete(listener); } };
    }

    /** Re-run discovery: gate, verification, version handshake and service
     * status. On request ("Check again") and on bounded recovery. */
    check(): Promise<AirkctlState> {
        if (this.checking) return this.checking;
        const afterCheck = this.options.beforeCheck?.();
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
            .then(async state => {
                await afterCheck?.(state);
                return state;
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
        const version = await this.direct(['version', '--output', 'json'], { timeoutMs: 15_000 });
        if (version.class !== 'success') {
            observed.version = { invalid: version.error?.code ?? `airkctl_version_${version.class}` };
            return this.publish(observed);
        }
        try {
            const document = parseVersionDocument(version.stdout);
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
        const status = await this.direct(['service', 'status', '--output', 'json'], { timeoutMs: 15_000 });
        if (status.class === 'success') {
            try { observed.status = { value: JSON.parse(status.stdout) as ServiceStatus }; }
            catch { observed.status = { error: { code: 'service_status_malformed', message: 'airk service status returned malformed JSON.', retryable: false } }; }
        } else if (status.class === 'service_missing' && status.error?.class === 'service_missing'
            && ['service_unavailable', 'service_channel_disconnected'].includes(status.error.code)) {
            // direct() fenced this probe to the canonical installation before and
            // after the command. Loss of contact can only establish stopped.
            observed.status = { value: { schema: 'airkctl-service-status/1',
                installation: { state: 'complete', install_id: verification.pointer.install_id }, service: { state: 'not_running' } } };
        } else {
            observed.status = { error: status.error ?? { code: status.class, message: status.stderr.slice(-4096) || `airk exited with ${status.class}`, retryable: false } };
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
        if (next.kind === 'stopped' && prior.kind === 'stopped' && next.version === prior.version
            && next.explicitlyStopped === prior.explicitlyStopped) { return next; }
        if (next.kind === 'refused' && prior.kind === 'refused' && next.version === prior.version
            && JSON.stringify(next.error) === JSON.stringify(prior.error)) { return next; }
        for (const listener of [...this.listeners]) { try { listener(next); } catch { /* Listener failures stay local. */ } }
        return next;
    }

    /**
     * One `airk` one-shot on the verified image: the token-returning and
     * pipe-only commands the session refuses (`agents credential`, `admin
     * open|url`), the version handshake and status. The image is re-verified
     * (cached by file identity) before every execution.
     */
    async oneShot(argv: readonly string[], options: { input?: string; timeoutMs?: number } = {}): Promise<InvokeResult> {
        this.requireConsent();
        if (this.replacing !== undefined) { throw new AirkctlUnavailable('updating'); }
        if (!executable(this.current)) { throw new AirkctlUnavailable(this.current.kind); }
        return this.direct(argv, options);
    }
    private requireConsent(): void {
        if (this.disposed) { throw new AirkctlUnavailable('disposed'); }
        const gate = this.options.gate();
        if (gate) { throw new AirkctlUnavailable(gate); }
    }

    private async direct(argv: readonly string[], options: { input?: string; timeoutMs?: number }): Promise<InvokeResult> {
        this.requireConsent();
        if (this.replacing !== undefined) { throw new AirkctlUnavailable('updating'); }
        const expected = this.verified, epoch = this.bindingEpoch;
        const verification = await this.verifier.verify();
        this.requireConsent();
        if (this.replacing !== undefined) { throw new AirkctlUnavailable('updating'); }
        if (verification.state !== 'verified' || !sameInstallation(expected, verification) || this.bindingEpoch !== epoch) {
            this.installationChanged(epoch);
        }
        const result = await this.spawner(verification.airkctl, argv, {
            env: airkctlEnvironment(), cwd: path.dirname(verification.airkctl), ...(options.input === undefined ? {} : { input: options.input }),
            timeoutMs: options.timeoutMs ?? 60_000, maxStdout: 16 * 1024 * 1024, maxStderr: 64 * 1024,
        });
        if (this.replacing !== undefined) { throw new AirkctlUnavailable('updating'); }
        const after = await this.verifier.verify();
        this.requireConsent();
        if (this.replacing !== undefined) { throw new AirkctlUnavailable('updating'); }
        if (after.state !== 'verified' || !sameInstallation(expected, after) || this.bindingEpoch !== epoch) {
            this.installationChanged(epoch);
        }
        const klass = result.timedOut || result.overflow ? 'internal' : exitClass(result.exitCode);
        const { stderr, error } = splitErrorLine(result.stderr.toString('utf8'));
        this.options.log?.(`airk ${argv.slice(0, 2).join(' ')}: ${klass}`);
        return { exitCode: result.exitCode ?? 8, class: klass, stdout: result.stdout.toString('utf8'), stderr, ...(error ? { error } : {}) };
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
    /** A one-shot with `--output json` whose non-success class throws the complete result. */
    async oneShotJson(argv: readonly string[], options: { input?: string; timeoutMs?: number } = {}): Promise<unknown> {
        const full = [...argv, '--output', 'json'];
        const result = await this.oneShot(full, options);
        if (result.class !== 'success') { throw new AirkctlCommandError(full, result); }
        try { return JSON.parse(result.stdout); } catch { throw new AirkctlCommandError(full, { ...result, class: 'internal' }); }
    }

    /** `airk service start`: the explicit Start that clears a saved Stop. */
    async start(): Promise<InvokeResult> {
        const result = await this.oneShot(['service', 'start']);
        await this.check();
        return result;
    }
    /** `airk open [--page … prefill]` owns the browser proof exchange. */
    openAdmin(args: readonly string[] = []): Promise<InvokeResult> { return this.oneShot(['open', ...args]); }

    dispose(): void {
        this.disposed = true;
        if (this.noticeTimer !== undefined) { clearInterval(this.noticeTimer); this.noticeTimer = undefined; }
        this.session.dispose(); this.listeners.clear();
    }
}

/** `airk` is not executed in this state; `reason` is the state kind or gate. */
export class AirkctlUnavailable extends Error {
    constructor(readonly reason: string) { super(`AIRK Service is unavailable: ${reason}`); this.name = 'AirkctlUnavailable'; }
}
/** The complete native error of a refused command, for display and copy. */
export function errorOf(error: unknown): ErrorLine | { code: string; message: string; retryable: boolean } {
    if (error instanceof AirkctlCommandError) {
        return error.result.error ?? { code: error.result.class, message: error.result.stderr.slice(-4096) || error.message, retryable: false };
    }
    if (error instanceof AirkctlUnavailable) { return { code: error.reason, message: error.message, retryable: false }; }
    const code = (error as { code?: unknown })?.code;
    return { code: typeof code === 'string' ? code : 'internal', message: error instanceof Error ? error.message : String(error), retryable: (error as { retryable?: unknown })?.retryable === true };
}
