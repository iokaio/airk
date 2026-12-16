// SPDX-License-Identifier: Apache-2.0
//! The window search scope (U77, plan §8.1 "Window search scope is chosen
//! among existing indexes through the session"; contracts §2.5 W4, §3.7).
//! Choices are read read-only through the session's metadata relay
//! (`catalog_page`, kinds `indexes` and `projects`) at one catalog revision;
//! a choice is granted with `scope_select` and dropped with `scope_release`.
//! (U104) The scope is a union: every member of the checked index sets plus
//! every checked index. Applying an index that is in no index set first
//! creates a visible index set named after it (`airk library set-create
//! --index`), and the checked indexes can be saved as a new named index set;
//! nothing here creates an index or changes an agent grant. The last choice is remembered per
//! workspace and applied again after a reconnect only after the catalog is
//! read again at its current revision; a stale revision is never applied
//! blindly. A read refused `scoped_read_unavailable` (after the session's
//! one Q4 re-select) marks the scope out of date for the user to reselect.
//!
//! Without a chosen scope, airk uses the most specific stored workspace
//! default through Open admission. Otherwise it resolves one covering index
//! and the memberships that cover the folder for a window grant. A choice the
//! user applied or cleared stays in effect.
import { createHash } from 'node:crypto';
import { realpath } from 'node:fs/promises';
import * as path from 'node:path';
import { caseFold, displayPath } from '../../explorerSource';
import type { SelectedScopeObservation, SessionOutcome, WindowSelection } from '../../generated/i2';
import { catalogHex, catalogId, catalogItems, catalogObject, catalogRevision, hasMembershipReadScope, validateCatalogScope, type CatalogObject } from '../../indexingCatalog';
import type { LaunchSpec } from '../../model';
import type { OpenDefaultSelection, ReadRouteView, SearchScopeSummary } from '../../explorerContracts';
import type { AgentDefaultScope } from '../agents/index';
import type { InvokeResult } from '../session';

export const WINDOW_SCOPE_CAPABILITY = 'window-scope/1';
/** workspaceState key of the remembered choice (selection only; never a grant or lease). */
export const WINDOW_SCOPE_KEY = 'airk.windowScope.selection';
/** Native page budgets (CatalogPageRequest; MAX_SELECTION = 32, MAX_PAGE_BYTES = 48 KiB). */
export const SCOPE_PAGE_LIMIT = 16;
export const SCOPE_PAGE_BYTES = 48 * 1024;
export const SCOPE_MAX_SELECTION = 32;
const MEMBERSHIP_PAGES = 16, DISPLAY_LIMIT = 512;
/** Refusals of a window-scoped read that mean the user must choose again. */
export const WINDOW_SCOPE_REFUSALS: readonly string[] = ['scoped_read_unavailable', 'window_scope_not_granted'];
export const SCOPE_OUT_OF_DATE = 'Selection out of date. Choose what to search in Projects.';
/** workspaceState key: the user cleared the search scope; no automatic scope replaces that choice. */
export const WINDOW_SCOPE_CLEARED_KEY = 'airk.windowScope.userCleared';
/** Pages read to find the workspace index (SCOPE_PAGE_LIMIT rows each). */
const INDEX_PAGES = 32;

export class WindowScopeError extends Error {
    constructor(readonly code: string, message: string, readonly nativeResponse?: Record<string, unknown>) { super(message); this.name = 'WindowScopeError'; }
}
const refusalMessage = (code: string) => code === 'scoped_read_unavailable' ? SCOPE_OUT_OF_DATE
    : code === 'window_scope_not_granted' ? 'This window has no selection. Open Projects to choose what to search.'
    : 'AIRK could not apply the selection. Open Projects to review it and try again.';

/** The window-plane and relay methods of `AirkctlSession` this module uses. */
export interface ScopeSession {
    control(method: unknown): Promise<Record<string, unknown>>;
    scopeSelect(selection: WindowSelection): Promise<SessionOutcome>;
    scopeRelease(): Promise<SessionOutcome>;
}
/** (U104) Creates a visible index set with full-source memberships (`airk library set-create --index … --yes`).
 * (U105) Sets or clears an index's or index set's description (`airk library describe … --yes`). */
export interface ScopeLibrary {
    createSet(name: string, index_ids: readonly string[]): Promise<Record<string, unknown>>;
    describe?(kind: DescriptionKind, id: string, text: string | undefined): Promise<Record<string, unknown>>;
    resolveFolder?(folder: string): Promise<CoveringScope | WorkspaceRoute>;
}
/** (U105) What a description belongs to: an index (`--index`) or an index set (`--set`). */
export type DescriptionKind = 'index' | 'set';
/** (U105) The description bound: 1 KiB of UTF-8, newlines allowed, no other control characters. */
export const DESCRIPTION_MAX_BYTES = 1024;
/** The exact `library describe` argv: `text` sets the description, undefined clears it. */
export function describeArgv(kind: DescriptionKind, id: string, text: string | undefined): string[] {
    return ['library', 'describe', kind === 'index' ? '--index' : '--set', id, ...(text === undefined ? ['--clear'] : [`--text=${text}`]), '--yes'];
}
/** The structural `AirkctlSession.invoke` the library command runs through. */
export interface LibraryInvoker {
    invoke(argv: readonly string[], options?: { deadlineMs?: number }): Promise<InvokeResult>;
}
/** The exact `library set-create` argv for one new index set. */
export function setCreateArgv(name: string, index_ids: readonly string[]): string[] {
    return ['library', 'set-create', '--name', name, ...index_ids.flatMap(id => ['--index', id]), '--yes'];
}
function catalogChangeDocument(stdout: string) {
    if (!stdout.trim()) { return undefined; }
    try {
        const document = catalogObject(JSON.parse(stdout));
        if (document.status !== 'catalog_change' || !Array.isArray(document.steps) || !document.steps.length) { return undefined; }
        const steps = document.steps.map(catalogObject);
        if (steps.some(step => typeof step.status !== 'string' || !step.status)) { return undefined; }
        return document;
    } catch {
        return undefined;
    }
}

/** Keep the native catalog steps in order. Refusals retain the complete document under `native`. */
export function libraryCommands(session: LibraryInvoker): ScopeLibrary {
    const run = async (args: string[], fallback: string, failed: (reason: string) => string) => {
        const argv = [...args, '--output', 'json'];
        const result = await session.invoke(argv, { deadlineMs: 60_000 });
        const document = catalogChangeDocument(result.stdout);
        const transport = {
            argv, class: result.class, exitCode: result.exitCode,
            ...(!document && result.stdout ? { stdout: result.stdout } : {}),
            ...(result.stderr ? { stderr: result.stderr } : {}),
            ...(result.error ? { error: result.error } : {}),
        };
        if (result.class !== 'success' || !document) {
            const code = result.error?.code && /^[a-z0-9_]{1,128}$/.test(result.error.code) ? result.error.code : fallback;
            const reason = result.error?.message ?? (result.class === 'success' ? 'AIRK returned an invalid catalog change document.' : result.class);
            throw new WindowScopeError(code, failed(reason), {
                ...transport, status: 'refused', code, ...(document ? { native: document } : {}),
            });
        }
        return { ...document, ...transport };
    };
    return {
        resolveFolder: async folder => {
            const argv = ['--root', folder, 'scope', 'resolve', '--output', 'json'];
            const reply = await session.invoke(argv);
            if (reply.class !== 'success') {
                throw new WindowScopeError(reply.error?.code ?? reply.class,
                    reply.error?.message ?? 'AIRK could not determine what this folder can search. Review its default in Projects.',
                    catalogObject(reply.error?.native ?? {}));
            }
            const body = catalogObject(JSON.parse(reply.stdout));
            if (typeof body.workspace === 'string' && body.workspace) {
                const stored = catalogObject(body.default);
                if (typeof stored.folder !== 'string' || !Number.isSafeInteger(stored.applied_unix_ms)) {
                    throw new WindowScopeError('session_invalid_response', 'AIRK gave an answer about the stored folders that this window cannot use. Try again.');
                }
                return { workspace: body.workspace, workspaceDefault: JSON.stringify(stored) };
            }
            const selection = catalogObject(body.selection);
            const indexes = ids(selection.index_ids, 'idx_'), projects = ids(selection.project_ids, 'prj_');
            if (indexes.length !== 1 || !projects.length || typeof body.index_name !== 'string' || !body.index_name
                || typeof body.index_root !== 'string' || !body.index_root) {
                throw new WindowScopeError('session_invalid_response', 'AIRK gave an answer about the folders of this window that it cannot use. Try again.');
            }
            return {
                selection: { namespace: catalogHex(selection.namespace), expected_catalog_revision: catalogRevision(selection.expected_catalog_revision),
                    index_ids: indexes, project_ids: projects },
                index: { id: indexes[0], name: body.index_name, root: body.index_root },
            };
        },
        createSet: (name, index_ids) => run(setCreateArgv(name, index_ids), 'index_set_create_failed', reason => `Could not create the project "${name}". ${reason}`),
        describe: (kind, id, text) => run(describeArgv(kind, id, text), 'description_change_failed',
            reason => `The description was not ${text === undefined ? 'cleared' : 'saved'}: ${reason}`),
    };
}
export interface ScopeStore { get<T>(key: string): T | undefined; update(key: string, value: unknown): PromiseLike<void> }
/** What a window-scope launch spec is built from (the verified installation). */
export interface ScopeBase { readonly command: string; readonly installDir: string; readonly root: string }

