// SPDX-License-Identifier: Apache-2.0
// Emitted from packages/ui/src/errorCatalog.ts by scripts/build-explorer.cjs.
export type NativeDiagnostic = {
    code?: string;
    class?: string;
    retryable?: boolean;
    retry_after_ms?: number | null;
};
export type ErrorContext = {
    action?: string;
    target?: string;
    area?: 'help' | 'evidence';
    dispatch?: 'read' | 'not-sent' | 'unknown';
};
export type ErrorPresentation = {
    title: string;
    message: string;
    nextStep: string;
    retryAfterSeconds?: number;
    checkOriginalRequest?: boolean;
};
/** Apply dispatch state before exact codes, then fall back to the native class. */
export declare function presentError(diagnostic: NativeDiagnostic, context?: ErrorContext): ErrorPresentation;
