// SPDX-License-Identifier: Apache-2.0
//! The extension's view of the installed service as one typed state, derived by
//! a pure function from the discovery observations, so every row is testable
//! without a process.
import type { ServiceStatus, VersionDocument } from '../generated/i2';
import { matchesInstallId } from './install';
import { compareVersions, EXTENSION_REQUIREMENTS, type Compatibility } from './version';
import type { Verification } from './verify';

/** An error as the views show it: a stable code and a sentence. */
export interface Failure {
    readonly code: string; readonly message: string; readonly retryable: boolean;
    readonly hint?: string | null; readonly retry_after_ms?: number | null;
}

export type AirkctlState =
    /** Workspace untrusted or native execution disabled: help and local UI only. */
    | { readonly kind: 'gated'; readonly reason: 'workspace_untrusted' | 'native_execution_disabled' }
    | { readonly kind: 'checking' }
    /** Setup is replacing or removing the installed files (an I4 replacement
     * notice is in force): `airk` is released and not run until it ends. */
    | { readonly kind: 'updating'; readonly program: string }
    /** No install pointer. `predecessor`: only a pre-split installation exists. */
    | { readonly kind: 'not_installed'; readonly predecessor: boolean }
    /** Refuse to execute; explain how to review the installation. The version
     * and its order are known when the install pointer itself could be trusted. */
    | { readonly kind: 'unverified'; readonly code: string; readonly detail: string; readonly version?: string; readonly installed?: 'older' | 'newer' | 'same' }
    /** Contract or pair mismatch: show both versions and the reason. */
    | {
        readonly kind: 'incompatible'; readonly reason: string; readonly missing?: readonly string[];
        readonly extensionVersion: string; readonly extensionContracts: readonly number[];
        readonly airkctlVersion: string; readonly airkctlContracts: readonly number[];
        /** Which side to update. `same` and unreadable versions name neither. */
        readonly installed: 'older' | 'newer' | 'same';
    }
    /** Installed, service not running. */
    | { readonly kind: 'stopped'; readonly version: string }
    /** Reachable but refused: the exact native error and retry details. */
    | { readonly kind: 'refused'; readonly version: string; readonly error: Failure }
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
    readonly version?: { readonly document?: Pick<VersionDocument, 'version' | 'capabilities' | 'installation'>; readonly compatibility?: Compatibility; readonly invalid?: string;
        /** The record's version of an `airk` that does not know this extension's commands. */
        readonly older?: string };
    readonly status?: { readonly value?: ServiceStatus; readonly error?: Failure };
    readonly extensionVersion: string;
}

const order = (installed: string, extension: string): 'older' | 'newer' | 'same' => {
    const sign = compareVersions(installed, extension) ?? 0;
    return sign < 0 ? 'older' : sign > 0 ? 'newer' : 'same';
};

/** Derive the state; observations are consulted in the order they are taken,
 * and a later step is never trusted when an earlier one failed. */