/** The choices the Indexing page renders (`CatalogView.searchScope`). */
export interface SearchScopeChoices {
    indexes: CatalogObject[]; projects: CatalogObject[]; selectedIndexIds: string[]; selectedProjectIds: string[];
    active: boolean; outOfDate?: boolean; namespace?: string; revision?: number;
    /** (U104) The applied scope is the automatic one (U103); applying it makes it the user's choice. */
    automatic?: boolean;
    indexContinuation?: CatalogObject | null; projectContinuation?: CatalogObject | null;
    indexResponses?: CatalogObject[]; projectResponses?: CatalogObject[]; responses: CatalogObject[];
    /** Index → the index sets that grant it read authority, from every membership at `revision` (U103).
     * Absent or incomplete: the Indexing page leaves validation to the service. */
    indexSets?: Record<string, string[]>; indexSetsComplete?: boolean; indexSetsError?: string; membershipResponses?: CatalogObject[];
}
interface WorkspaceRoute { readonly workspace: string; readonly workspaceDefault: string }
interface CoveringScope {
    readonly selection: WindowSelection;
    readonly index: { readonly id: string; readonly name: string; readonly root: string };
}
interface Active {
    readonly selection: WindowSelection; readonly scopeIdentity: string; readonly catalogRevision: number;
    readonly expiresAtMs: number; readonly label: string; readonly explicit: boolean;
    readonly kind: GrantKind;
    /** What the user checked (the Indexing page shows only these); the granted selection may add sets or members. */
    readonly chosenIndexIds: readonly string[]; readonly chosenProjectIds: readonly string[];
    /** Granted automatically for the workspace index (never remembered as the user's choice). */
    readonly auto?: { readonly folder: string; readonly index: CoveringScope['index'] };
    /** Scope labels displayed by the Agents view. */
    readonly agent: AgentDefaultScope;
    /** The projects that were chosen with all their folders, so a folder that they gain is part of the choice. */
    readonly whole: readonly string[];
    readonly mode?: Mode;
}
/** What one more read of the catalog found about the folders of this window (decision 155). */
export type FolderCheck = 'none' | 'unchanged' | 'same' | 'changed' | 'gone' | 'unconfirmed';
/** Per index, everything that decides what may be read of it. */
type Folders = ReadonlyMap<string, string>;
export type WorkspaceDefaultChange = (
    { readonly kind: 'apply'; readonly scope: AgentDefaultScope } | { readonly kind: 'clear' }
) & { readonly reviewedFolders?: readonly string[] };
/** Only explicit Search scope Apply or Clear carries a workspace default change. */
export type ScopeSelectionChange = WorkspaceDefaultChange | { readonly kind: 'transient' | 'management' | 'automatic' | 'restore' };
/** `resolved`: the index sets were derived from picked indexes, so they are derived again on restore.
 * `union` (U104): `project_ids`/`index_ids` are the checked sets and indexes, granted as a union;
 * without it (earlier records, Recommendations and agent drafts) the checked indexes narrow the sets. */
interface Remembered { installId?: string; namespace: string; project_ids: string[]; index_ids: string[]; explicit: boolean; resolved?: boolean; union?: boolean }
interface GrantOptions { readonly chosenProjectIds: readonly string[]; readonly chosenIndexIds: readonly string[]; readonly label: string;
    readonly remember?: Omit<Remembered, 'namespace'>; readonly auto?: { readonly folder: string; readonly index: CoveringScope['index'] };
    readonly agent: AgentDefaultScope; readonly kind: GrantKind; readonly check?: () => void; readonly reviewedFolders?: readonly string[];
    readonly whole?: readonly string[]; readonly mode?: Mode;
    /** The same choice again, after its folders changed. Nothing is stored or announced as a new choice. */
    readonly again?: boolean }
type GrantKind = 'apply' | 'transient' | 'management' | 'automatic' | 'restore';
type Mode = 'union' | 'exact';
const sameSet = (left: readonly string[], right: readonly string[]) => left.length === right.length && left.every(item => right.includes(item));

function ids(value: unknown, prefix: 'idx_' | 'prj_'): string[] {
    if (value === undefined || value === null) { return []; }
    if (!Array.isArray(value)) { throw new WindowScopeError('window_scope_selection_invalid', 'AIRK could not use this selection. Open Projects and choose again.'); }
    const out = value.map(item => { try { return catalogId(item, prefix); } catch { throw new WindowScopeError('window_scope_selection_invalid', 'AIRK could not use this selection. Open Projects and choose again.'); } });
    if (new Set(out).size !== out.length || out.length > SCOPE_MAX_SELECTION) {
        throw new WindowScopeError('window_scope_selection_invalid', `Choose at most ${SCOPE_MAX_SELECTION} distinct indexes and ${SCOPE_MAX_SELECTION} distinct projects.`);
    }
    return out;
}
function remembered(value: unknown): Remembered | undefined {
    const item = value as Partial<Remembered> | undefined;
    try {
        if (!item || typeof item !== 'object' || typeof item.explicit !== 'boolean') { return undefined; }
        return { ...(typeof item.installId === 'string' ? { installId: catalogHex(item.installId) } : {}), namespace: catalogHex(item.namespace), project_ids: ids(item.project_ids, 'prj_'), index_ids: ids(item.index_ids, 'idx_'), explicit: item.explicit,
            ...(item.resolved === true ? { resolved: true } : {}), ...(item.union === true ? { union: true } : {}) };
    } catch { return undefined; }
}
/** A stable 64-hex key of one selection (Workbench history), independent of the catalog revision. */
export function windowScopeKey(selection: Pick<WindowSelection, 'namespace' | 'index_ids' | 'project_ids'>): string {
    return createHash('sha256').update(`airk/window-scope/1\u0000${JSON.stringify([selection.namespace, [...selection.project_ids].sort(), [...selection.index_ids].sort()])}`).digest('hex');
}

/** (U105) A stable 64-hex key of one explicit open selection (Workbench history); names are kept as given. */
export function openSelectionKey(selection: { readonly indexes: readonly string[]; readonly sets: readonly string[] }): string {
    return createHash('sha256').update(`airk/workbench-open-selection/1\u0000${JSON.stringify([[...selection.indexes].sort(), [...selection.sets].sort()])}`).digest('hex');
}
/** (U105) The Workbench entry reading explicitly named indexes and index sets (`--index`/`--set`):
 * no project, session or window grant is named; `service.project` only carries the history key. */
export function openSelectionSpec(base: ScopeBase, selection: { readonly indexes: readonly string[]; readonly sets: readonly string[] }, label: string): LaunchSpec {
    const key = openSelectionKey(selection);
    return { command: base.command, root: base.root, dataDir: '', collection: 'open-selection', name: `Named: ${label}`,
        service: { installDir: base.installDir, project: key }, openSelection: { key, label, indexes: [...selection.indexes], sets: [...selection.sets] } };
}

export class WindowScope {
    private choices?: SearchScopeChoices;
    private current?: Active;
    private stale = false;
    private managementRelease?: string | true;
    private reads = 0;
    private restoring?: Promise<void>;
    private resuming?: Promise<boolean>;
    private observedSelection?: SelectedScopeObservation;
    /** The identities that the service gave this grant while its folders stayed the same. The first one names them all. */
    private identities: string[] = [];
    private noted?: { readonly held: Active; readonly folders: Promise<Folders | undefined> };
    private following?: Promise<FolderCheck>;
    private changes = '';
    private route?: ReadRouteView;
    private resolving?: { folder: string; work: Promise<void> };
    /** The latest automatic resolution; an older one never grants (U103). */
    private defaultTicket = 0;
    /** The folder the current route describes. */
    private routeFolder?: string;
    private readonly listeners = new Set<() => void>();
    private readonly agentListeners = new Set<(change: ScopeSelectionChange) => void>();
    /** Changes on every published change (the Explorer's delivery tag). */
    generation = 0;

    constructor(private readonly session: ScopeSession, private readonly capabilities: () => readonly string[] | undefined,
        private readonly store: ScopeStore, private readonly base: () => ScopeBase | undefined, private readonly log: (line: string) => void = () => {},
        private readonly library?: ScopeLibrary, private readonly installId: () => string | undefined = () => undefined,
        private readonly workspaceFolders?: () => readonly string[]) {}

    available(): boolean { return this.capabilities()?.includes(WINDOW_SCOPE_CAPABILITY) === true; }
    onDidChange(listener: () => void): { dispose(): void } { this.listeners.add(listener); return { dispose: () => { this.listeners.delete(listener); } }; }
    private changed(): void { this.generation++; for (const listener of [...this.listeners]) { try { listener(); } catch { /* Listener failures stay local. */ } } }
    onDidChangeSelection(listener: (change: ScopeSelectionChange) => void): { dispose(): void } {
        this.agentListeners.add(listener); return { dispose: () => { this.agentListeners.delete(listener); } };
    }
    private selectionChanged(change: ScopeSelectionChange): void {
        for (const listener of [...this.agentListeners]) { try { listener(change); } catch { /* Listener failures stay local. */ } }
    }
    /** Scope of the live window grant for the Agents view. Stored defaults are read separately. */
    agentDefaultScope(): AgentDefaultScope | undefined {
        const current = this.active ? this.current : undefined;
        return current ? { index_ids: [...current.agent.index_ids], project_ids: [...current.agent.project_ids] } : undefined;
    }
    /** (U105) Name and description of a loaded choice (undefined when not loaded). */
    choiceInfo(kind: DescriptionKind, id: string): { name?: string; description?: string } | undefined {
        const row = (kind === 'index' ? this.choices?.indexes : this.choices?.projects)?.find(item => item.id === id);
        if (!row) { return undefined; }
        return { ...(typeof row.name === 'string' && row.name ? { name: row.name } : {}), ...(typeof row.description === 'string' && row.description ? { description: row.description } : {}) };
    }
    /** (U105) Read the choices when none are loaded (names for the Agents screen); a failure leaves ids. */
    async loadChoices(): Promise<void> {
        if (this.choices || !this.available()) { return; }
        try { await this.readSearchScope(); } catch (error) { this.log(`AIRK: search choices for agent names could not be read: ${error instanceof Error ? error.message : String(error)}`); }
    }
    private require(): void {
        if (!this.available()) { throw new WindowScopeError('window_scope_unavailable', 'This version of AIRK Service cannot set what this window searches. Check the installation in Service and recovery.'); }
    }

