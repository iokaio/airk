// SPDX-License-Identifier: Apache-2.0
//! The extension's view of the installed service (plan §8.3) as one typed
//! state, derived by a pure function from the discovery observations so every
//! row of the plan's table is testable without a process.
import type { ErrorLine, ServiceStatus, VersionDocument } from '../generated/i2';
import { matchesInstallId } from './install';
import type { Compatibility } from './version';
import type { Verification } from './verify';

export type AirkctlState =
    /** Workspace untrusted or native execution disabled: help and local UI only. */
    | { readonly kind: 'gated'; readonly reason: 'workspace_untrusted' | 'native_execution_disabled' }
    | { readonly kind: 'checking' }
    /** Setup is replacing or removing the installed files (an I4 replacement
     * notice is in force): `airk` is released and not run until it ends. */
    | { readonly kind: 'updating'; readonly program: string }
    /** No install pointer. `predecessor`: only a pre-split installation exists. */
    | { readonly kind: 'not_installed'; readonly predecessor: boolean }
    /** Refuse to execute; explain how to review the installation. */
    | { readonly kind: 'unverified'; readonly code: string; readonly detail: string }
    /** Contract or pair mismatch: show both versions and the reason. */
    | {
        readonly kind: 'incompatible'; readonly reason: string; readonly missing?: readonly string[];
        readonly extensionVersion: string; readonly extensionContracts: readonly number[];
        readonly airkctlVersion: string; readonly airkctlContracts: readonly number[];
    }
    /** Installed, service not running; `explicitlyStopped` shows a saved Stop. */
    | { readonly kind: 'stopped'; readonly version: string; readonly explicitlyStopped: boolean }
    /** Reachable but refused: the exact native error and retry details. */
    | { readonly kind: 'refused'; readonly version: string; readonly error: ErrorLine | { readonly code: string; readonly message: string; readonly retryable: boolean } }
    /** Verified, compatible and running. */
    | {
        readonly kind: 'ready'; readonly version: string; readonly capabilities: readonly string[];
        readonly disabled: readonly { readonly capability: string; readonly feature: string }[];
        readonly signature: 'signed' | 'unsigned_development' | 'digest_only';
        readonly health?: unknown;
    };

/** The instance reported by the verified service status check. */
export function readyServiceInstance(state: AirkctlState): string | undefined {
    const health = state.kind === 'ready' ? state.health as { instance?: unknown } | undefined : undefined;
    const instance = health?.instance;
    return typeof instance === 'string' && /^[0-9a-f]{32}$/.test(instance) ? instance : undefined;
}

export interface Observations {
    readonly gate?: 'workspace_untrusted' | 'native_execution_disabled';
    /** The program folder of a replacement notice in force. */
    readonly replacing?: string;
    readonly verification?: Verification;
    readonly version?: { readonly document?: Pick<VersionDocument, 'version' | 'capabilities' | 'installation'>; readonly compatibility?: Compatibility; readonly invalid?: string };
    readonly status?: { readonly value?: ServiceStatus; readonly error?: ErrorLine | { readonly code: string; readonly message: string; readonly retryable: boolean } };
    readonly extensionVersion: string;
}

/** Derive the state; observations are consulted in the order they are taken,
 * and a later step is never trusted when an earlier one failed. */
