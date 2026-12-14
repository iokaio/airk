// SPDX-License-Identifier: Apache-2.0
//! Status and guidance per state (plan §8.1 "Status and guidance", §8.3). The
//! retained commands only guide: Review Service opens Management.
//! Start runs `airk service start`; Install offers explicit automatic/manual/defer
//! choices, Installation instructions opens the official page and Check again re-runs
//! discovery. This pure module performs no setup effects.
import { describe, type AirkctlState } from '../states';

export type GuidanceAction = 'airk.management2.service' | 'airk.serviceStart' | 'airk.downloadService' | 'airk.installationInstructions'
    | 'airk.checkAgain' | 'airk.manageWorkspaceTrust' | 'airk.enableNativeExecution' | 'airk.showExtensionOutput';
export const ACTION_LABELS: Readonly<Record<GuidanceAction, string>> = Object.freeze({
    'airk.management2.service': 'Review Service',
    'airk.serviceStart': 'Start AIRK Service',
    'airk.downloadService': 'Install AIRK Service',
    'airk.installationInstructions': 'Installation instructions',
    'airk.checkAgain': 'Check again',
    'airk.manageWorkspaceTrust': 'Manage Workspace Trust',
    'airk.enableNativeExecution': 'Enable Native Execution',
    'airk.showExtensionOutput': 'Show Output',
});

export interface Guidance {
    readonly severity: 'info' | 'warning' | 'error' | 'none';
    readonly message: string;
    readonly status: string;
    readonly actions: readonly GuidanceAction[];
}

export function guidance(state: AirkctlState): Guidance {
    const message = describe(state);
    switch (state.kind) {
        case 'checking': return { severity: 'none', message, status: '$(sync~spin) AIRK', actions: [] };
        // No notification: the installer is on screen; the window reconnects by itself.
        case 'updating': return { severity: 'none', message, status: '$(sync~spin) AIRK Service updating', actions: [] };
        case 'gated':
            return state.reason === 'workspace_untrusted' ? {
                severity: 'info',
                message: 'AIRK is paused until you trust this workspace.',
                status: '$(shield) AIRK: trust needed',
                actions: ['airk.manageWorkspaceTrust'],
            } : {
                severity: 'info',
                message: 'Native execution is off. AIRK cannot run on this computer from this window.',
                status: '$(shield) AIRK: native execution off',
                actions: ['airk.enableNativeExecution'],
            };
        case 'not_installed': return { severity: 'info', message, status: '$(cloud-download) AIRK Service not installed', actions: ['airk.downloadService', 'airk.installationInstructions', 'airk.checkAgain'] };
        case 'unverified': return { severity: 'error', message, status: '$(error) AIRK Service unverified', actions: ['airk.checkAgain', 'airk.management2.service', 'airk.showExtensionOutput'] };
        case 'incompatible': return { severity: 'warning', message, status: '$(warning) AIRK incompatible', actions: ['airk.checkAgain', 'airk.management2.service'] };
        case 'stopped': return { severity: 'info', message, status: '$(debug-stop) AIRK Service stopped', actions: ['airk.serviceStart', 'airk.checkAgain'] };
        case 'refused': return { severity: 'warning', message, status: '$(warning) AIRK refused', actions: ['airk.checkAgain', 'airk.management2.service', 'airk.showExtensionOutput'] };
        case 'ready': return {
            severity: 'none', message: state.disabled.length ? `${message} Not available with this service: ${state.disabled.map(item => item.feature).join(', ')}.` : message,
            status: state.signature === 'unsigned_development' ? '$(beaker) AIRK (unsigned development airk)' : '$(search) AIRK',
            actions: ['airk.management2.service'],
        };
    }
}