    /** A held automatic grant admits reads only for its resolved folder. */
    get active(): boolean {
        return this.available() && !!this.current && (!this.current.auto ||
            this.current.auto.folder === this.routeFolder && this.route?.state === 'scope');
    }
    /** Identity of the granted scope (changes reset evidence); undefined without one. */
    identity(): string | undefined {
        if (!this.active) return undefined;
        const { namespace, project_ids, index_ids } = this.current!.selection;
        return JSON.stringify([this.identities[0], namespace, project_ids, index_ids]);
    }
    /** The name of these folders for as long as they stay the same, also when another project changes the catalog. */
    foldersId(): string | undefined { return this.active && !this.stale ? this.identities[0] : undefined; }
    /** Whether an earlier read of this window had the same folders as the grant has now. */
    sameFolders(scopeIdentity: unknown): boolean {
        return this.active && !this.stale && typeof scopeIdentity === 'string' && this.identities.includes(scopeIdentity);
    }
    /** What the last change of the folders added and removed. It is told once. */
    takeChanges(): string { const { changes } = this; this.changes = ''; return changes; }
    /** Exact native combined-read observation captured from a current scoped result. */
    selectedScopeObservation(): SelectedScopeObservation | undefined {
        const current = this.active && !this.stale ? this.current : undefined;
        return current ? structuredClone(this.observedSelection) : undefined;
    }
    /** Admit only a native result for the exact current W4 selection; no TS reconstruction is allowed. */
    observeSelectedScope(value: unknown): void {
        if (!this.active || !value || typeof value !== 'object' || Array.isArray(value)) return;
        const observed = value as SelectedScopeObservation, current = this.current!;
        if (!Array.isArray(observed.index_ids) || !Array.isArray(observed.project_ids)
            || observed.selection?.owner !== 'window' || observed.selection.scope_identity !== current.scopeIdentity
            || observed.selection.catalog_revision !== current.catalogRevision
            || JSON.stringify([...observed.index_ids].sort()) !== JSON.stringify([...current.selection.index_ids].sort())
            || JSON.stringify([...observed.project_ids].sort()) !== JSON.stringify([...current.selection.project_ids].sort())
            || observed.member_availability !== 'report' || typeof observed.identity !== 'string' || !/^[0-9a-f]{64}$/.test(observed.identity)) return;
        this.observedSelection = structuredClone(observed);
    }
    /** Public immutable epoch for retry validation; never the service's lease or nonce. */
    retryScope():unknown {
        const current=this.active&&!this.stale?this.current:undefined;
        return current ? {window_scope_selection:structuredClone(current.selection),scope_identity:current.scopeIdentity}
            : this.route?.state === 'workspace' ? { workspace: this.route.workspace, default: this.route.workspaceDefault } : undefined;
    }
    /** The user's checked choice (not the members or sets the grant added). */
    searchScopeSelection(): { index_ids: string[]; project_ids: string[]; active: boolean } {
        const current = this.active ? this.current : undefined;
        return { index_ids: [...current?.chosenIndexIds ?? []], project_ids: [...current?.chosenProjectIds ?? []], active: this.active };
    }
    /** How this window's index is read when no scope was chosen (U103); undefined until resolved. */
    readRoute(): ReadRouteView | undefined { return this.available() ? this.route : undefined; }
    /**
     * The exact effective selection of a stored workspace default, resolved from the catalog at its
     * current revision before an Open read is sent (never from the read's reply): its direct indexes
     * plus the scoped members of its index sets, with those sets as Projects. `via` names, for each
     * index reached only through sets, the sets that grant it; a directly named index reads whole.
     */
    async openDefaultSelection(workspaceDefault: string): Promise<OpenDefaultSelection> {
        const { direct: _direct, namespace: _namespace, ...selection } = await this.storedSelection(workspaceDefault);
        return selection;
    }
    private async storedSelection(workspaceDefault: string): Promise<OpenDefaultSelection & { direct: string[]; namespace: string }> {
        let stored: CatalogObject;
        try { stored = catalogObject(JSON.parse(workspaceDefault)); }
        catch { throw new WindowScopeError('window_scope_selection_invalid', 'The stored workspace default is invalid.'); }
        const direct = ids(stored.index_ids, 'idx_'), sets = ids(stored.index_set_ids, 'prj_');
        if (!direct.length && !sets.length) throw new WindowScopeError('window_scope_selection_invalid', 'The stored workspace default names no index.');
        const current = catalogObject((await this.page({ kind: 'indexes', index_id: null, project_id: null, after: null, expected_catalog_revision: null })).page);
        const expected = catalogRevision(current.revision), namespace = catalogHex(current.namespace);
        const via: Record<string, string[]> = {};
        for (const set of sets) {
            for (const index of await this.members([set], expected, namespace)) {
                if (!direct.includes(index)) { (via[index] ??= []).push(set); }
            }
        }
        return { revision: expected, indexes: [...direct, ...Object.keys(via)], projects: sets, via, direct, namespace };
    }
    /**
     * Re-resolve this window's folder after an Open read. False when the stored default is no longer
     * the one the read was sent under; the route then resolves again, so the window stops presenting
     * evidence from the earlier default as current.
     */
    async confirmWorkspaceDefault(route: { readonly workspace?: string; readonly workspaceDefault?: string }): Promise<boolean> {
        const folder = this.routeFolder;
        if (!folder || !this.library?.resolveFolder || !this.available()) return false;
        const resolved = await this.library.resolveFolder(folder);
        const same = 'workspace' in resolved && resolved.workspace === route.workspace && resolved.workspaceDefault === route.workspaceDefault;
        if (!same && folder === this.routeFolder && this.route?.state === 'workspace' && this.route.workspaceDefault === route.workspaceDefault) {
            this.setRoute({ state: 'checking' });
            void this.ensureDefault(folder);
        }
        return same;
    }
    /** Display locations for indexes already named by an admitted open read. */
    async openIndexRoots(indexes: unknown, revision: unknown): Promise<(CoveringScope['index'] & { collection: string })[]> {
        return Promise.all(ids(indexes, 'idx_').map(async id => {
            const index = await this.openCatalogDetail({ kind: 'index', id }, revision), backing = catalogObject(index.backing);
            if (index.tombstone !== false || typeof index.name !== 'string' || typeof backing.root !== 'string' || typeof backing.collection !== 'string') {
                throw new WindowScopeError('scoped_read_unavailable', 'The index changed while loading source locations.');
            }
            return { id, name: index.name, root: backing.root, collection: backing.collection };
        }));
    }
    async openSourceRoot(indexId: string, rootId: string, revision: unknown): Promise<CatalogObject> {
        const source = await this.openCatalogDetail({ kind: 'source', id: catalogId(rootId, 'src_') }, revision);
        if (source.index_id !== indexId || source.enabled !== true) {
            throw new WindowScopeError('scoped_read_unavailable', 'The source root changed while loading search results.');
        }
        return source;
    }
    async openMembership(indexId: string, projectId: string, revision: unknown): Promise<CatalogObject> {
        return this.openCatalogDetail({ kind: 'membership', index_id: catalogId(indexId, 'idx_'),
            project_id: catalogId(projectId, 'prj_') }, revision);
    }
    /** Display metadata for a project already admitted by the current window grant. */
    async projectDisplayName(id: string): Promise<string | undefined> {
        const project = catalogId(id, 'prj_'), selection = this.managementSelection();
        if (!selection?.project_ids.includes(project)) return;
        const identity = this.identity(), choices = this.choices;
        const cached = choices?.namespace === selection.namespace && choices.revision === selection.expected_catalog_revision
            ? choices.projects.find(value => value.id === project) : undefined;
        const row = cached ?? await this.openCatalogDetail({ kind: 'project', id: project }, selection.expected_catalog_revision, selection.namespace);
        if (identity === this.identity() && this.managementSelection() && typeof row?.name === 'string' && row.name) return row.name;
    }
    /** Names and membership for the preview's pinned catalog revision, independent of the Evidence tree. */
    async previewScopeNames(scope: SelectedScopeObservation) {
        const held = this.managementSelection();
        if (!held || this.current?.scopeIdentity !== scope.selection.scope_identity
            || held.expected_catalog_revision !== scope.selection.catalog_revision) return;
        const identity = this.identity();
        const { namespace, expected_catalog_revision: revision } = held;
        const name = async (kind: 'project' | 'index', id: string) => {
            try {
                const row = await this.openCatalogDetail({ kind, id }, revision, namespace);
                return typeof row.name === 'string' && row.name ? row.name : undefined;
            } catch { return undefined; }
        };
        const [projects, folders] = await Promise.all([
            Promise.all(scope.project_ids.map(async id => {
                const projectName = name('project', id);
                const members = await this.members([id], revision, namespace).catch(() => undefined);
                return { id, name: await projectName, members };
            })),
            Promise.all(scope.index_ids.map(async id => ({ id, name: await name('index', id) }))),
        ]);
        if (identity !== this.identity() || !this.managementSelection()) return;
        return { projects, folders };
    }
    private async openCatalogDetail(entity: { kind: 'index' | 'source' | 'project'; id: string } |
        { kind: 'membership'; index_id: string; project_id: string }, revision: unknown, namespace?: string): Promise<CatalogObject> {
        const expected = catalogRevision(revision);
        const answer = await this.session.control({ catalog_detail: { entity, expected_catalog_revision: expected } });
        const detail = catalogObject(answer.detail), item = catalogObject(detail.item), value = catalogObject(item.value);
        const matches = 'id' in entity ? value.id === entity.id
            : value.index_id === entity.index_id && value.project_id === entity.project_id;
        if (answer.status !== 'catalog_detail' || detail.revision !== expected || (namespace !== undefined && detail.namespace !== namespace)
            || item.kind !== entity.kind || !matches) {
            throw new WindowScopeError('scoped_read_unavailable', 'The indexed folders changed while they were read. Try again.');
        }
        return value;
    }
    automaticIndex(): CoveringScope['index'] | undefined {
        return this.active && !this.stale ? this.current?.auto?.index : undefined;
    }
    /** The actual active grant, including members expanded by the native scope owner. */
    managementSelection(): WindowSelection | undefined {
        if (!this.available() || !this.active || this.stale || !this.current) return undefined;
        const selection = this.current.selection;
        return { ...selection, index_ids: [...selection.index_ids], project_ids: [...selection.project_ids] };
    }
    searchScopeChoices(): SearchScopeChoices | undefined {
        if (!this.choices) { return undefined; }
        const selection = this.searchScopeSelection();
        return { ...this.choices, selectedIndexIds: selection.index_ids, selectedProjectIds: selection.project_ids, active: selection.active, outOfDate: this.stale,
            ...(selection.active && this.current?.auto ? { automatic: true } : {}) };
    }
    searchScopeSummary(): SearchScopeSummary {
        const available = this.available(), current = this.active ? this.current : undefined;
        const route = this.readRoute();
        return {
            available, active: !!current, outOfDate: available && this.stale, remembered: !!remembered(this.store.get(WINDOW_SCOPE_KEY)),
            ...(current?.auto ? { automatic: true } : {}),
            ...(current ? { label: current.label, indexIds: current.selection.index_ids, projectIds: current.selection.project_ids,
                scopeIdentity: current.scopeIdentity, catalogRevision: current.catalogRevision } : {}),
            ...(route ? { route: { ...route } } : {}),
        };
    }
    /** The Workbench entry and exact binding for the granted scope. */
    spec(): LaunchSpec | undefined {
        const current = this.active ? this.current : undefined, base = this.base();
        if (!current || !base) { return undefined; }
        const key = windowScopeKey(current.selection);
        return { command: base.command, root: base.root, dataDir: '', collection: 'window-scope', name: `This window: ${current.label}`,
            service: { installDir: base.installDir, project: key }, windowScope: { key, label: current.label,
                grantAnchor: current.scopeIdentity, outOfDate: this.stale } };
    }