export function deriveState(observed: Observations): AirkctlState {
    if (observed.gate) { return { kind: 'gated', reason: observed.gate }; }
    if (observed.replacing !== undefined) { return { kind: 'updating', program: observed.replacing }; }
    const verification = observed.verification;
    if (!verification) { return { kind: 'checking' }; }
    if (verification.state === 'not_found') { return { kind: 'not_installed', predecessor: verification.predecessor }; }
    const found = verification.state === 'unverified' ? verification.version : verification.record.version;
    const unverified = (code: string, detail: string): AirkctlState => ({ kind: 'unverified', code, detail, ...(found === undefined ? {} : { version: found, installed: order(found, observed.extensionVersion) }) });
    if (verification.state === 'unverified') { return unverified(verification.code, verification.detail); }
    const version = observed.version;
    if (!version) { return { kind: 'checking' }; }
    if (version.older) {
        return { kind: 'incompatible', reason: 'unsupported_commands', extensionVersion: observed.extensionVersion, extensionContracts: EXTENSION_REQUIREMENTS.supported,
            airkctlVersion: version.older, airkctlContracts: [], installed: order(version.older, observed.extensionVersion) };
    }
    if (version.invalid || !version.document || !version.compatibility) {
        return unverified(version.invalid ?? 'version_document_missing', 'airk did not report a valid version document.');
    }
    const compatibility = version.compatibility;
    if (!compatibility.compatible && compatibility.reason === 'not_installed') {
        return unverified('installation_disagreement', 'The local installation verified, but airk reported no installation.');
    }
    if (!compatibility.compatible && compatibility.reason === 'installation_unverified') {
        return unverified('installation_unverified', 'airk could not verify its installation.');
    }
    if (!matchesInstallId(verification.pointer.install_id, version.document.installation.install_id)) {
        return unverified('version_document_install_mismatch', 'The airk version did not confirm the verified installation ID.');
    }
    if (!compatibility.compatible) {
        return {
            kind: 'incompatible', reason: compatibility.reason, ...(compatibility.missing ? { missing: compatibility.missing } : {}),
            extensionVersion: observed.extensionVersion, extensionContracts: compatibility.extensionContracts,
            airkctlVersion: compatibility.airkctl.version, airkctlContracts: compatibility.airkctl.contracts,
            installed: order(compatibility.airkctl.version, observed.extensionVersion),
        };
    }
    const status = observed.status;
    if (!status) { return { kind: 'checking' }; }
    if (status.error) { return { kind: 'refused', version: version.document.version, error: status.error }; }
    const service = status.value?.service;
    const reported = status.value?.installation;
    if (reported?.state !== 'complete' || !matchesInstallId(verification.pointer.install_id, reported.install_id)) {
        return unverified('installation_disagreement', 'The service status did not confirm the verified installation.');
    }
    switch (service?.state) {
        case 'running':
            return {
                kind: 'ready', version: version.document.version, capabilities: version.document.capabilities, disabled: compatibility.disabled,
                signature: verification.signature, health: service.health,
            };
        case 'incompatible':
            return { kind: 'incompatible', reason: service.code, extensionVersion: observed.extensionVersion, extensionContracts: compatibility.compatible ? [compatibility.contract] : [],
                airkctlVersion: version.document.version, airkctlContracts: [], installed: order(version.document.version, observed.extensionVersion) };
        case 'not_running':
            return { kind: 'stopped', version: version.document.version };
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

/** The verified 1.9 command rejects "version --json" before we can ask for service status. */
export function needsStandaloneInstaller(state: AirkctlState): boolean {
    return state.kind === 'incompatible' && state.reason === 'unsupported_commands'
        && /^1\.9\.\d+$/.test(state.airkctlVersion) && state.extensionVersion.startsWith('1.10.');
}

/** One sentence for the status bar and the folder list. The setup page has the details. */
export function describe(state: AirkctlState): string {
    if (needsStandaloneInstaller(state)) {
        return 'AIRK 1.9 is installed. This extension cannot use or upgrade it. Download and run the AIRK 1.10 installer for this computer, then return to VS Code and choose Check again.';
    }
    switch (state.kind) {
        case 'gated': return state.reason === 'workspace_untrusted' ? 'AIRK runs only in a trusted workspace.' : 'AIRK may not run programs in this window. Turn on Native Execution to use it.';
        case 'checking': return 'Checking AIRK…';
        case 'updating': return 'AIRK setup is replacing the installed files. This window reconnects when it finishes.';
        case 'not_installed': return 'AIRK is not installed on this computer.';
        case 'unverified': return state.installed === 'newer'
            ? `The installed AIRK ${state.version} is damaged (${state.code}), and it is newer than this extension. Update the extension to repair it.`
            : `The installed AIRK could not be verified (${state.code}). ${state.detail}`;
        case 'incompatible': return state.installed === 'newer'
            ? `AIRK ${state.airkctlVersion} is newer than this extension ${state.extensionVersion} can use. Update the extension.`
            : `AIRK ${state.airkctlVersion} does not work with this extension ${state.extensionVersion}.`;
        case 'stopped': return 'The AIRK service is stopped.';
        case 'refused': return `The AIRK service refused the request (${state.error.code}). ${state.error.message}`;
        case 'ready': return `AIRK ${state.version} is running.`;
    }
}
