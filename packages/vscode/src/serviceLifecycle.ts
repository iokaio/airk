// SPDX-License-Identifier: Apache-2.0
/** Lifecycle labels for the VS Code and browser management views. */
export const SERVICE_LIFECYCLE = {
    start: { label: 'Start AIRK Service', pending: 'Starting AIRK…' },
    stop: { label: 'Stop', pending: 'Stopping AIRK…' },
    restart: { label: 'Stop for restart', pending: 'Waiting for AIRK to stop…' },
} as const;

export type ServiceLifecycleAction = keyof typeof SERVICE_LIFECYCLE;
