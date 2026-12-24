// SPDX-License-Identifier: Apache-2.0
//! Local setup as the setup page shows it: what is installed, what this
//! extension contains, and one reviewed change. A running service is reused.
//! Nothing starts by itself, a newer pair is never replaced, and only the action
//! that the installer reviewed can be approved.
import { randomUUID } from 'node:crypto';
import * as path from 'node:path';
import type { SetupReceiptObservation } from '../generated/i2';
import { describe, needsStandaloneInstaller, type AirkctlState } from '../airkctl/states';
import { compareVersions } from '../airkctl/version';
import type { BundleState, SetupBundle } from './bundle';
import { InstallerOutcomeUnknown, type InstallerRequest, type InstallerRun } from './installer';
import { choiceFits, type Completed, type InstalledPair, type Reviewed, type SetupAction, type SetupOffer, type SetupStep, type SetupView, type ShortcutChoice } from './view';

export interface SetupInstaller {
    run(request: InstallerRequest, admitted?: () => void, stopped?: AbortSignal): Promise<InstallerRun>;
    release(): Promise<void>;
}
/** `program` is the folder of the installation. The two files lie below it. */
export type DiscoveredPair = Pick<InstalledPair, 'version' | 'program' | 'service' | 'cli'>;
export interface SetupHost {
    readonly platform: SetupView['platform'];
    state(): AirkctlState;
    /** The pair that discovery finds now, by its record. */
    installed(): DiscoveredPair | undefined;
    /** Workspace trust, native execution and a local window. A sentence when setup may not run. */
    refusal(): string | undefined;
    bundle(): Promise<BundleState>;
    installer(bundle: SetupBundle): SetupInstaller;
    /** Fresh discovery, version, receipt and health checks. */
    check(): Promise<AirkctlState>;
    receipt(): Promise<{ observation: unknown; operationId: string; installId: string } | undefined>;
    start(): Promise<{ message: string } | undefined>;
    changed(view: SetupView): void;
}

export function offerFor(state: AirkctlState): SetupOffer {
    if (needsStandaloneInstaller(state)) { return 'standalone'; }
    switch (state.kind) {
        case 'ready': return 'connected';
        case 'not_installed': return 'install';
        case 'unverified': return state.installed === 'newer' ? 'update_extension' : 'repair';
        case 'incompatible': return state.installed === 'newer' ? 'update_extension' : 'upgrade';
        case 'stopped': return 'start';
        case 'refused': return 'none';
        case 'checking': case 'updating': return 'wait';
        case 'gated': return 'none';
    }
}

/** The states in which only the installer of this package helps. */
export const needsSetup = (state: AirkctlState): boolean => ['install', 'repair', 'upgrade'].includes(offerFor(state));

/** The native completion receipt of exactly the installation that is now verified. */
export function receiptMatches(value: unknown, expected: { operationId: string; installId: string }): value is SetupReceiptObservation {
    if (!value || typeof value !== 'object' || Array.isArray(value)) { return false; }
    const observation = value as Partial<SetupReceiptObservation>;
    return observation.schema === 'airkctl-setup-receipt/1' && observation.closed === true && observation.successful === true
        && observation.operation_id === expected.operationId && observation.install_id === expected.installId;
}

/** Exit code of an installer that finished setup and could not write its result. */
const RESULT_NOT_WRITTEN = 13;
/** What a finished setup may call the action that the user approved. */
const FINISHES: Partial<Record<SetupAction, readonly SetupAction[]>> = { resume: ['install', 'upgrade', 'repair'], replace: ['upgrade'] };
/** Exit code 0 alone is no success: the result has to be about this package and this action. */
function success({ exitCode, result }: InstallerRun, action: SetupAction, version: string): Completed | Reviewed | undefined {
    if (exitCode !== 0 || !result || result.packageVersion !== version || result.state === 'failed') { return undefined; }
    const expected = result.state === 'complete' ? FINISHES[action] ?? [action] : ['reuse'];
    return expected.includes(result.action) ? result : undefined;
}

/** The pair that this window verified is the one that the installer names. */
function samePair(installed: DiscoveredPair | undefined, named: InstalledPair | null, windows: boolean): boolean {
    if (!installed || !named) { return false; }
    const api = windows ? path.win32 : path.posix, spelled = (value: string) => { const at = api.resolve(value); return windows ? at.toLowerCase() : at; };
    return installed.version === named.version && (['program', 'service', 'cli'] as const).every(name => spelled(installed[name]) === spelled(named[name]));
}

const CHECK_AGAIN = 'Check again to see what is installed.';
const messageOf = (error: unknown) => error instanceof Error ? error.message : String(error);

/** One piece of work of this window. Setup does one thing at a time. */
interface Work { readonly kind: 'check' | 'review' | 'approve' | 'start'; readonly stop: AbortController; ended: Promise<void> }

export class SetupController {
    private step: SetupStep = { kind: 'idle' };
    private bundle?: BundleState;
    private installer?: SetupInstaller;
    private work?: Work;
    private disposed = false;
    constructor(private readonly host: SetupHost) {}

