// SPDX-License-Identifier: Apache-2.0
// Browser Workbench uses the authenticated Admin I3 port and the same native readers as Admin Search.
import { call, type CallResult } from './api';
import { browse, parentOf } from './folderPicker';
import { itemOf, type CatalogHeader } from './catalogRequests';
import { body, isCatalogId, isDigest, isIncarnation, OPS } from './operations';
import { returnedSearchScopeMatches, searchBody, type ReturnedScopeBinding } from './SearchScreen';
import { createBrowserNativeMetadataCodec } from '../../ui/src/nativeMetadataCodec';
import {
  absoluteRoot, array, browseChild, citedText, directFolderPath, fields, projectCode, projectDocuments,
  relativePath, rootContains, rootKey, string,
  type SearchCitation, type SearchCoverage, type SearchIndex, type SourceFolder, type SourceScope,
} from '../../ui/src/workbench/search';

type BrowserPort = typeof call;
type CheckCurrent = () => void;
type FolderCandidate = NonNullable<ReturnType<typeof browseChild>>;
type WorkbenchScope = {
  header: CatalogHeader;
  indexes: SearchIndex[];
  registered: string[];
  excluded: SearchCoverage[];
};

function failure(result: CallResult): string {
  switch (result.kind) {
    case 'failed': return result.envelope.error.code;
    case 'transport': return result.message;
    case 'no_session': return 'Sign in again to use Workbench.';
    case 'ok': return 'The service returned an unexpected response.';
  }
}

function resultOf(result: CallResult) {
  if (result.kind !== 'ok') throw Error(failure(result));
  return fields(result.envelope.result);
}

const itemKinds = { indexes: 'index', projects: 'project', memberships: 'membership', sources: 'source' } as const;

async function catalog(port: BrowserPort, check: CheckCurrent): Promise<WorkbenchScope> {
  let header: CatalogHeader | undefined;
  const list = async (kind: keyof typeof itemKinds, indexId?: string) => {
    const rows = [], seen = new Set<string>();
    let after: unknown = null;
    for (let n = 0; n < 128; n++) {
      check();
      const reply = await port(OPS.catalogPage, body.catalogPage(kind, { indexId }, after, header?.revision ?? null));
      check();
      const page = fields(resultOf(reply).page), namespace = string(page.namespace), revision = Number(page.revision);
      if (!isIncarnation(namespace) || !Number.isSafeInteger(page.revision) || revision < 0 || !Array.isArray(page.items)
          || (header && (header.namespace !== namespace || header.revision !== revision))) {
        throw Error('The index catalog changed or could not be confirmed. Search again.');
      }
      header = { namespace, revision };
      for (const value of page.items) {
        const item = itemOf(value);
        if (!item || item.kind !== itemKinds[kind]) throw Error('The catalog returned an unexpected item.');
        rows.push(item.value);
      }
      if (page.continuation === null) return rows;
      const cursor = fields(page.continuation), key = JSON.stringify(cursor);
      if (cursor.namespace !== namespace || cursor.revision !== revision || seen.has(key)) {
        throw Error('The index catalog returned an invalid continuation.');
      }
      seen.add(key);
      after = cursor;
    }
    throw Error('The index catalog exceeded the page limit. Global coverage is unavailable.');
  };

  const definitions = await list('indexes'), sets = await list('projects'), memberships = await list('memberships');
  const projects = new Set(sets.map(entry => string(entry.id)));
  const ids = definitions.map(entry => string(entry.id)), registered: string[] = [], indexes: SearchIndex[] = [];
  const excluded: SearchCoverage[] = [];
  if (projects.size !== sets.length || [...projects].some(id => !isCatalogId('prj_', id))
      || new Set(ids).size !== ids.length || ids.some(id => !isCatalogId('idx_', id))) {
    throw Error('The service returned invalid index catalog identities.');
  }

  for (const value of definitions) {
    if (value.tombstone !== false) continue;
    const indexId = string(value.id), name = string(value.name) || indexId, backing = fields(value.backing);
    const primaryRoot = absoluteRoot(backing.root), collection = string(backing.collection);
    if (primaryRoot) registered.push(primaryRoot);
    const exclude = (reason: string) => excluded.push({ indexId, name, kind: 'Scope', state: 'unqueried', reasons: [reason] });
    if (!primaryRoot || !collection) {
      exclude('Index root could not be verified');
      continue;
    }
    const memberRows = memberships.filter(member => member.index_id === indexId && projects.has(string(member.project_id))
      && array(member.scope).length > 0);
    const roots = new Map<string, SourceFolder>(), aliases = new Set<string>();
    for (const source of await list('sources', indexId)) {
      if (source.enabled !== true) continue;
      const rootId = string(source.id), path = absoluteRoot(source.canonical_path);
      const sourceAliases = array(source.aliases).map(string);
      if (!isCatalogId('src_', rootId) || source.index_id !== indexId || !path || roots.has(rootId)
          || typeof source.owner !== 'boolean' || (source.owner && rootKey(path) !== rootKey(primaryRoot))
          || !Array.isArray(source.aliases) || (source.owner && sourceAliases.length > 0)
          || sourceAliases.some(alias => !/^[a-z0-9_-]{1,32}$/.test(alias) || aliases.has(alias))
          || new Set(sourceAliases).size !== sourceAliases.length) {
        throw Error('The service returned an invalid source roster.');
      }
      roots.set(rootId, { path, primary: source.owner, aliases: sourceAliases });
      registered.push(path);
      sourceAliases.forEach(alias => aliases.add(alias));
    }
    if (value.source_import !== 'complete' || [...roots.values()].filter(root => root.primary).length !== 1) {
      exclude('Source setup incomplete');
      continue;
    }
    const scope = new Map<string, readonly SourceScope[]>();
    for (const member of memberRows) {
      const project = string(member.project_id);
      if (scope.has(project)) throw Error('The service returned a duplicate index set membership.');
      const atoms = array(member.scope).map(raw => {
        const atom = fields(raw), root = string(atom.source_root_id), kind = atom.kind;
        const path = kind === 'subtree' && atom.path === '' ? '' : relativePath(atom.path);
        if (!roots.has(root) || (kind !== 'exact' && kind !== 'subtree') || path === undefined) {
          throw Error('An index set returned an invalid source scope.');
        }
        return { root, kind, path } as const;
      });
      scope.set(project, atoms);
    }
    if (scope.size > 0) indexes.push({ id: indexId, name, collection, roots, projects: scope });
    else exclude('Index has no readable index set');
  }
  if (!header) throw Error('The index catalog is unavailable.');
  return { header, indexes, registered, excluded };
}