    /** Read the choices: both kinds' first pages at one catalog revision, or the next page of one kind. */
    async readSearchScope(kind?: 'indexes' | 'projects', next = false): Promise<SearchScopeChoices> {
        this.require();
        const sequence = ++this.reads;
        const prior = this.choices;
        if (next && (!prior || !kind)) { throw new WindowScopeError('catalog_continuation_unavailable', 'Load the search choices first.'); }
        let choices: SearchScopeChoices = next ? { ...prior! } : { indexes: [], projects: [], selectedIndexIds: [], selectedProjectIds: [], active: false, responses: [] };
        for (const category of next ? [kind!] : ['indexes', 'projects'] as const) {
            const continuation = category === 'indexes' ? choices.indexContinuation : choices.projectContinuation;
            if (next && !continuation) { throw new WindowScopeError('catalog_continuation_unavailable', 'No more choices to load.'); }
            const expected = choices.revision ?? null;
            const response = await this.page({ kind: category, index_id: null, project_id: null, after: next ? continuation : null, expected_catalog_revision: expected });
            if (sequence !== this.reads) { throw new WindowScopeError('request_superseded', 'A newer read of the search choices replaced this one.'); }
            const body = catalogObject(response.page), namespace = catalogHex(body.namespace), revision = catalogRevision(body.revision);
            if (choices.namespace !== undefined && (namespace !== choices.namespace || revision !== choices.revision)) {
                throw new WindowScopeError('catalog_revision_changed_refresh', 'The list of projects and indexes changed. Refresh Projects and choose again.');
            }
            const rows = catalogItems(response), expectedKind = category === 'indexes' ? 'index' : 'project';
            if (rows.some(row => row.kind !== expectedKind)) { throw new WindowScopeError('crossed_search_scope_page', 'AIRK gave a list that this window cannot use. Try again.'); }
            const cursor = body.continuation === null || body.continuation === undefined ? null : catalogObject(body.continuation);
            if (cursor && (cursor.namespace !== namespace || cursor.revision !== revision || cursor.kind !== category || cursor.index_id !== null || cursor.project_id !== null
                || next && JSON.stringify(cursor) === JSON.stringify(continuation))) {
                throw new WindowScopeError('crossed_search_scope_continuation', 'AIRK gave a list that this window cannot use. Try again.');
            }
            const values = [...(next ? category === 'indexes' ? choices.indexes : choices.projects : []), ...rows.map(row => row.value)];
            if (new Set(values.map(value => value.id)).size !== values.length) { throw new WindowScopeError('search_scope_duplicate_items', 'The service listed a choice twice.'); }
            if (values.length > DISPLAY_LIMIT) { throw new WindowScopeError('search_scope_display_limit', `At most ${DISPLAY_LIMIT} choices are shown.`); }
            choices = category === 'indexes'
                ? { ...choices, namespace, revision, indexes: values, indexContinuation: cursor, indexResponses: [...(next ? choices.indexResponses ?? [] : []), response] }
                : { ...choices, namespace, revision, projects: values, projectContinuation: cursor, projectResponses: [...(next ? choices.projectResponses ?? [] : []), response] };
            choices.responses = [...choices.indexResponses ?? [], ...choices.projectResponses ?? [], ...choices.membershipResponses ?? []];
        }
        this.choices = choices; this.changed();
        return this.searchScopeChoices()!;
    }

    /** The Explorer keeps its U104 union and can create a visible set for an index with no set. */
    async applySearchScope(selection: Record<string, unknown>, reviewed?: { namespace: string; revision: number }): Promise<Record<string, unknown>> {
        this.require();
        const reviewedFolders = this.workspaceFolders?.().slice();
        const project_ids = ids(selection.project_ids, 'prj_'), index_ids = ids(selection.index_ids, 'idx_');
        await this.settled();
        const choices = this.choices;
        if (reviewed && (choices?.namespace !== reviewed.namespace || choices.revision !== reviewed.revision)) {
            throw new WindowScopeError('catalog_revision_changed_refresh', SCOPE_OUT_OF_DATE);
        }
        if (!project_ids.length && !index_ids.length) { await this.clearSearchScope(reviewedFolders); return { status: 'scope_released' }; }
        if (choices?.namespace === undefined || choices.revision === undefined) { throw new WindowScopeError('search_scope_choices_required', 'Load the search choices first.'); }
        const result = await this.grantChoice(choices.namespace, choices.revision, project_ids, index_ids, reviewed ? 'exact' : 'union', !reviewed, 'apply', reviewedFolders);
        this.managementRelease = undefined;
        await this.store.update(WINDOW_SCOPE_CLEARED_KEY, undefined);
        return result;
    }

    /** Apply or release only the live window grant at the catalog revision reviewed in Management. */
    async applyManagementSelection(selection: Record<string, unknown>, reviewed: { namespace: string; revision: number }): Promise<Record<string, unknown>> {
        this.require();
        const projects = ids(selection.project_ids, 'prj_'), indexes = ids(selection.index_ids, 'idx_');
        await this.settled();
        await this.restoring;
        const installation = this.installId() ?? true;
        const check = () => {
            if ((this.installId() ?? true) !== installation || this.choices?.namespace !== reviewed.namespace || this.choices.revision !== reviewed.revision) {
                throw new WindowScopeError('catalog_revision_changed_refresh', SCOPE_OUT_OF_DATE);
            }
        };
        check();
        if (projects.length || indexes.length) {
            const result = await this.grantChoice(reviewed.namespace, reviewed.revision, projects, indexes, 'exact', false, 'management');
            this.managementRelease = undefined;
            return result;
        }
        await this.releaseScope(check);
        this.managementRelease = installation;
        this.route = { state: 'cleared' };
        this.changed();
        this.selectionChanged({ kind: 'management' });
        return { status: 'scope_released' };
    }

    /** Search one project in this window after the person agreed to it. Only the live grant changes. */
    async selectProject(id: string): Promise<Record<string, unknown>> {
        this.require();
        const project = catalogId(id, 'prj_');
        await this.settled();
        let choices = await this.readSearchScope();
        while (choices.projectContinuation && !choices.projects.some(row => row.id === project)) {
            choices = await this.readSearchScope('projects', true);
        }
        return this.applyManagementSelection({ project_ids: [project] }, { namespace: choices.namespace!, revision: choices.revision! });
    }