    view(): SetupView {
        const state = this.host.state(), bundle = this.bundle, refusal = this.host.refusal();
        const pair = this.host.installed();
        const version = state.kind === 'incompatible' ? state.airkctlVersion : state.kind === 'unverified' ? state.version : undefined;
        const installed = version === undefined && !pair ? undefined : { version: version ?? pair!.version, ...(pair ? { program: pair.program } : {}) };
        const unavailable = refusal ?? (bundle?.kind === 'absent' ? 'This development build has no AIRK setup.' : bundle?.kind === 'refused' ? bundle.message : undefined);
        return {
            offer: offerFor(state), bundle: bundle === undefined ? 'unknown' : bundle.kind === 'ready' ? 'present' : 'absent', platform: this.host.platform, sentence: describe(state), step: this.step,
            update: state.kind === 'ready' && bundle?.kind === 'ready' && installed !== undefined && (compareVersions(installed.version, bundle.bundle.version) ?? 0) < 0,
            ...(installed ? { installed } : {}), ...(unavailable ? { unavailable } : {}),
            ...(bundle?.kind === 'ready' ? { bundled: { version: bundle.bundle.version, signed: bundle.bundle.installer.signature !== 'unsigned' } } : {}),
        };
    }
    private show(step: SetupStep): void {
        this.step = step;
        if (!this.disposed) { this.host.changed(this.view()); }
    }
    /** The service state changed outside this page. A review of the old state is no longer valid. */
    stateChanged(): void { this.show(this.step.kind === 'reviewed' ? { kind: 'idle' } : this.step); }

    /** Take the window before the first wait. A second request while something runs does nothing. */
    private run(kind: Work['kind'], first: SetupStep, body: (stopped: AbortSignal) => Promise<void>): Promise<void> {
        if (this.work) { return Promise.resolve(); }
        const work: Work = { kind, stop: new AbortController(), ended: Promise.resolve() }, { signal } = work.stop;
        this.work = work;
        this.show(first);
        return work.ended = body(signal)
            .catch(error => { if (!signal.aborted) { this.show({ kind: 'failed', message: messageOf(error) }); } })
            .finally(() => { if (this.work === work) { this.work = undefined; } });
    }

    /** Read the package description. Nothing else is read. */
    async open(): Promise<void> {
        this.bundle ??= await this.host.bundle();
        if (!this.disposed) { this.host.changed(this.view()); }
    }
    /** Find out what is installed. It never runs setup. */
    check(): Promise<void> {
        return this.run('check', { kind: 'reviewing' }, async stopped => {
            this.bundle ??= await this.host.bundle();
            await this.host.check();
            if (!stopped.aborted) { this.show({ kind: 'idle' }); }
        });
    }
    /** The installation text of this package. */
    async guide(): Promise<string | undefined> {
        this.bundle ??= await this.host.bundle();
        return this.bundle.kind === 'ready' ? this.bundle.bundle.guide : undefined;
    }
    /** Trust, native execution and the local window, once more directly before a launch. */
    private readonly admitted = (): void => {
        const refusal = this.host.refusal();
        if (refusal) { throw new Error(refusal); }
    };
    private async ready(stopped: AbortSignal): Promise<{ installer: SetupInstaller; version: string } | undefined> {
        this.bundle ??= await this.host.bundle();
        if (stopped.aborted) { return undefined; }
        const problem = this.view().unavailable;
        if (problem || this.bundle.kind !== 'ready') { this.show({ kind: 'failed', message: problem ?? 'AIRK setup is not available.' }); return undefined; }
        return { installer: this.installer ??= this.host.installer(this.bundle.bundle), version: this.bundle.bundle.version };
    }

    /** Ask the installer what it would do. Nothing changes. */
    async review(): Promise<void> {
        const offer = offerFor(this.host.state());
        if (offer === 'standalone' || offer === 'update_extension' || offer === 'wait' || offer === 'start' || this.step.kind === 'failed' && this.step.next) { this.host.changed(this.view()); return; }
        await this.run('review', { kind: 'reviewing' }, async stopped => {
            const ready = await this.ready(stopped);
            if (!ready) { return; }
            const run = await ready.installer.run({ kind: 'review' }, this.admitted, stopped);
            if (!stopped.aborted) { this.finish(run, 'review', ready.version); }
        });
    }