export function deriveState(observed: Observations): AirkctlState {
    if (observed.gate) { return { kind: 'gated', reason: observed.gate }; }
    if (observed.replacing !== undefined) { return { kind: 'updating', program: observed.replacing }; }
    const verification = observed.verification;
    if (!verification) { return { kind: 'checking' }; }
    if (verification.state === 'not_found') { return { kind: 'not_installed', predecessor: verification.predecessor }; }
    if (verification.state === 'unverified') { return { kind: 'unverified', code: verification.code, detail: verification.detail }; }
    const version = observed.version;
    if (!version) { return { kind: 'checking' }; }
    if (version.invalid || !version.document || !version.compatibility) {
        return { kind: 'unverified', code: version.invalid ?? 'version_document_missing', detail: 'airk did not report a valid version document.' };
    }
    const compatibility = version.compatibility;
    if (!compatibility.compatible && compatibility.reason === 'not_installed') {
        return { kind: 'unverified', code: 'installation_disagreement', detail: 'The local installation verified, but airk reported no installation.' };
    }
    if (!compatibility.compatible && compatibility.reason === 'installation_unverified') {
        return { kind: 'unverified', code: 'installation_unverified', detail: 'airk could not verify its installation.' };
    }
    if (!matchesInstallId(verification.pointer.install_id, version.document.installation.install_id)) {
        return { kind: 'unverified', code: 'version_document_install_mismatch', detail: 'The airk version did not confirm the verified installation ID.' };
    }
    if (!compatibility.compatible) {
        return {
            kind: 'incompatible', reason: compatibility.reason, ...(compatibility.missing ? { missing: compatibility.missing } : {}),
            extensionVersion: observed.extensionVersion, extensionContracts: compatibility.extensionContracts,
            airkctlVersion: compatibility.airkctl.version, airkctlContracts: compatibility.airkctl.contracts,
        };
    }
    const status = observed.status;
    if (!status) { return { kind: 'checking' }; }
    if (status.error) { return { kind: 'refused', version: version.document.version, error: status.error }; }
    const service = status.value?.service;
    const reported = status.value?.installation;
    if (reported?.state !== 'complete' || !matchesInstallId(verification.pointer.install_id, reported.install_id)) {
        return { kind: 'unverified', code: 'installation_disagreement', detail: 'The service status did not confirm the verified installation.' };
    }
    switch (service?.state) {
        case 'running':
            return {
                kind: 'ready', version: version.document.version, capabilities: version.document.capabilities, disabled: compatibility.disabled,
                signature: verification.signature, health: service.health,
            };
        case 'incompatible':
            return { kind: 'incompatible', reason: service.code, extensionVersion: observed.extensionVersion, extensionContracts: compatibility.compatible ? [compatibility.contract] : [],
                airkctlVersion: version.document.version, airkctlContracts: [] };
        case 'not_running':
            return { kind: 'stopped', version: version.document.version, explicitlyStopped: false };
        default:
            return { kind: 'refused', version: version.document.version,
                error: { code: 'service_status_unknown', message: 'AIRK could not determine the service state.', retryable: false } };
    }
}

/** Whether `airk` may be executed in this state (never before verification). */
export function executable(state: AirkctlState): boolean {
    return state.kind === 'ready' || state.kind === 'stopped';
}

/** A verified service whose readiness can change without editor action. */
export function waitingForService(state: AirkctlState): boolean {
    return state.kind === 'stopped' || state.kind === 'refused' && state.error.retryable;
}

/** One line for the status bar and the Explorer notice. */
export function describe(state: AirkctlState): string {
    switch (state.kind) {
        case 'gated': return state.reason === 'workspace_untrusted' ? 'AIRK runs only in a trusted workspace.' : 'AIRK native execution is turned off (airk.runtime.nativeExecution).';
        case 'checking': return 'Checking for AIRK Service…';
        case 'updating': return 'AIRK Service is being updated. This window released AIRK for the installer and reconnects when setup finishes.';
        case 'not_installed': return state.predecessor
            ? 'AIRK Service is not installed. An older AIRK is still present; this extension does not use or change it, and the AIRK Service installer (https://airk.ioka.io/index.html) will remove it.'
            : 'AIRK Service is not installed. Download its installer from https://airk.ioka.io/index.html (Download AIRK Service), run it, then choose Check again.';
        case 'unverified': return `AIRK Service could not be verified (${state.code}): ${state.detail} Review the installation in Management › Service.`;
        case 'incompatible': return `AIRK Service ${state.airkctlVersion} (I2 ${state.airkctlContracts.join(', ') || '?'}) is not compatible with this extension ${state.extensionVersion} (I2 ${state.extensionContracts.join(', ')}): ${state.reason}${state.missing ? ` (${state.missing.join(', ')})` : ''}. Review the service and extension versions in Management › Service.`;
        case 'stopped': return state.explicitlyStopped ? 'AIRK Service was stopped. Start it to continue.' : 'AIRK Service is installed but not running.';
        case 'refused': return `AIRK Service refused the request (${state.error.code}${state.error.retryable ? ', retryable' : ''}): ${state.error.message}`;
        case 'ready': return `AIRK Service ${state.version} is ready.`;
    }
}