    /** (U104) Save the checked indexes and the members of the checked index sets as a new named index set. */
    async saveIndexSet(nameInput: unknown, selection: Record<string, unknown>): Promise<Record<string, unknown>> {
        this.require();
        const name = typeof nameInput === 'string' ? nameInput.trim() : '';
        if (!name || name.length > 128 || /[\u0000-\u001f\u007f]/.test(name)) { throw new WindowScopeError('index_set_name_required', 'Enter a name for the new project (at most 128 characters).'); }
        if (!this.library) { throw new WindowScopeError('index_set_create_unavailable', 'Open Projects in AIRK Management to create a project.'); }
        const project_ids = ids(selection.project_ids, 'prj_'), index_ids = ids(selection.index_ids, 'idx_');
        await this.settled();
        const choices = this.choices;
        if (choices?.namespace === undefined || choices.revision === undefined) { throw new WindowScopeError('search_scope_choices_required', 'Load the search choices first.'); }
        const members = project_ids.length ? await this.members(project_ids, choices.revision, choices.namespace) : [];
        const all = [...index_ids, ...members.filter(id => !index_ids.includes(id))];
        if (!all.length) { throw new WindowScopeError('window_scope_empty', 'Choose at least one index or a project with indexes before saving a new project.'); }
        const outcome = await this.library.createSet(name, all);
        await this.readSearchScope(); await this.readIndexSets();
        return outcome;
    }

    /** (U105) Set (`text`) or clear (undefined) the description of an index or index set, then read the choices again. */
    async describe(kindInput: unknown, idInput: unknown, textInput: unknown): Promise<Record<string, unknown>> {
        this.require();
        if (kindInput !== 'index' && kindInput !== 'set') { throw new WindowScopeError('description_target_invalid', 'In AIRK Management, choose an index in Indexes and sources or a project in Projects.'); }
        const kind: DescriptionKind = kindInput;
        let id: string;
        try { id = catalogId(idInput, kind === 'index' ? 'idx_' : 'prj_'); } catch { throw new WindowScopeError('description_target_invalid', 'In AIRK Management, choose an index in Indexes and sources or a project in Projects.'); }
        const text = textInput === undefined ? undefined : typeof textInput === 'string' ? textInput : null;
        if (text === null || text !== undefined && (!text.trim() || new TextEncoder().encode(text).length > DESCRIPTION_MAX_BYTES || /[\u0000-\u0009\u000b-\u001f\u007f]/.test(text))) {
            throw new WindowScopeError('description_invalid', `A description is 1 to ${DESCRIPTION_MAX_BYTES} bytes of text; line breaks are allowed, other control characters are not.`);
        }
        if (!this.library?.describe) { throw new WindowScopeError('description_unavailable', 'Editing descriptions is not available in this window.'); }
        const outcome = await this.library.describe(kind, id, text);
        await this.readSearchScope(); await this.readIndexSets();
        return outcome;
    }

    /** Grant the exact reviewed scope for a Workbench draft at the current revision. */
    async selectTransient(project_ids: readonly string[] | undefined, index_ids: readonly string[] | undefined): Promise<Record<string, unknown>> {
        this.require();
        const projects = ids(project_ids, 'prj_'), indexes = ids(index_ids, 'idx_');
        if (!projects.length && !indexes.length) { throw new WindowScopeError('window_scope_project_required', 'The suggested selection has no index or project. Open Projects in AIRK Management to choose what to search.'); }
        await this.settled();
        await this.readSearchScope();
        return this.grantChoice(this.choices!.namespace!, this.choices!.revision!, projects, indexes, 'exact', false, 'transient');
    }

    /** Every membership at the loaded revision (bounded pages): which index sets hold each index.
     * A failure is kept as its code; the choices stay usable and the service validates Apply. */
    async readIndexSets(): Promise<void> {
        const choices = this.choices;
        if (!this.available() || choices?.namespace === undefined || choices.revision === undefined) { return; }
        const { namespace, revision } = choices, sets: Record<string, string[]> = {}, responses: CatalogObject[] = [];
        let after: CatalogObject | null = null, complete = false, error: string | undefined;
        try {
            for (let page = 0; page < INDEX_PAGES; page++) {
                const response = await this.page({ kind: 'memberships', index_id: null, project_id: null, after, expected_catalog_revision: revision });
                const body = catalogObject(response.page);
                if (catalogHex(body.namespace) !== namespace || catalogRevision(body.revision) !== revision) {
                    throw new WindowScopeError('catalog_revision_changed_refresh', 'The list of projects and indexes changed. Refresh Projects and choose again.');
                }
                responses.push(response);
                for (const row of catalogItems(response)) {
                    if (row.kind !== 'membership') { throw new WindowScopeError('crossed_index_set_membership', 'AIRK gave a list that this window cannot use. Try again.'); }
                    const index = catalogId(row.value.index_id, 'idx_'), set = catalogId(row.value.project_id, 'prj_');
                    if (!hasMembershipReadScope(row.value.scope)) { continue; }
                    const held = sets[index] ??= [];
                    if (!held.includes(set)) { held.push(set); }
                }
                if (body.continuation === null || body.continuation === undefined) { complete = true; break; }
                after = catalogObject(body.continuation);
            }
        } catch (failure) {
            error = failure instanceof WindowScopeError ? failure.code : 'index_set_read_failed';
            this.log(`AIRK: project memberships could not be read (${error}).`);
        }
        if (this.choices !== choices) { return; }
        this.choices = { ...choices, indexSets: sets, indexSetsComplete: complete && !error, membershipResponses: responses,
            ...(error ? { indexSetsError: error } : {}), responses: [...choices.indexResponses ?? [], ...choices.projectResponses ?? [], ...responses] };
        this.changed();
    }

    /** Explicit Clear releases the grant and removes the remembered and stored defaults. */
    async clearSearchScope(reviewedFolders = this.workspaceFolders?.().slice()): Promise<void> {
        await this.settled();
        await this.releaseScope();
        this.managementRelease = undefined;
        await this.store.update(WINDOW_SCOPE_KEY, undefined);
        await this.store.update(WINDOW_SCOPE_CLEARED_KEY, this.installId() ?? true);
        if (this.route) { this.route = { state: 'cleared' }; }
        this.changed();
        this.selectionChanged({ kind: 'clear', ...(reviewedFolders && { reviewedFolders }) });
    }

    private async releaseScope(check?: () => void): Promise<void> {
        check?.();
        if (this.available()) {
            const outcome = await this.session.scopeRelease();
            check?.();
            if (outcome.status === 'refused') { throw new WindowScopeError(outcome.code, refusalMessage(outcome.code)); }
            if (outcome.status !== 'scope_released') { throw new WindowScopeError('session_invalid_response', 'The AIRK session answered the release unexpectedly.'); }
        }
        this.current = undefined; this.identities = []; this.noted = undefined; this.observedSelection = undefined; this.stale = false;
    }

    /**
     * Grant a checked choice. `union` (U104): the members of `project_ids` plus every index of `index_ids`
     * that is not one of them, the latter through the index sets that hold it (added to the grant); with
     * no extra index the grant names the sets' members. `exact`: the indexes narrow the sets (Recommendations,
     * agent drafts and earlier remembered choices). Without sets both read the indexes through their sets.
     * `create`: an index in no index set first gets a visible index set named after it, then the catalog is
     * read again and the choice granted at its new revision.
     */
    private async grantChoice(namespace: string, revision: number, project_ids: string[], index_ids: string[], mode: Mode,
        create = false, kind: Exclude<GrantKind, 'automatic'> = 'restore', reviewedFolders?: readonly string[], again = false): Promise<Record<string, unknown>> {
        if (mode === 'exact' && project_ids.length) {
            const members = await this.members(project_ids, revision, namespace);
            const granted = index_ids.length ? index_ids : members;
            const outside = granted.filter(id => !members.includes(id));
            if (outside.length) { throw new WindowScopeError('window_scope_index_outside_sets', `In Projects, choose indexes that belong to the selected projects.`); }
            return this.grant(namespace, revision, project_ids, granted, { chosenProjectIds: project_ids, chosenIndexIds: index_ids,
                label: index_ids.length ? `${this.names('projects', project_ids)} (${this.names('indexes', index_ids)})` : this.names('projects', project_ids),
                remember: { project_ids, index_ids: granted, explicit: index_ids.length > 0 },
                // Stored selectors have a union shape. A narrowed choice names its indexes.
                agent: index_ids.length ? { index_ids: granted, project_ids: [] } : { index_ids: [], project_ids }, kind, reviewedFolders,
                whole: index_ids.length ? [] : project_ids, mode, again });
        }
        const members = project_ids.length ? await this.members(project_ids, revision, namespace) : [];
        const extra = index_ids.filter(id => !members.includes(id));
        const added: string[] = [];
        if (extra.length) {
            const map = await this.setsOf(extra, revision, namespace);
            const missing = extra.filter(id => !map.get(id)?.length);
            if (missing.length && create && this.library) {
                for (const id of missing) {
                    const name = this.names('indexes', [id]);
                    this.log(`AIRK: creating the project "${name}" for ${id} (U104).`);
                    await this.library.createSet(name, [id]);
                }
                await this.readSearchScope(); await this.readIndexSets();
                const fresh = this.choices!;
                return this.grantChoice(fresh.namespace!, fresh.revision!, project_ids, index_ids, mode, false, kind, reviewedFolders);
            }
            if (missing.length) {
                const one = missing.length === 1;
                const names = missing.map(id => this.choices?.indexes.find(index => index.id === id)?.name);
                const subject = names.every(Boolean) ? names.join(', ') : one ? 'The selected index' : 'The selected indexes';
                throw new WindowScopeError('window_scope_index_not_readable',
                    `${subject} ${one ? 'is' : 'are'} outside every project. In AIRK Management, open Projects to add ${one ? 'this index' : 'these indexes'} to a project, or open Indexes and sources to make ${one ? 'this folder' : 'these folders'} searchable.`,
                    { status: 'refused', code: 'window_scope_index_not_readable', index_ids: missing });
            }
            for (const id of extra) { for (const set of map.get(id)!) { if (!project_ids.includes(set) && !added.includes(set)) { added.push(set); } } }
        }
        const sets = [...project_ids, ...added], granted = extra.length ? [...members, ...extra] : members;
        if (sets.length > SCOPE_MAX_SELECTION) { throw new WindowScopeError('window_scope_selection_invalid', `This selection needs ${sets.length} projects. Choose at most ${SCOPE_MAX_SELECTION} in Projects.`); }
        const label = !project_ids.length ? `${this.names('projects', sets)} (${this.names('indexes', index_ids)})`
            : extra.length ? `${this.names('projects', project_ids)} + ${this.names('indexes', extra)}` : this.names('projects', project_ids);
        const remember: Omit<Remembered, 'namespace'> = mode === 'union'
            ? { project_ids, index_ids, explicit: index_ids.length > 0, union: true }
            : { project_ids: sets, index_ids, explicit: true, resolved: true };
        // A union stores the checked sets and indexes. An exact index pick names only those indexes.
        const agent = mode === 'union' ? { index_ids, project_ids } : { index_ids: granted, project_ids: [] };
        return this.grant(namespace, revision, sets, granted, { chosenProjectIds: project_ids, chosenIndexIds: index_ids, label, remember, agent, kind, reviewedFolders,
            whole: project_ids, mode, again });
    }
    /** Display names (else IDs) of loaded choices, bounded for a label. */
    private names(kind: 'indexes' | 'projects', list: readonly string[]): string {
        const rows = kind === 'indexes' ? this.choices?.indexes : this.choices?.projects;
        return list.map(id => { const row = rows?.find(item => item.id === id); return typeof row?.name === 'string' && row.name ? row.name : id; }).join(', ').slice(0, 512);
    }

