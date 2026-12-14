// SPDX-License-Identifier: Apache-2.0
import type { SetupReceiptObservation } from '../../generated/i2';

/** Explicit installation only. Activation and absence discovery never download. */
export type BootstrapChoice = 'automatic' | 'manual' | 'defer';
export interface BootstrapAdmission {
    readonly discovery: 'absent' | 'installed' | 'unknown';
    readonly supported: boolean;
    readonly trusted: boolean;
    readonly nativeAllowed: boolean;
    readonly setupActive: boolean;
}
export interface InstallerOffer {
    readonly version: string;
    readonly target: string;
    readonly name: string;
    readonly url: string;
    readonly sha256: string;
    readonly bytes: number;
    readonly signature: 'authenticode' | 'developer_id' | 'unsigned_digest';
    readonly headlessArguments: readonly ['--silent'];
}
export interface VerifiedInstaller {
    readonly offer: InstallerOffer;
    /** Opaque private staged image; the host re-verifies immediately before use. */
    readonly token: string;
    readonly images: {readonly serviceSha256:string;readonly cliSha256:string};
}
export interface BootstrapHost {
    admission(): Promise<BootstrapAdmission>;
    manual(): Promise<void>;
    discover(signal: AbortSignal): Promise<InstallerOffer>;
    review(offer: InstallerOffer): Promise<boolean>;
    downloadAndVerify(offer: InstallerOffer, signal: AbortSignal): Promise<VerifiedInstaller>;
    /** Must verify the same private file again and run with closed stdin, no shell. */
    execute(installer: VerifiedInstaller, signal: AbortSignal): Promise<{ exitCode: number; receipt?: string }>;
    /** Native-owned receipt observation bound to the selected verified pair. */
    confirmNativeSuccess(installer: VerifiedInstaller, signal: AbortSignal): Promise<boolean>;
    /** Fresh I4 verification plus native health; file placement alone is insufficient. */
    rediscoverAndHealth(signal: AbortSignal): Promise<boolean>;
    result(outcome: BootstrapOutcome): void | PromiseLike<void>;
    stage?(stage: string): void;
}
export type SetupFailure = 'installer-stopped' | 'completion-unconfirmed' | 'health-unconfirmed' | 'interrupted';

export type BootstrapOutcome =
    | { kind: 'manual' | 'deferred' | 'cancelled' | 'ready' }
    | { kind: 'refused'; detail: string; admission?: BootstrapAdmission }
    | { kind: 'failed'; detail: string; receipt?: string; failure: SetupFailure; installerExited: boolean };

export type BootstrapPrerequisite = {
    readonly id: 'trusted' | 'native_allowed' | 'supported' | 'setup_inactive' | 'absence';
    readonly message: string;
};

export function bootstrapPrerequisites(value: BootstrapAdmission): readonly BootstrapPrerequisite[] {
    const problems: BootstrapPrerequisite[] = [];
    if (!value.trusted) problems.push({ id: 'trusted', message: 'Trust this workspace before native installation.' });
    if (!value.nativeAllowed) problems.push({ id: 'native_allowed', message: 'Native execution is disabled in user settings.' });
    if (!value.supported) problems.push({ id: 'supported', message: 'Automatic installation is unavailable on this host. Use manual instructions.' });
    if (value.setupActive) problems.push({ id: 'setup_inactive', message: 'Another AIRK setup operation is active.' });
    if (value.discovery === 'installed') problems.push({ id: 'absence', message: 'AIRK Service is already installed.' });
    else if (value.discovery === 'unknown') problems.push({ id: 'absence', message: 'AIRK absence is not confirmed. Check or recover the existing installation.' });
    return problems;
}

/** The native adapter rechecks admission once its executable is ready to launch. */
export class BootstrapAdmissionChanged extends Error {
    constructor(readonly admission: BootstrapAdmission) {
        super('AIRK setup prerequisites changed before launch.');
    }
}

function refusal(value: BootstrapAdmission): Extract<BootstrapOutcome, { kind: 'refused' }> | undefined {
    const reasons = bootstrapPrerequisites(value).map(problem => problem.message);
    return reasons.length ? { kind: 'refused', detail: reasons.join('\n'), admission: value } : undefined;
}

export class InstallerBootstrap {
    private active?: AbortController;
    constructor(private readonly host: BootstrapHost) {}
    cancel(): void { this.active?.abort(); }
    async choose(choice: BootstrapChoice): Promise<BootstrapOutcome> {
        if (choice === 'manual') { await this.host.manual(); return { kind: 'manual' }; }
        if (choice === 'defer') { return { kind: 'deferred' }; }
        if (this.active) { return { kind: 'refused', detail: 'This window already has an installation in progress.' }; }
        const controller = new AbortController();
        this.active = controller;
        const signal = controller.signal;
        let outcome: BootstrapOutcome;
        let receipt: string | undefined;
        let installerExited = false;
        try {
            const before = refusal(await this.host.admission());
            if (before) { outcome = before; }
            else {
                this.host.stage?.('Discovering compatible release');
                const offer = await this.host.discover(signal);
                if (signal.aborted || !await this.host.review(offer)) { outcome = { kind: 'cancelled' }; }
                else {
                    this.host.stage?.('Downloading installer');
                    const installer = await this.host.downloadAndVerify(offer, signal);
                    const changed = refusal(await this.host.admission());
                    if (changed) { outcome = changed; }
                    else if (signal.aborted) { outcome = { kind: 'cancelled' }; }
                    else {
                        this.host.stage?.('Installing service');
                        const result = await this.host.execute(installer, signal);
                        installerExited = true;
                        receipt = result.receipt;
                        if (result.exitCode !== 0) {
                            outcome = { kind: 'failed', failure: 'installer-stopped', detail: `Installer exited ${result.exitCode}. Preserve its recovery evidence.`, receipt, installerExited };
                        } else if (!await this.host.confirmNativeSuccess(installer,signal)) {
                            outcome={kind:'failed',failure:'completion-unconfirmed',detail:'Native successful completion receipt is not confirmed for this installer.',receipt,installerExited};
                        } else if ((this.host.stage?.('Checking service'), await this.host.rediscoverAndHealth(signal))) { outcome = { kind: 'ready' }; }
                        else { outcome = { kind: 'failed', failure: 'health-unconfirmed', detail: 'Installer finished, but verified installation and service health are not confirmed.', receipt, installerExited }; }
                    }
                }
            }
        } catch (error) {
            // Cancellation after process launch is not proof of rollback or absence.
            const changed = error instanceof BootstrapAdmissionChanged && refusal(error.admission);
            outcome = changed || { kind: 'failed', failure: 'interrupted',
                detail: signal.aborted ? 'Installation cancelled. Check AIRK status before trying again.' : String(error), receipt, installerExited };
        }
        try {
            await this.host.result(outcome);
            return outcome;
        } finally { this.active = undefined; }
    }
}

/** Native owns Core receipt decoding/order/identity; the client consumes its generated summary. */
export function nativeCompletionMatches(value:unknown,expected:{operationId:string;installId:string}):value is SetupReceiptObservation{
    if(!value||typeof value!=='object'||Array.isArray(value)){return false;}
    const observation=value as Partial<SetupReceiptObservation>;
    return observation.schema==='airkctl-setup-receipt/1' && observation.closed===true && observation.successful===true &&
        observation.operation_id===expected.operationId && observation.install_id===expected.installId &&
        Object.hasOwn(observation,'receipt');
}
