// SPDX-License-Identifier: Apache-2.0
// The changed files of one folder, as the built-in Git extension of VS Code sees them. Git is asked only after the
// service confirmed that this window may read the whole folder.
import * as vscode from 'vscode';
import { isAbsolute, relative, sep } from 'node:path';
import { realpath } from 'node:fs/promises';
import { caseFold, displayPath } from '../../explorerSource';
import { catalogItems } from '../../indexingCatalog';
import { materializeNativeMetadata } from '../../nativeMetadata';
import { changedPaths } from '../../reviewGitChanges';
import { evidencePayload } from '../../workbench/evidenceReads';

const record = (value: unknown): Record<string, unknown> => value !== null && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : {};

/** Git cannot say what changed in this folder. The person can still paste the changes. */
export class GitUnavailable extends Error {
    constructor(folder: string, cause: string) {
        super(`AIRK could not read Git in ${folder}. Paste a diff or the changed paths.`, { cause });
    }
}

export async function workingTreeChanges(deps: {
    /** The grant that the read belongs to, and its identity. */
    grant: { namespace: unknown; revision: unknown; identity: string; projects: readonly string[]; indexes: readonly string[] };
    index: string;
    scope: { loadChoices(): Promise<unknown>; searchScopeChoices(): { namespace?: unknown; revision?: unknown; indexes: readonly Record<string, unknown>[] } | undefined };
    call(name: string, args: Record<string, unknown>): Promise<unknown>;
    control(request: object): Promise<unknown>;
    /** Throws when the window has other folders by now. */
    requireCurrent(): void;
}) {
    const { grant, scope, requireCurrent } = deps;
    await scope.loadChoices();
    requireCurrent();
    const choices = scope.searchScopeChoices(), index = choices?.indexes.find(row => row.id === deps.index), root = record(index?.backing).root;
    const refuse = (cause: string) => new GitUnavailable(typeof index?.name === 'string' && index.name ? index.name : 'this folder', cause);
    if (!index || index.tombstone === true || choices?.namespace !== grant.namespace || choices?.revision !== grant.revision || typeof root !== 'string' || !isAbsolute(root)) {
        throw refuse('The catalog names no folder for this index.');
    }
    const canonical = await realpath(root).catch(() => { throw refuse('The folder is not on this computer.'); });
    const folders = (vscode.workspace.workspaceFolders ?? []).filter(folder => folder.uri.scheme === 'file');
    const inWorkspace = await Promise.all(folders.map(async folder => {
        const workspace = await realpath(folder.uri.fsPath).catch(() => undefined);
        if (!workspace) return false;
        const offset = relative(workspace, canonical);
        return offset !== '..' && !offset.startsWith('..' + sep) && !isAbsolute(offset);
    }));
    requireCurrent();
    if (!inWorkspace.some(Boolean)) throw refuse('The folder is not open in this VS Code window.');

    // Status needs the whole index. A project that has only a part of it cannot list what changed in all of it.
    const status = await deps.call('index_status', { ...(grant.indexes.length > 1
        ? { index_ids: [deps.index], project_ids: grant.projects, member_availability: 'report' } : {}), response_mode: 'full' });
    requireCurrent();
    const reply = record(status).isError === false ? materializeNativeMetadata(evidencePayload(status) ?? {}) : {};
    const members = Array.isArray(reply.members) ? reply.members.map(record) : [];
    const combined = reply.schema === 'airk.combined-read/1', member = members[0];
    const body = !combined ? reply : members.length === 1 && member.index_id === deps.index && member.outcome === 'complete' && !member.is_error ? evidencePayload(member.result) ?? {} : {};
    const observed = record(body.scope_observation), admitted = record(observed.selection), rows = Array.isArray(observed.members) ? observed.members.map(record) : [];
    if (admitted.owner !== 'window' || admitted.scope_identity !== grant.identity || admitted.catalog_revision !== grant.revision
        || rows.length !== 1 || rows[0].index_id !== deps.index || !Array.isArray(rows[0].source_root_ids)) {
        throw refuse('The project does not have the whole folder.');
    }
    const roots: unknown[] = rows[0].source_root_ids;
    const response = record(await deps.control({ catalog_page: { request: {
        kind: 'sources', index_id: deps.index, project_id: null, after: null, expected_catalog_revision: grant.revision, limit: 32, max_bytes: 48 * 1024,
    } } }));
    requireCurrent();
    const page = record(response.page);
    if (response.status !== 'catalog_page' || page.namespace !== grant.namespace || page.revision !== grant.revision
        || !catalogItems(response).some(({ kind, value }) => kind === 'source' && value.enabled === true && value.index_id === deps.index && roots.includes(value.id)
            && typeof value.canonical_path === 'string' && caseFold(displayPath(value.canonical_path)) === caseFold(displayPath(canonical)))) {
        throw refuse('The catalog has another source folder for this index.');
    }
    const result = await changedPaths(canonical);
    requireCurrent();
    if (result.git !== 'available') throw refuse('The Git extension has no repository for this folder.');
    const dirty = new Set(vscode.workspace.textDocuments.filter(document => document.uri.scheme === 'file' && document.isDirty).map(document => caseFold(document.uri.fsPath)));
    return { format: 'editor_git' as const, files: result.changes.map(change => ({
        path: change.path, change: change.change, staged: change.staged, unstaged: change.workingTree ?? false, dirty: dirty.has(caseFold(change.file)),
        ...(change.originalPath ? { original_path: change.originalPath } : {}),
    })) };
}