    /** Leave the prefilled Workbench search before starting an independent search. */
    resumeDefaultSearch(folder: string | undefined): Promise<boolean> {
        if (this.resuming) return this.resuming;
        const prior = this.current;
        if (prior?.kind !== 'transient') return Promise.resolve(false);
        const settled = this.settled();
        this.resuming = (async () => {
            await settled;
            if (this.current !== prior) return false;
            this.setRoute({ state: 'checking' });
            await this.releaseScope(() => {
                if (this.current !== prior) throw new WindowScopeError('request_superseded', 'The selection changed. Review it again in Projects.');
            });
            await this.restore();
            await this.ensureDefault(folder);
            return true;
        })().finally(() => { this.resuming = undefined; });
        return this.resuming;
    }

    /** Resolve a folder through the CLI's stored default and covering-index rules. */
    ensureDefault(folder: string | undefined): Promise<void> {
        if (!this.available()) { return Promise.resolve(); }
        if (!folder) {
            this.defaultTicket++;
            this.routeFolder = undefined;
            if (!this.current || this.current.auto) this.setRoute({ state: 'checking' });
            return Promise.resolve();
        }
        if (this.routeFolder === folder && this.resolving?.folder === folder) { return this.resolving.work; }
        // Resolutions run one at a time; a newer folder supersedes an older one before it grants.
        const ticket = ++this.defaultTicket, previous = this.resolving?.work;
        if (this.routeFolder !== folder) {
            this.routeFolder = folder;
            // Suspend A synchronously, before any awaited work resolving B. A
            // user's explicit scope remains independent of the folder.
            if (!this.current || this.current.auto) { this.setRoute({ state: 'checking' }); }
        }
        const work: Promise<void> = (async () => {
            await previous?.catch(() => undefined);
            if (ticket === this.defaultTicket) { await this.resolveDefault(folder, ticket); }
        })().finally(() => { if (this.resolving?.work === work) { this.resolving = undefined; } });
        this.resolving = { folder, work };
        return work;
    }
    /** Wait for pending scope reconciliation before an explicit change. */
    private async settled(): Promise<void> {
        await this.resuming?.catch(() => undefined);
        const work = this.resolving?.work;
        if (work) { await work.catch(() => undefined); }
    }
    private setRoute(route: ReadRouteView): void {
        if (JSON.stringify(route) === JSON.stringify(this.route)) { return; }
        this.route = route; this.changed();
    }
    private scopeCleared(): boolean {
        const installation = this.installId() ?? true;
        return this.managementRelease === installation || this.store.get(WINDOW_SCOPE_CLEARED_KEY) === installation;
    }