/** Browse navigation stays inside the server's confirmed folder observation. */
export const browseWorkbenchFolders: typeof browse = async (requested, showHidden, after) => {
  const path = absoluteRoot(requested);
  const error = { error: 'The service did not confirm this workspace folder.' };
  if (requested !== null && !path) return error;
  const response = await browse(path ?? null, showHidden, after);
  if ('error' in response) return response;
  const listing = response.listing, observed = absoluteRoot(listing?.path);
  if (!listing || !Array.isArray(listing.entries) || !Array.isArray(listing.breadcrumb)
      || (path ? !observed || rootKey(observed) !== rootKey(path) : listing.path !== undefined)) return error;
  const marks = (value: typeof listing.indexes) => Array.isArray(value) ? value.filter(mark =>
    mark && typeof mark.index === 'string' && ['indexed_root', 'index_data'].includes(mark.use)) : [];
  const entries = listing.entries.flatMap(entry => {
    const candidate = observed ? directFolderPath(observed, string(entry?.name), entry?.path) : absoluteRoot(entry?.path);
    return candidate && (entry?.kind === 'folder' || entry?.kind === 'link')
      ? [{ ...entry, path: candidate, indexes: marks(entry.indexes) }] : [];
  });
  const breadcrumb = listing.breadcrumb.flatMap(entry => {
    const candidate = absoluteRoot(entry?.path);
    return candidate && observed && rootContains(candidate, observed) ? [{ ...entry, path: candidate }] : [];
  });
  const parent = absoluteRoot(listing.parent);
  const continuation = typeof listing.continuation === 'string' && listing.continuation.length <= 4096
    && !/[\u0000-\u001f\u007f\\/]/.test(listing.continuation) ? listing.continuation : undefined;
  return { listing: { ...listing, path: observed, entries, breadcrumb, continuation,
    indexes: marks(listing.indexes),
    parent: parent && observed && rootKey(parent) === rootKey(parentOf(observed)) ? parent : undefined } };
};

async function missingFolders(port: BrowserPort, workspace: string, registered: string[], check: CheckCurrent) {
  const missing = new Map<string, FolderCandidate>(), cursors = new Set<string>();
  let next: string | null = null, partial = false;
  for (let page = 0; page < 128; page++) {
    check();
    const result = resultOf(await port(OPS.filesBrowse, body.folderBrowse(workspace, false, next)));
    check();
    const listing = fields(result.listing), root = absoluteRoot(listing.path);
    if (!root || rootKey(root) !== rootKey(workspace) || !Array.isArray(listing.entries)) {
      throw Error('The service did not confirm the workspace folder.');
    }
    partial ||= listing.truncated !== false || listing.marks_complete !== true;
    for (const entry of listing.entries) {
      const child = browseChild(root, entry);
      if (child && !registered.some(path => rootContains(path, child.path) || rootContains(child.path, path))) {
        missing.set(rootKey(child.path), child);
      }
    }
    if (listing.continuation === undefined) return { missing: [...missing.values()], partial };
    next = string(listing.continuation);
    if (!next || next.length > 4096 || /[\u0000-\u001f\u007f\\/]/.test(next) || cursors.has(next)) {
      throw Error('The folder listing returned an invalid continuation.');
    }
    cursors.add(next);
  }
  return { missing: [...missing.values()], partial: true };
}

