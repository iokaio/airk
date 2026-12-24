// SPDX-License-Identifier: Apache-2.0
//! What the setup page shows and sends. No host code, so the page compiles against it.

export const SETUP_ACTIONS = ['install', 'reuse', 'repair', 'upgrade', 'replace', 'resume'] as const;
export type SetupAction = typeof SETUP_ACTIONS[number];
export interface Locations { readonly program: string; readonly data: string; readonly state: string; readonly cache: string; readonly logs: string }
export interface InstalledPair {
    readonly version: string; readonly program: string; readonly service: string; readonly cli: string;
    readonly shortcut: { readonly name: string; readonly path: string } | null;
}
export interface Reviewed {
    readonly state: 'reviewed'; readonly action: SetupAction; readonly packageVersion: string; readonly locations: Locations;
    readonly installed: InstalledPair | null; readonly damage: string | null; readonly blockers: readonly string[];
    readonly needsAcknowledgement: boolean; readonly summary: string;
}
export interface Completed {
    readonly state: 'complete'; readonly action: SetupAction; readonly packageVersion: string; readonly locations: Locations; readonly installed: InstalledPair | null;
    /** What setup did with indexes and settings. Setup before 1.10 writes none. */
    readonly summary?: string;
}
export interface Failed { readonly state: 'failed'; readonly packageVersion: string; readonly code: string; readonly message: string }
export type SetupResult = Reviewed | Completed | Failed;

export type ShortcutChoice = { readonly kind: 'automatic' } | { readonly kind: 'none' } | { readonly kind: 'named'; readonly name: string };
/** A plain command name. The installer checks it again. */
export const shortcutName = (name: string): boolean => /^[A-Za-z][A-Za-z0-9_-]{0,31}$/.test(name);
/** A first installation names its shortcut. The original one stays with every other action. */
export const choiceFits = (action: SetupAction, choice: ShortcutChoice | undefined): boolean =>
    action === 'install' ? choice !== undefined && (choice.kind !== 'named' || shortcutName(choice.name)) : choice === undefined;

/** What this window offers for the installed state (vsix-setup-interface.md section 2). */
export const DOWNLOADS = 'https://airk.ioka.io/#downloads';
export type SetupOffer = 'standalone' | 'connected' | 'install' | 'upgrade' | 'repair' | 'start' | 'update_extension' | 'wait' | 'none';
export type SetupStep =
    | { readonly kind: 'idle' }
    | { readonly kind: 'reviewing' }
    /** `id`: the approval names the review that the user saw. `changed`: the last approval was not accepted, so this is a new review. */
    | { readonly kind: 'reviewed'; readonly id: string; readonly review: Reviewed; readonly changed: boolean }
    | { readonly kind: 'working'; readonly action: SetupAction | 'start' }
    /** The receipt of a finished setup. What AIRK does now, and the next step, come from `offer`. */
    | { readonly kind: 'done'; readonly result: Completed | Reviewed }
    /** `next`: the only step that helps. `check` finds out what is installed; nothing runs before that. */
    | { readonly kind: 'failed'; readonly message: string; readonly folder?: string; readonly next?: 'check' | 'update-extension' };
export interface SetupView {
    readonly offer: SetupOffer;
    readonly platform: 'Windows' | 'macOS' | 'Linux';
    readonly sentence: string;
    /** Version and folder of the installed pair, as far as this window knows them. */
    readonly installed?: { readonly version: string; readonly program?: string };
    /** Whether this package contains an installer. Nothing offers setup before it is `present`. */
    readonly bundle: 'unknown' | 'present' | 'absent';
    readonly bundled?: { readonly version: string; readonly signed: boolean };
    /** The compatible pair is older than this package. The user can ask for an update. */
    readonly update: boolean;
    /** Why this package cannot set up AIRK. */
    readonly unavailable?: string;
    readonly step: SetupStep;
}