    private async resolveDefault(folder: string, ticket: number): Promise<void> {
        const live = () => ticket === this.defaultTicket && folder === this.routeFolder && this.available();
        const check = () => { if (!live()) { throw new WindowScopeError('request_superseded', 'The folders of this window changed meanwhile. Try again.'); } };
        if (!live()) { return; }
        if (this.current && !this.current.auto) { this.setRoute({ state: 'scope', automatic: false }); return; }
        if (this.scopeCleared()) { this.setRoute({ state: 'cleared' }); return; }
        if (!this.current && remembered(this.store.get(WINDOW_SCOPE_KEY))) {
            await this.restore();
            if (!live()) { return; }
            if (this.current) { this.setRoute({ state: 'scope', automatic: false }); return; }
            // The remembered choice could not be applied: it stays out of date for the user to reselect.
            return;
        }
        if (!this.route || this.route.state === 'failed') { this.setRoute({ state: 'checking' }); }
        try {
            if (!this.library?.resolveFolder) throw new WindowScopeError('window_scope_unavailable', 'AIRK cannot resolve this workspace folder.');
            const resolved = await this.library.resolveFolder(folder);
            check();
            const current = this.current;
            if ('workspace' in resolved) {
                if (current && !current.auto) return;
                if (current?.auto) {
                    this.setRoute({ state: 'checking' });
                    await this.releaseScope(check);
                    this.changed();
                }
                check();
                this.setRoute({ state: 'workspace', ...resolved });
                return;
            }
            const { selection, index } = resolved;
            if (this.route?.state === 'workspace') this.setRoute({ state: 'checking' });
            if (current?.auto?.folder === folder && this.noted?.held === current && !this.following && current.catalogRevision !== selection.expected_catalog_revision
                && sameSet(current.selection.index_ids, selection.index_ids) && sameSet(current.selection.project_ids, selection.project_ids)
                && await this.follow() === 'same') {
                check();
                this.setRoute({ state: 'scope', automatic: true, indexId: index.id, indexName: index.name });
                return;
            }
            if (current?.auto?.folder === folder && current.catalogRevision === selection.expected_catalog_revision
                && current.selection.namespace === selection.namespace && sameSet(current.selection.index_ids, selection.index_ids)
                && sameSet(current.selection.project_ids, selection.project_ids)) {
                this.setRoute({ state: 'scope', automatic: true, indexId: index.id, indexName: index.name });
                return;
            }
            // A scope the user applied or cleared during resolution takes precedence.
            if (this.current && !this.current.auto) { this.setRoute({ state: 'scope', automatic: false }); return; }
            if (this.scopeCleared()) { this.setRoute({ state: 'cleared' }); return; }
            await this.grant(selection.namespace, selection.expected_catalog_revision, selection.project_ids, selection.index_ids,
                { chosenProjectIds: [], chosenIndexIds: [index.id], label: index.name, auto: { folder, index },
                    agent: { index_ids: [index.id], project_ids: [] }, kind: 'automatic', check });
            check();
            this.setRoute({ state: 'scope', automatic: true, indexId: index.id, indexName: index.name });
        } catch (error) {
            if (!live() || this.current && !this.current.auto || this.scopeCleared()) return;
            const code = error instanceof WindowScopeError ? error.code : 'scope_resolution_failed';
            const message = error instanceof Error ? error.message : String(error);
            const uncovered = error instanceof WindowScopeError ? error.nativeResponse?.uncovered_index : undefined;
            if (uncovered && typeof uncovered === 'object' && 'id' in uncovered && typeof uncovered.id === 'string'
                && 'name' in uncovered && typeof uncovered.name === 'string') {
                this.setRoute({ state: 'not_readable', indexId: uncovered.id, indexName: uncovered.name, code, message });
            } else {
                this.setRoute({ state: 'failed', code, message: message.slice(0, 600) });
            }
            this.log(`AIRK: the window's index could not be resolved (${code}): ${message}`);
        }
    }
    /** For each index, the index sets whose membership grants read authority (a non-empty scope). */
    private async setsOf(index_ids: readonly string[], revision: number, namespace: string, check?: () => void): Promise<Map<string, string[]>> {
        const found = new Map<string, string[]>();
        for (const index of index_ids) {
            const sets: string[] = [], seen = new Set<string>();
            let after: CatalogObject | null = null;
            for (let page = 0; ; page++) {
                if (page >= MEMBERSHIP_PAGES) { throw new WindowScopeError('index_set_membership_limit', 'This index belongs to too many projects to select together. Choose fewer projects in Projects.'); }
                const response = await this.page({ kind: 'memberships', index_id: index, project_id: null, after, expected_catalog_revision: revision });
                check?.();
                const body = catalogObject(response.page);
                if (catalogHex(body.namespace) !== namespace || catalogRevision(body.revision) !== revision) {
                    throw new WindowScopeError('catalog_revision_changed_refresh', 'The list of projects and indexes changed. Refresh Projects and choose again.');
                }
                for (const row of catalogItems(response)) {
                    if (row.kind !== 'membership' || row.value.index_id !== index) { throw new WindowScopeError('crossed_index_set_membership', 'The service answered memberships of another index.'); }
                    const set = catalogId(row.value.project_id, 'prj_');
                    if (hasMembershipReadScope(row.value.scope) && !sets.includes(set)) { sets.push(set); }
                }
                if (body.continuation === null || body.continuation === undefined) { break; }
                after = catalogObject(body.continuation);
                const token = JSON.stringify(after);
                if (seen.has(token)) { throw new WindowScopeError('index_set_continuation_repeated', 'The service repeated a memberships page.'); }
                seen.add(token);
            }
            found.set(index, sets);
        }
        return found;
    }
    /** A window-scoped read was refused (contracts §3.7 Q4 already re-selected once). */
    refused(code: string): void {
        const held = this.current;
        if (!WINDOW_SCOPE_REFUSALS.includes(code) || !held || this.stale) { return; }
        if (code === 'scoped_read_unavailable' && this.noted?.held === held) {
            // The catalog may have changed for another project only.
            void this.follow().then(async found => {
                // With the catalog as it was, the refusal is about what was asked, unless the grant itself is gone.
                const granted = found === 'unchanged' && this.current === held && (await this.session.scopeSelect(held.selection)).status === 'scope';
                if (this.current === held && found !== 'same' && found !== 'unconfirmed' && !granted) this.outOfDate(code);
            }).catch(() => { if (this.current === held) this.outOfDate(code); });
            return;
        }
        this.outOfDate(code);
    }
    private outOfDate(code: string): void {
        if (!this.current || this.stale) return;
        this.stale = true; this.log(`AIRK: this window's selection is out of date (${code}).`); this.changed();
        // An automatic scope follows the catalog by itself: read it again and grant at its current revision.
        const auto = this.current.auto;
        if (auto && auto.folder === this.routeFolder) { void this.ensureDefault(auto.folder); }
    }
    /** Reads what decides the folders of this grant, so that a later revision can be compared with it. */
    noteFolders(): void {
        const held = this.active && !this.stale ? this.current : undefined;
        if (!held || this.noted?.held === held) return;
        this.noted = { held, folders: this.foldersAt(held, held.catalogRevision).catch(() => undefined) };
    }
    private async foldersAt(held: Active, revision: number): Promise<Folders> {
        const { namespace, project_ids, index_ids } = held.selection, found = new Map<string, string[]>(), sources = new Map<string, Promise<CatalogObject>>();
        for (const project of project_ids) {
            for await (const member of this.setMemberships(project, revision, namespace)) {
                const index = catalogId(member.index_id, 'idx_');
                if (!hasMembershipReadScope(member.scope) || !index_ids.includes(index) && !held.whole.includes(project)) continue;
                const parts = found.get(index) ?? [];
                for (const atom of validateCatalogScope(member.scope)) {
                    const id = atom.source_root_id;
                    if (!sources.has(id)) sources.set(id, this.openCatalogDetail({ kind: 'source', id }, revision, namespace));
                    const source = await sources.get(id)!;
                    parts.push(JSON.stringify([project, id, atom.kind, atom.path, source.canonical_path, source.enabled]));
                }
                found.set(index, parts);
            }
        }
        return new Map([...found].map(([index, parts]) => [index, JSON.stringify(parts.sort())]));
    }
    /**
     * Each read names the revision of the whole catalog, so a change to another project also ends this grant. This reads
     * the catalog again. When the folders are the same, the same choice is granted at the new revision, and nothing else
     * changes. When they are not, the grant takes the new folders, and `takeChanges` says what was added and removed.
     */
    follow(): Promise<FolderCheck> {
        if (!this.active || !this.current) return Promise.resolve('none');
        return this.following ??= this.checkFolders(this.current).finally(() => { this.following = undefined; });
    }
    private async checkFolders(held: Active): Promise<FolderCheck> {
        this.noteFolders();
        const noted = this.noted?.held === held ? this.noted.folders : undefined, { namespace } = held.selection;
        try {
            const observed = catalogObject((await this.page({ kind: 'projects', index_id: null, project_id: null, after: null, expected_catalog_revision: null })).page);
            const revision = catalogRevision(observed.revision);
            if (this.current !== held) return 'none';
            if (catalogHex(observed.namespace) !== namespace) { this.outOfDate('scoped_read_unavailable'); return 'gone'; }
            if (revision === held.catalogRevision) return 'unchanged';
            // Without what the folders were, nothing says that they are the same, so they count as new ones.
            const before = await noted;
            const after = await this.foldersAt(held, revision);
            if (this.current !== held) return 'none';
            const names = new Map(this.choices?.indexes.map(row => [row.id, row.name]));
            await this.reloadChoices(held);
            if (this.current !== held) return 'none';
            for (const row of this.choices?.indexes ?? []) names.set(row.id, row.name);
            if (before && before.size === after.size && [...before].every(([index, folders]) => after.get(index) === folders)) {
                const selection = { ...held.selection, expected_catalog_revision: revision }, outcome = await this.session.scopeSelect(selection);
                if (this.current !== held) return 'none';
                if (outcome.status !== 'scope') return 'unconfirmed';
                this.current = { ...held, selection, scopeIdentity: outcome.scope_identity, catalogRevision: outcome.catalog_revision, expiresAtMs: outcome.expires_at_ms };
                this.noted = { held: this.current, folders: Promise.resolve(after) };
                this.identities = [...this.identities.filter(id => id !== outcome.scope_identity), outcome.scope_identity].slice(-64);
                this.observedSelection = undefined;
                this.stale = false;
                this.changed();
                return 'same';
            }
            const listed = (rows: string[]) => rows.map(id => names.get(id) ?? 'an index').join(', ');
            // A change always has a text, so that no press ends without a word.
            const changes = !before ? 'AIRK could not tell which ones.' : ([['Added', [...after.keys()].filter(id => !before.has(id))], ['Removed', [...before.keys()].filter(id => !after.has(id))],
                ['Changed', [...after.keys()].filter(id => before.has(id) && before.get(id) !== after.get(id))]] as const)
                .flatMap(([what, rows]) => rows.length ? [`${what}: ${listed(rows)}.`] : []).join(' ');
            // The folder of an automatic grant is resolved again, and that finds another index when this one left.
            if (held.auto) { this.changes = changes; await this.ensureDefault(held.auto.folder); return 'changed'; }
            try {
                this.changes = changes;
                await this.grantChoice(namespace, revision, [...held.chosenProjectIds], [...held.chosenIndexIds], held.mode ?? 'union', false, held.kind === 'automatic' ? 'restore' : held.kind, undefined, true);
                return 'changed';
            } catch (error) {
                this.log(`AIRK: this window's folders changed and could not be selected again: ${error instanceof Error ? error.message : String(error)}`);
                if (this.current !== held) return 'none';
                this.changes = '';
                this.outOfDate('scoped_read_unavailable');
                return 'gone';
            }
        } catch (error) {
            this.log(`AIRK: this window's folders could not be confirmed: ${error instanceof Error ? error.message : String(error)}`);
            return 'unconfirmed';
        }
    }
    /** The names and places of the folders at the new revision, as far as they were loaded before. */
    private async reloadChoices(held: Active): Promise<void> {
        if (!this.choices) return;
        let choices = await this.readSearchScope();
        for (const [kind, wanted, next] of [['indexes', held.selection.index_ids, 'indexContinuation'], ['projects', held.selection.project_ids, 'projectContinuation']] as const) {
            while (choices[next] && !wanted.every(id => choices[kind].some(row => row.id === id))) choices = await this.readSearchScope(kind, true);
        }
    }
    /** The grant is gone (session ended or service restarted); the remembered choice stays for `restore`. */
    lost(): void {
        this.defaultTicket++;
        this.reads++;
        const observed = !!this.current || this.stale || !!this.resolving || !!this.choices;
        this.choices = undefined;
        this.resolving = undefined; this.routeFolder = undefined;
        this.current = undefined; this.identities = []; this.noted = undefined; this.observedSelection = undefined; this.stale = false;
        if (observed) { this.route = { state: 'checking' }; this.changed(); }
    }

    /** Apply the remembered choice again after reading the catalog at its current revision. */
    restore(): Promise<void> {
        const installId = this.installId();
        if (this.current || !this.available() || this.managementRelease === (installId ?? true)) { return Promise.resolve(); }
        const saved = remembered(this.store.get(WINDOW_SCOPE_KEY));
        if (!saved || (saved.installId !== undefined && installId !== saved.installId)) { return Promise.resolve(); }
        this.restoring ??= (async () => {
            try {
                await this.readSearchScope();
                if (installId !== this.installId()) { return; }
                const choices = this.choices!;
                if (choices.namespace !== saved.namespace) { this.stale = true; this.changed(); this.log('AIRK could not use the saved selection. Choose what to search again in Projects.'); return; }
                // A remembered choice never creates an index set; an index that lost its sets is reselected.
                if (saved.union) { await this.grantChoice(choices.namespace, choices.revision!, saved.project_ids, saved.index_ids, 'union'); }
                else if (saved.resolved) { await this.grantChoice(choices.namespace, choices.revision!, [], saved.index_ids, 'exact'); }
                else { await this.grantChoice(choices.namespace, choices.revision!, saved.project_ids, saved.explicit ? saved.index_ids : [], 'exact'); }
            } catch (error) {
                this.log(`AIRK: the saved selection was not applied: ${error instanceof Error ? error.message : String(error)}`);
                if (installId === this.installId() && !this.stale) { this.stale = true; this.changed(); }
            }
        })().finally(() => { this.restoring = undefined; });
        return this.restoring;
    }