type Selection = { header: CatalogHeader; indexIds: string[]; projectIds: string[] };
type NativePacket = { operation: string; request: unknown; response: CallResult };

export type WorkbenchSearchResult = {
  query: string;
  citations: SearchCitation[];
  coverage: SearchCoverage[];
  missing: FolderCandidate[];
  partial: boolean;
  notices: string[];
  native: NativePacket[];
  selection?: Selection;
};

type RecordPreviewItem = { id: string; title: string; owner: string; status: string; citations: unknown[]; source?: unknown; snapshot: string };
type RecordPreview = { selection: Selection; identity: string; recordClass: string; items: RecordPreviewItem[] };

export function browserWorkbenchSearch(port: BrowserPort = call) {
  let metadata: ReturnType<typeof createBrowserNativeMetadataCodec> | undefined;

  const grant = async (selection: Selection, check: CheckCurrent) => {
    const { namespace, revision } = selection.header;
    check();
    const reply = await port(OPS.searchSelectScope, body.searchSelectScope(namespace, revision, selection.indexIds, selection.projectIds));
    check();
    const value = resultOf(reply), identity = string(value.scope_identity);
    if (value.status !== 'admin_scope_granted' || value.catalog_revision !== revision || !isDigest(identity)) {
      throw Error('The service did not confirm the search scope.');
    }
    return identity;
  };

  const read = async (binding: ReturnedScopeBinding, tool: string, args: Record<string, unknown>,
      check: CheckCurrent, retain: (packet: NativePacket) => void) => {
    check();
    // Explicit subset fields keep singleton reads on the combined owner too.
    const request = body.searchCall(tool, { ...args, project_ids: binding.projectIds, index_ids: binding.indexIds }, 'full');
    const reply = await port(OPS.searchCall, request);
    check();
    if (reply.kind === 'failed') retain({ operation: tool, request, response: reply });
    const original = resultOf(reply);
    const error = string(fields(searchBody(original).error).code);
    if (!returnedSearchScopeMatches(original, binding)) {
      // An interleaved Admin view may replace the session grant. Its reply is
      // never exposed here, including through the complete-result inspector.
      throw Error(error || 'The result did not match the admitted search scope. Search again.');
    }
    metadata ??= createBrowserNativeMetadataCodec();
    const verified = await metadata.materializeNativeMetadata(searchBody(original), check);
    check();
    if (!returnedSearchScopeMatches(verified, binding, true)) throw Error('A member result did not match the admitted search scope.');
    retain({ operation: tool, request, response: reply });
    // Project the original native JSON so that agent pointers and publication
    // references address exactly the bytes delivered by the service.
    return searchBody(original);
  };

  const binding = (selection: Selection, scopeIdentity: string): ReturnedScopeBinding => ({
    scopeIdentity, catalogRevision: selection.header.revision,
    indexIds: selection.indexIds, projectIds: selection.projectIds,
  });

  const recordRead = async (tool: string, args: Record<string, unknown>, check: CheckCurrent) => {
    check();
    const reply = await port(OPS.searchCall, body.searchCall(tool, args, 'full'));
    check();
    return fields(searchBody(resultOf(reply)));
  };

  return {
    async recordIndexes(check: CheckCurrent) {
      const found = await catalog(port, check);
      return found.indexes.map(index => ({ id: index.id, name: index.name }));
    },

    async recordPreview(index: string, recordClass: string, check: CheckCurrent): Promise<RecordPreview> {
      const found = await catalog(port, check);
      if (!found.indexes.some(entry => entry.id === index)) throw Error('The selected index is unavailable.');
      const selection = { header: found.header, indexIds: [index], projectIds: [] };
      const identity = await grant(selection, check);
      const preview = await recordRead('workbench_records_preview', { scope_identity: identity, class: recordClass }, check);
      if (preview.scope_identity !== identity || !Array.isArray(preview.items)) throw Error('The record preview is unavailable.');
      const items = preview.items.map(value => {
        const row = fields(value);
        const id = string(row.id), snapshot = string(row.snapshot);
        if (row.class !== recordClass || !isIncarnation(id) || !isDigest(snapshot)) throw Error('The record preview did not match the selection.');
        return { id, snapshot, title: string(row.title), owner: string(row.decision_owner),
          status: string(row.status), citations: array(row.citations), source: row.source };
      });
      return { selection, identity, recordClass, items };
    },

    async recordExport(preview: RecordPreview, item: RecordPreviewItem, check: CheckCurrent): Promise<string> {
      if (!preview.items.includes(item) || await grant(preview.selection, check) !== preview.identity) {
        throw Error('The record scope changed. Preview the titles again.');
      }
      const detail = await recordRead('workbench_record_export', {
        scope_identity: preview.identity, class: preview.recordClass, snapshot: item.snapshot, id: item.id,
      }, check);
      if (detail.id !== item.id || detail.class !== preview.recordClass || detail.snapshot !== item.snapshot
          || detail.scope_identity !== preview.identity || typeof detail.bundle !== 'string') {
        throw Error('The record changed or expired. Preview the titles again.');
      }
      return detail.bundle;
    },

    async search(query: string, workspace: string | undefined, check: CheckCurrent): Promise<WorkbenchSearchResult> {
      const scope = await catalog(port, check);
      const result: WorkbenchSearchResult = {
        query, citations: [], coverage: [...scope.excluded], missing: [], native: [], notices: [], partial: scope.excluded.length > 0,
      };
      if (workspace) {
        try {
          const folders = await missingFolders(port, workspace, scope.registered, check);
          result.missing = folders.missing;
          if (folders.partial) result.notices.push('Some workspace folders or index marks could not be checked.');
          result.partial ||= folders.partial || folders.missing.length > 0;
        } catch (error) {
          check();
          result.notices.push(error instanceof Error ? error.message : 'Workspace folder coverage is unavailable.');
          result.partial = true;
        }
      }
      if (!scope.indexes.length) {
        result.notices.push('No readable indexes are available. Set up an index or add it to an index set.');
        result.partial = true;
        return result;
      }
      const selection = {
        header: scope.header,
        indexIds: scope.indexes.map(index => index.id).sort(),
        projectIds: [...new Set(scope.indexes.flatMap(index => [...index.projects.keys()]))].sort(),
      };
      if (selection.indexIds.length > 32 || selection.projectIds.length > 32) {
        result.notices.push('The library exceeds the native limit of 32 indexes or index sets per search. Choose a smaller scope in Admin Search.');
        result.partial = true;
        return result;
      }
      let admitted: ReturnedScopeBinding;
      try {
        admitted = binding(selection, await grant(selection, check));
      } catch (error) {
        check();
        result.notices.push(error instanceof Error ? error.message : 'The index scope is unavailable.');
        result.partial = true;
        return result;
      }
      result.selection = selection;
      const slices = [
        { label: 'Code', tool: 'find_code', args: { query, limit: 32, max_bytes: 65536, detail: true }, project: projectCode },
        { label: 'Documents', tool: 'document_facts', args: { name: query, limit: 32, max_bytes: 65536, compact: false }, project: projectDocuments },
      ] as const;
      for (const slice of slices) {
        try {
          const raw = await read(admitted, slice.tool, slice.args, check, packet => result.native.push(packet));
          const projected = slice.project(raw, scope.indexes);
          result.citations.push(...projected.citations);
          result.coverage.push(...projected.coverage);
          result.partial ||= projected.partial;
        } catch (error) {
          check();
          const reason = error instanceof Error ? error.message : 'Search could not be completed.';
          result.coverage.push(...scope.indexes.map(index => ({
            indexId: index.id, name: index.name, kind: slice.label, state: 'unavailable' as const, reasons: [reason],
          })));
          result.partial = true;
        }
      }
      result.citations = [...new Map(result.citations.map(citation => [citation.key, citation])).values()];
      return result;
    },

    async open(result: WorkbenchSearchResult, citation: SearchCitation, check: CheckCurrent) {
      if (!result.selection || !result.citations.includes(citation)) throw Error('Search again to open this citation.');
      const identity = await grant(result.selection, check);
      const admitted = { ...binding(result.selection, identity), indexIds: [citation.indexId], projectIds: citation.projects };
      let native: NativePacket | undefined;
      const raw = await read(admitted, 'read_file', {
        path: citation.path, revision: citation.revision, start_line: citation.range.start, end_line: citation.range.end,
        follow_moves: false, max_bytes: 8192, ...(citation.hash ? { known_hash: citation.hash } : {}),
      }, check, packet => { native = packet; });
      const content = citedText(raw, citation);
      return { content, native, error: content ? undefined : 'The indexed text for this exact citation is unavailable. Search again to find the current publication.' };
    },
  };
}