    /** Run the action of the review that the user saw, once. */
    async approve(id: string, action: SetupAction, choice: { acknowledged?: boolean; shortcut?: ShortcutChoice } = {}): Promise<void> {
        if (this.work || this.step.kind !== 'reviewed') { return; }
        const { review } = this.step, again = review.action === 'reuse' && action === 'repair';
        if (id !== this.step.id || review.blockers.length || (action !== review.action && !again) || action === 'reuse'
            || (review.needsAcknowledgement && !choice.acknowledged) || !choiceFits(action, choice.shortcut)) { this.host.changed(this.view()); return; }
        await this.run('approve', { kind: 'working', action }, async stopped => {
            const ready = await this.ready(stopped);
            if (!ready) { return; }
            let run: InstallerRun;
            try {
                run = await ready.installer.run({
                    kind: 'approve', action, ...(review.needsAcknowledgement ? { acknowledgeReset: true } : {}), ...(choice.shortcut ? { shortcut: choice.shortcut } : {}),
                }, this.admitted);
            } catch (error) {
                if (!(error instanceof InstallerOutcomeUnknown)) { throw error; }
                this.show({ kind: 'failed', message: error.message, folder: error.folder, next: 'check' });
                return;
            }
            // Setup ran. From here on only a fresh look at the computer helps.
            try {
                const result = success(run, action, ready.version);
                if (result) { await this.confirm(result); }
                else if (run.exitCode === RESULT_NOT_WRITTEN && !run.result) { await this.unwritten(run); }
                else { this.finish(run, 'approve', ready.version); }
            } catch (error) { this.show({ kind: 'failed', message: `${messageOf(error)} ${CHECK_AGAIN}`, folder: run.folder, next: 'check' }); }
        });
    }
    private async unwritten(run: InstallerRun): Promise<void> {
        const failed = (rest: string) => this.show({ kind: 'failed', message: `AIRK setup finished, but it could not write its result. ${rest}`, folder: run.folder, next: 'check' });
        let state: AirkctlState;
        try { state = await this.host.check(); } catch (error) { failed(`${messageOf(error)} ${CHECK_AGAIN}`); return; }
        failed(state.kind === 'ready' ? 'The installed service passed the check of this window.' : describe(state));
    }
    /** The installer reported success. Say so only after this window's own checks agree. */
    private async confirm(result: Completed | Reviewed): Promise<void> {
        const state = await this.host.check(), failed = (message: string) => this.show({ kind: 'failed', message, next: 'check' });
        // A stopped service is installed too. The page then offers to start it.
        if (state.kind !== 'ready' && state.kind !== 'stopped') { failed(`AIRK setup finished, but this window cannot use the service yet. ${describe(state)}`); return; }
        const same = () => samePair(this.host.installed(), result.installed, this.host.platform === 'Windows');
        if (!same()) { failed(`AIRK setup finished, but this window found another installation than setup named. ${CHECK_AGAIN}`); return; }
        if (result.state === 'complete') {
            // The receipt has to be the one of this pair, which is still the installed one after the wait.
            const receipt = await this.host.receipt();
            if (!receipt || !receiptMatches(receipt.observation, receipt) || !same()) { failed(`AIRK setup finished, but its receipt does not match the installed programs. ${CHECK_AGAIN}`); return; }
        }
        await this.installer?.release();
        this.installer = undefined;
        this.show({ kind: 'done', result });
    }
    private finish(run: InstallerRun, kind: InstallerRequest['kind'], version: string): void {
        const { result } = run, unknown = kind === 'approve' ? { next: 'check' as const } : {};
        if (result && result.packageVersion !== version && result.state !== 'complete') { this.show({ kind: 'failed', message: `AIRK setup answered for version ${result.packageVersion}. Install the extension again.`, folder: run.folder, ...unknown }); return; }
        // A review ends with 0. After an approval a review means that nothing was changed, and it never ends with 0.
        if (result?.state === 'reviewed' && (run.exitCode === 0) === (kind === 'review')) { this.show({ kind: 'reviewed', id: randomUUID(), review: result, changed: kind === 'approve' }); return; }
        if (result?.state === 'failed') {
            this.show({ kind: 'failed', message: result.message || result.code, folder: run.folder, ...(result.code === 'in_place_downgrade_refused' ? { next: 'update-extension' as const } : {}) });
            return;
        }
        const detail = run.output.slice(-2000).trim();
        this.show({ kind: 'failed', message: `The result of AIRK setup is not known (exit ${run.exitCode}). ${CHECK_AGAIN}${detail ? `\n${detail}` : ''}`, folder: run.folder, ...unknown });
    }

    /** Start the installed service. It never runs setup, and the receipt of a finished setup stays. */
    start(): Promise<void> {
        const receipt = this.step.kind === 'done' ? this.step : undefined;
        return this.run('start', { kind: 'working', action: 'start' }, async () => {
            const problem = await this.host.start();
            this.show(problem ? { kind: 'failed', message: problem.message } : receipt ?? { kind: 'idle' });
        });
    }
    /** Not now, or a closed page. A review ends, and its folder goes when it ended. A running setup continues without this window. */
    async later(): Promise<void> {
        const { work, installer } = this;
        if (work?.kind === 'approve' || work?.kind === 'start') { return; }
        this.work = undefined;
        this.installer = undefined;
        this.step = { kind: 'idle' };
        work?.stop.abort();
        await work?.ended;
        await installer?.release();
    }
    dispose(): void { this.disposed = true; void this.later(); }
}