    /** Send one `scope_select` for exactly `project_ids`/`index_ids`; only a user's choice is remembered. */
    private async grant(namespace: string, revision: number, project_ids: string[], index_ids: string[], options: GrantOptions): Promise<Record<string, unknown>> {
        if (!index_ids.length) { throw new WindowScopeError('window_scope_empty', 'The selected projects have no readable indexes. Open Projects in AIRK Management and select Add an index.'); }
        if (index_ids.length > SCOPE_MAX_SELECTION) { throw new WindowScopeError('window_scope_selection_invalid', `Choose at most ${SCOPE_MAX_SELECTION} indexes in Projects. This selection has ${index_ids.length}.`); }
        const selection: WindowSelection = { namespace, expected_catalog_revision: revision, index_ids, project_ids };
        const installId = this.installId();
        options.check?.();
        const outcome = await this.session.scopeSelect(selection);
        if (installId !== this.installId()) { throw new WindowScopeError('request_superseded', 'The AIRK installation changed.'); }
        options.check?.();
        if (outcome.status === 'refused') {
            if (outcome.code === 'scoped_read_unavailable' && this.current) { this.stale = true; this.changed(); }
            throw new WindowScopeError(outcome.code, refusalMessage(outcome.code), { ...outcome });
        }
        if (outcome.status !== 'scope') { throw new WindowScopeError('session_invalid_response', 'AIRK gave an answer that this window cannot use. Try again.'); }
        this.current = { selection, scopeIdentity: outcome.scope_identity, catalogRevision: outcome.catalog_revision, expiresAtMs: outcome.expires_at_ms,
            label: options.label, explicit: options.chosenIndexIds.length > 0, kind: options.kind,
            chosenIndexIds: [...options.chosenIndexIds], chosenProjectIds: [...options.chosenProjectIds], ...(options.auto ? { auto: options.auto } : {}),
            agent: { index_ids: [...options.agent.index_ids], project_ids: [...options.agent.project_ids] },
            whole: [...options.whole ?? []], ...(options.mode ? { mode: options.mode } : {}) };
        this.identities = [outcome.scope_identity];
        if (!options.again && !options.auto) this.changes = '';
        this.observedSelection = undefined;
        this.stale = false;
        if (options.kind === 'apply' && options.remember && !options.again) {
            await this.store.update(WINDOW_SCOPE_KEY, { namespace, ...options.remember, ...(installId === undefined ? {} : { installId }) } satisfies Remembered);
        }
        if (!options.auto && this.route) { this.route = { state: 'scope', automatic: false }; }
        this.changed();
        options.check?.();
        if (!options.again) this.selectionChanged(options.kind === 'apply'
            ? { kind: 'apply', scope: { index_ids: [...options.agent.index_ids], project_ids: [...options.agent.project_ids] },
                ...(options.reviewedFolders && { reviewedFolders: options.reviewedFolders }) }
            : { kind: options.kind });
        return { ...outcome };
    }
    /** Member indexes of selected sets at the pinned revision. Empty memberships grant no access. */
    private async members(projectIds: readonly string[], revision: number, namespace: string, check?: () => void): Promise<string[]> {
        const found = new Set<string>();
        for (const project of projectIds) {
            for await (const member of this.setMemberships(project, revision, namespace, check)) {
                const id = catalogId(member.index_id, 'idx_');
                if (hasMembershipReadScope(member.scope)) found.add(id);
            }
        }
        return [...found];
    }

    private async *setMemberships(project: string, revision: number, namespace: string, check?: () => void): AsyncGenerator<CatalogObject> {
        let after: CatalogObject | null = null;
        const seen = new Set<string>();
        for (let page = 0; page < MEMBERSHIP_PAGES; page++) {
            check?.();
            const response = await this.page({ kind: 'memberships', index_id: null, project_id: project, after, expected_catalog_revision: revision });
            check?.();
            const body = catalogObject(response.page);
            if (catalogHex(body.namespace) !== namespace || catalogRevision(body.revision) !== revision) {
                throw new WindowScopeError('catalog_revision_changed_refresh', 'The list of projects and indexes changed. Refresh Projects and choose again.');
            }
            for (const row of catalogItems(response)) {
                if (row.kind !== 'membership' || row.value.project_id !== project) { throw new WindowScopeError('crossed_index_set_membership', 'AIRK returned indexes for a different project. Refresh Projects and choose again.'); }
                yield row.value;
            }
            if (body.continuation === null || body.continuation === undefined) return;
            after = catalogObject(body.continuation);
            const token = JSON.stringify(after);
            if (seen.has(token)) { throw new WindowScopeError('index_set_continuation_repeated', 'The service repeated a memberships page.'); }
            seen.add(token);
        }
        throw new WindowScopeError('index_set_membership_limit', 'This project has too many indexes to select at once. Choose individual indexes in Projects.');
    }

    /**
     * How the folders of this window admit each source, by the rule that AIRK applies to a read: the path itself, or a
     * folder above it, spelled exactly. `projects` are those that do. `whole` is an index that is read without a project:
     * a stored workspace default can name one, and so can a grant without projects. Without folders, or when the catalog
     * cannot be read for them, this is an error, and no answer.
     */
    async admissions(sources: readonly { readonly index_id: string; readonly source_root_id: string; readonly source_relative_path: string }[]): Promise<{ readonly projects: string[]; readonly whole: boolean }[]> {
        const scope = JSON.stringify(this.retryScope());
        const check = () => {
            if (!scope || JSON.stringify(this.retryScope()) !== scope) throw new WindowScopeError('request_superseded', 'The folders of this window changed. Try again.');
        };
        check();
        const grant = this.managementSelection(), stored = grant ? undefined : await this.storedSelection(this.route?.workspaceDefault ?? '');
        check();
        const { namespace, revision, project_ids, index_ids, whole } = grant
            ? { ...grant, revision: grant.expected_catalog_revision, whole: grant.project_ids.length ? [] : grant.index_ids }
            : { namespace: stored!.namespace, revision: stored!.revision, project_ids: stored!.projects, index_ids: stored!.indexes, whole: stored!.direct };
        const roots = new Map<string, boolean>(), found = sources.map(() => new Set<string>());
        const enabled = async (id: string, index: string) => {
            if (!roots.has(id)) {
                const root = await this.openCatalogDetail({ kind: 'source', id }, revision, namespace);
                check();
                roots.set(id, root.index_id === index && root.enabled === true);
            }
            return roots.get(id)!;
        };
        for (const project of project_ids) {
            for await (const member of this.setMemberships(project, revision, namespace, check)) {
                const index = catalogId(member.index_id, 'idx_');
                if (!index_ids.includes(index)) continue;
                for (const atom of validateCatalogScope(member.scope)) {
                    const covered = sources.flatMap((source, at) => source.index_id === index && source.source_root_id === atom.source_root_id
                        && (source.source_relative_path === atom.path || atom.kind === 'subtree' && (!atom.path || source.source_relative_path.startsWith(atom.path + '/'))) ? [at] : []);
                    if (!covered.length) continue;
                    if (await enabled(atom.source_root_id, index)) for (const at of covered) found[at].add(project);
                }
            }
        }
        const answers: { projects: string[]; whole: boolean }[] = [];
        for (const [at, { index_id, source_root_id }] of sources.entries())
            answers.push({ projects: [...found[at]], whole: whole.includes(index_id) && await enabled(source_root_id, index_id) });
        check();
        return answers;
    }

    /** The active-file notice uses catalog metadata for the exact live grant. */
    async containsFile(file: string, current: () => boolean): Promise<boolean | undefined> {
        const selection = this.managementSelection(), identity = this.identity();
        if (!selection?.project_ids.length) return undefined;
        const check = () => {
            if (!current() || this.identity() !== identity || !this.managementSelection()) throw Error('The folders of this window changed. Try again.');
        };
        const roots = new Map<string, string | null>();
        let unresolvedRoot = false;
        const { namespace, expected_catalog_revision: revision } = selection;
        try {
            const canonical = caseFold(displayPath(await realpath(file)));
            for (const project of selection.project_ids) {
                for await (const member of this.setMemberships(project, revision, namespace, check)) {
                    const index = catalogId(member.index_id, 'idx_');
                    if (!selection.index_ids.includes(index)) continue;
                    for (const atom of validateCatalogScope(member.scope)) {
                        check();
                        let root = roots.get(atom.source_root_id);
                        if (root === undefined) {
                            const source = await this.openCatalogDetail({ kind: 'source', id: atom.source_root_id }, revision, namespace);
                            check();
                            if (source.index_id !== index) return undefined;
                            root = null;
                            if (source.enabled === true) {
                                const declared = typeof source.canonical_path === 'string' ? displayPath(source.canonical_path) : '';
                                if (path.isAbsolute(declared)) {
                                    try { root = caseFold(displayPath(await realpath(declared))); }
                                    catch { /* The canonical source root could not be verified. */ }
                                }
                                if (!root) unresolvedRoot = true;
                                check();
                            }
                            roots.set(atom.source_root_id, root);
                        }
                        if (!root) continue;
                        const relative = path.relative(root, canonical);
                        if (relative === '..' || relative.startsWith('..' + path.sep) || path.isAbsolute(relative)) continue;
                        const local = relative.split(path.sep).join('/');
                        const prefix = caseFold(atom.path);
                        if (local === prefix || atom.kind === 'subtree' && (!prefix || local.startsWith(prefix + '/'))) return true;
                    }
                }
            }
            check();
            return unresolvedRoot ? undefined : false;
        } catch {
            return undefined;
        }
    }
    private async page(request: Record<string, unknown>): Promise<Record<string, unknown>> {
        const response = await this.session.control({ catalog_page: { request: { ...request, limit: SCOPE_PAGE_LIMIT, max_bytes: SCOPE_PAGE_BYTES } } });
        if (response?.status !== 'catalog_page') {
            const code = typeof response?.code === 'string' ? response.code : `unexpected_${typeof response?.status === 'string' ? response.status : 'response'}`;
            const message = code === 'catalog_revision_changed'
                ? 'The list of projects and indexes changed. Refresh Projects and apply your selection again.'
                : `AIRK could not load the projects and indexes. Refresh Projects and try again.`;
            throw new WindowScopeError(code, message, response);
        }
        return response;
    }
}
