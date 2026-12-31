// SPDX-License-Identifier: Apache-2.0
//! The messages between the extension host and its three views, and what both
//! sides read in a reply. No host code, so the views compile against it. Evidence requests and
//! replies, openings and preferences pass through unread: packages/ui owns them.
import type { SkillClient } from '../generated/i3';
import type { AdminUiRequest } from '../adminUiContract';
import type { SetupAction, SetupView, ShortcutChoice } from '../setup/view';

/** The user's choice for AIRK in VS Code. The browser keeps its own. */
export type Appearance = 'editor' | 'light' | 'dark';
export const APPEARANCES: readonly Appearance[] = ['editor', 'light', 'dark'];

export interface ServiceView {
    readonly kind: 'gated' | 'checking' | 'updating' | 'not_installed' | 'unverified' | 'incompatible' | 'stopped' | 'refused' | 'ready';
    readonly sentence: string;
    /** Which gate holds, so the view offers the right step. */
    readonly gate?: 'workspace_untrusted' | 'native_execution_disabled';
    /** A start of this window is on its way. */
    readonly starting: boolean;
    /** The service process that answered. A new one starts a new Admin session. */
    readonly instance?: string;
}
export interface ViewState { readonly appearance: Appearance; readonly service: ServiceView; readonly setup: SetupView }

/** Map change from an editor. `path` is absolute. */
export interface SourceSelection {
    readonly path: string; readonly name: string; readonly line: number;
    /** The one identifier that the selection or the cursor names. */
    readonly symbol: string | null;
    readonly unsaved: boolean;
}
/** The file of the active editor. `unsaved`: its buffer differs from the file on the disk. */
export interface ActiveFile { readonly path: string; readonly unsaved: boolean }
export type WorkbenchRequest = { readonly kind: 'opening'; readonly opening: unknown } | { readonly kind: 'source'; readonly source: SourceSelection };

/** The publications behind the evidence on the page, and the question that they answered. */
export interface ShownEvidence { readonly base: unknown; readonly locations: unknown; readonly context: unknown }
/** A cited file as the evidence names it. The host finds its folder on this computer itself. */
export interface OriginalAsk {
    readonly at: { readonly index_id: string; readonly source_root_id: string; readonly path: string };
    readonly location: unknown; readonly shown: ShownEvidence;
}

export type HostMessage =
    | { readonly type: 'state'; readonly state: ViewState }
    | { readonly type: 'shown' | 'hidden' }
    /** For the Workbench: another editor is active, or its file was changed or saved. */
    | { readonly type: 'active'; readonly file: ActiveFile | null }
    /** Another service process answers now, so the evidence of the earlier one ends. */
    | { readonly type: 'restarted' }
    /** Folders, groups or index state may have changed elsewhere. */
    | { readonly type: 'changed' }
    | { readonly type: 'go'; readonly path: string }
    | { readonly type: 'open'; readonly request: WorkbenchRequest }
    | { readonly type: 'appearance-menu' }
    | { readonly type: 'admin-result'; readonly requestId: string; readonly result: unknown }
    | { readonly type: 'answer'; readonly id: number; readonly value: unknown };

/** A question that the host answers once. */
export type Ask =
    | { readonly kind: 'evidence'; readonly request: unknown }
    | { readonly kind: 'tree'; readonly request: unknown }
    | { readonly kind: 'expression'; readonly request: unknown }
    | { readonly kind: 'open-original' } & OriginalAsk
    | { readonly kind: 'copy'; readonly text: string }
    | { readonly kind: 'save'; readonly name: string; readonly text: string }
    | { readonly kind: 'open-agent-file'; readonly client: SkillClient }
    /** The folders that this window has open, so that Agent setup can offer the one that AIRK indexes. */
    | { readonly kind: 'workspace-folders' }
    | { readonly kind: 'agent-setup'; readonly operation: string; readonly body: unknown };
export type Action =
    | { readonly kind: 'appearance'; readonly value: Appearance }
    | { readonly kind: 'preferences'; readonly value: unknown }
    /** An address of packages/admin/src/address.ts, or the setup page. */
    | { readonly kind: 'admin'; readonly path: string }
    /** Null shows the view as it is. */
    | { readonly kind: 'workbench'; readonly opening: unknown }
    | { readonly kind: 'check' | 'start' | 'trust' | 'enable-native' | 'update-extension' }
    /** `setup-later` is Not now. */
    | { readonly kind: 'setup-open' | 'setup-review' | 'setup-guide' | 'setup-log' | 'setup-later' }
    /** `review` is the ID of the review that the user saw. */
    | { readonly kind: 'setup-approve'; readonly review: string; readonly action: SetupAction; readonly acknowledged: boolean; readonly shortcut?: ShortcutChoice };
export type ViewMessage =
    | { readonly type: 'ready' }
    | { readonly type: 'ask'; readonly id: number; readonly ask: Ask }
    | { readonly type: 'cancel'; readonly id: number }
    | { readonly type: 'do'; readonly action: Action }
    | AdminUiRequest;

/** The service takes the access of the page back with these replies. The window and the page end their evidence for them. */
export const withdraws = (reply: { readonly kind: string; readonly code?: string; readonly details?: unknown }): boolean => reply.kind === 'cut_off' || reply.kind === 'signed_out'
    || reply.kind === 'refused' && (reply.code === 'scoped_read_unavailable' || reply.code === 'read_interrupted' || reply.code === 'read_context_changed' && (reply.details as { what?: unknown } | null | undefined)?.what === 'scope');

export type ViewName = 'folders' | 'admin' | 'workbench';
/** What the page holds before its first message. */
export interface InitialPage { readonly state: ViewState; readonly preferences: unknown; readonly path: string }
/** The extension's own page beside the shared addresses. */
export const SETUP_PATH = '/admin/setup';
