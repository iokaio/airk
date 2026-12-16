// SPDX-License-Identifier: Apache-2.0
// Browser Workbench reads use explicit per-request scope for the bookmarked project.
import type { QualifiedOrigin, WorkbenchSearchScoring } from '../../contracts-gen/i3';
import { combinedRows, scoredSearch, SEARCH_SCORING_META } from '../../vscode/src/explorerSearch';
import { plainFailure } from '../../vscode/src/explorerErrors';
import { citationRead, defaultCodeSearch, selectedEvidenceIndexes, type EvidenceRequest, type VerifiedRead } from '../../vscode/src/workbench/evidenceReads';
import { watchLabel, type TreeFile, type TreeSearch } from './browserProjectTree';
import { call, callProject, type CallResult } from './api';
import { composerIndexes, projectSelection } from './projectSpace';
import { catalogMoved, onCurrentProject, onCurrentSelection, ProjectRefusal, refusalCode } from './projectScope';
import type { KnownSpace } from './recordBrowser';
import { browse, parentOf } from './folderPicker';
import { itemOf } from './catalogRequests';
import { jobsOf, READ_ONLY_JOBS, withWork } from './indexStatus';
import { body, isCatalogId, isDigest, OPS } from './operations';
import { returnedSearchScopeMatches, sameIds, searchBody, type ReturnedScopeBinding } from './searchScope';
import { createBrowserNativeMetadataCodec } from '../../ui/src/nativeMetadataCodec';
import {
  absoluteRoot, array, browseChild, citedText, currentVersion, directFolderPath, enrichPassageOutlines, fields, mergeCoverage, outlineHeadings, pageLimits, PASSAGE_OUT_OF_DATE, PASSAGE_UNCONFIRMED, passageOrigin, passageTitle, projectCode, projectDocuments, projectPassages,
  relativePath, rootContains, rootKey, string, VERSION_SUPERSEDED, workerStartRefusal,
  type SearchCitation, type SearchCoverage, type SearchIndex, type SourceFolder, type SourceScope,
} from '../../ui/src/workbench/search';

type BrowserPort = typeof call;
type CheckCurrent = () => void;
export type FolderCandidate = NonNullable<ReturnType<typeof browseChild>>;
type WorkbenchScope = {
  indexes: SearchIndex[];
  registered: string[];
  excluded: SearchCoverage[];
};

function fileMatchesBranch(file: TreeFile, project: string, index: string, root: string | undefined): boolean {
  const origin = file.origin;
  return origin.index_id === index && origin.project_ids.length === 1 && origin.project_ids[0] === project
    && root !== undefined && origin.source_root_id === root && !!relativePath(file.path) && file.path === origin.source_relative_path
    && !!relativePath(file.indexedPath);
}

/** Restores the shared fields of an answer. The reason why it cannot be confirmed goes with the error, not into its words. */
async function confirmedMetadata(metadata: ReturnType<typeof createBrowserNativeMetadataCodec>, body: Record<string, unknown>, check: CheckCurrent) {
  try {
    return await metadata.materializeNativeMetadata(body, check);
  } catch (error) {
    check();
    throw Error('AIRK gave an answer that this page could not confirm. Try again.', { cause: error });
  }
}

function resultOf(result: CallResult) {
  switch (result.kind) {
    case 'ok': return fields(result.envelope.result);
    case 'failed': {
      const error = result.envelope.error, native = fields(error.native);
      const diagnostic = native.error ?? native;
      const guidance = workerStartRefusal(diagnostic);
      throw Error(guidance ?? workerStartRefusal(error) ?? error.code, { cause: guidance ? diagnostic : error });
    }
    case 'transport': throw Error(result.message, { cause: { transport: true } });
    case 'no_session': throw Error('The project view has changed.');
  }
}

const itemKinds = { memberships: 'membership', sources: 'source' } as const;

const PROJECT_MOVED = 'The folders of this project changed. Refresh the project, then try again.';
/** An answer for another revision than the one that was named. The page then reads its project again. */
const movedCatalog = (message: string) => Error(message, { cause: { code: 'catalog_revision_changed' } });

const catalog = (port: BrowserPort, project: KnownSpace, check: CheckCurrent, selectedIndex?: string) =>
  onCurrentProject(project.id, project.revision, revision => catalogAt(revision, port, project, check, selectedIndex));

async function catalogAt(revision: number | null, port: BrowserPort, project: KnownSpace, check: CheckCurrent, selectedIndex?: string): Promise<WorkbenchScope> {
  const { namespace } = project;
  if (revision === null) throw Error('AIRK could not read the folders of this project. Refresh the project.');
  const list = async (kind: keyof typeof itemKinds, indexId?: string) => {
    const rows = [], seen = new Set<string>();
    let after: unknown = null;
    for (let n = 0; n < 128; n++) {
      check();
      const reply = await port(OPS.catalogPage, body.catalogPage(kind, kind === 'sources' ? { indexId } : { projectId: project.id }, after, revision));
      check();
      const page = fields(resultOf(reply).page);
      if (page.namespace !== namespace || page.revision !== revision || !Array.isArray(page.items)) throw movedCatalog(PROJECT_MOVED);
      for (const value of page.items) {
        const item = itemOf(value);
        if (!item || item.kind !== itemKinds[kind]) throw Error('AIRK gave a list of folders that this page cannot use. Refresh the project.');
        rows.push(item.value);
      }
      if (page.continuation === null) return rows;
      const cursor = fields(page.continuation), key = JSON.stringify(cursor);
      if (cursor.namespace !== namespace || cursor.revision !== revision || seen.has(key)) {
        throw Error('AIRK gave a list of folders that this page cannot use. Refresh the project.');
      }
      seen.add(key);
      after = cursor;
    }
    throw Error('This project has more folders than this page can read.');
  };

  const memberships = await list('memberships');
  const registered = project.members.flatMap(member => member.roots.map(root => root.path)), indexes: SearchIndex[] = [];
  const excluded: SearchCoverage[] = [];
  if (memberships.some(row => row.project_id !== project.id)) throw Error('AIRK answered about another project. Refresh the project.');

  if (selectedIndex && !project.members.some(member => member.id === selectedIndex)) {
    throw Error('The folder that you selected is no longer in this project. Choose another folder.');
  }
  for (const member of project.members) {
    const indexId = member.id;
    if (selectedIndex && indexId !== selectedIndex) continue;
    const exclude = (reason: string) => excluded.push({ indexId, name: member.name, kind: 'Scope', state: 'unqueried', reasons: [reason] });
    if (member.state === 'unindexed' || !member.roots.length) {
      exclude(member.state === 'missing' ? 'Index is missing' : 'Source setup incomplete');
      continue;
    }
    check();
    const reply = await port(OPS.catalogDetail, body.catalogDetail({ kind: 'index', id: indexId }, revision));
    check();
    const detail = fields(resultOf(reply).detail), item = itemOf(detail.item);
    if (detail.namespace !== namespace || detail.revision !== revision || item?.kind !== 'index'
        || item.value.id !== indexId || item.value.tombstone !== false) throw movedCatalog(PROJECT_MOVED);
    const value = item.value, name = string(value.name) || member.name, backing = fields(value.backing);
    const primaryRoot = absoluteRoot(backing.root), collection = string(backing.collection);
    if (!primaryRoot || !collection) {
      exclude('Index root could not be verified');
      continue;
    }
    const memberRows = memberships.filter(row => row.index_id === indexId && array(row.scope).length > 0);
    const roots = new Map<string, SourceFolder>(), aliases = new Set<string>();
    for (const source of await list('sources', indexId)) {
      if (source.enabled !== true) continue;
      const rootId = string(source.id), path = absoluteRoot(source.canonical_path);
      const observedRoot = member.roots.find(root => root.id === rootId);
      if (!observedRoot) continue;
      const sourceAliases = array(source.aliases).map(string);
      if (!isCatalogId('src_', rootId) || source.index_id !== indexId || !path || rootKey(path) !== rootKey(observedRoot.path) || roots.has(rootId)
          || typeof source.owner !== 'boolean' || (source.owner && rootKey(path) !== rootKey(primaryRoot))
          || !Array.isArray(source.aliases) || (source.owner && sourceAliases.length > 0)
          || sourceAliases.some(alias => !/^[a-z0-9_-]{1,32}$/.test(alias) || aliases.has(alias))
          || new Set(sourceAliases).size !== sourceAliases.length) {
        throw Error('AIRK gave a list of folders that this page cannot use. Refresh the project.');
      }
      roots.set(rootId, { path, primary: source.owner, aliases: sourceAliases });
      sourceAliases.forEach(alias => aliases.add(alias));
    }
    if (value.source_import !== 'complete' || roots.size !== member.roots.length) {
      exclude('Source setup incomplete');
      continue;
    }
    const scope = new Map<string, readonly SourceScope[]>();
    for (const member of memberRows) {
      const project = string(member.project_id);
      if (scope.has(project)) throw Error('AIRK gave a list of folders that this page cannot use. Refresh the project.');
      const atoms = array(member.scope).map(raw => {
        const atom = fields(raw), root = string(atom.source_root_id), kind = atom.kind;
        const path = kind === 'subtree' && atom.path === '' ? '' : relativePath(atom.path);
        if (!roots.has(root) || (kind !== 'exact' && kind !== 'subtree') || path === undefined) {
          throw Error('AIRK gave a list of folders that this page cannot use. Refresh the project.');
        }
        return { root, kind, path } as const;
      });
      scope.set(project, atoms);
    }
    if (scope.size > 0) indexes.push({ id: indexId, name, collection, roots, projects: scope });
    else exclude('Index is outside every readable project');
  }
  return { indexes, registered, excluded };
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
      || (path ? !observed || rootKey(observed) !== rootKey(path) : listing.path != null)) return error;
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
      throw Error('AIRK gave a list of folders that this page cannot use. Try again.');
    }
    cursors.add(next);
  }
  return { missing: [...missing.values()], partial: true };
}

function contextOrigin(raw: ReturnType<typeof fields>, citation: Pick<SearchCitation,'indexId'|'revision'|'rootId'|'relative'|'projects'>): QualifiedOrigin | undefined {
  const entry = fields(array(fields(raw.publication_vector).members)[0]);
  const publication = fields(entry.publication);
  const observed = /^airk-r1:([a-f0-9]{32}):(0|[1-9][0-9]{0,19}):([a-f0-9]{64})$/.exec(citation.revision);
  if (entry.state !== undefined && entry.state !== 'published' || !observed || entry.index_id !== citation.indexId || publication.token !== citation.revision ||
      publication.incarnation !== observed[1] || publication.revision !== observed[3] ||
      !Number.isSafeInteger(publication.generation) || String(publication.generation) !== observed[2] ||
      typeof publication.collection !== 'string' || !publication.collection) return undefined;
  return {
    index_id: citation.indexId,
    source_root_id: citation.rootId,
    source_relative_path: citation.relative,
    project_ids: [...citation.projects],
    publication: {
      collection: publication.collection, token: citation.revision, incarnation: observed[1],
      revision: observed[3], generation: Number(publication.generation),
    },
  };
}

/** The lines of a result in another version are another citation. They keep nothing of what the result said about them. */
function currentCitation(citation: SearchCitation, { revision, hash }: { revision: string; hash: string }): SearchCitation {
  const { indexId, indexName, rootId, projects, path, relative, range } = citation;
  return { indexId, indexName, rootId, projects, path, relative, range, revision, hash, kind: 'Passage', sourceState: 'document',
    key: JSON.stringify([indexId, rootId, relative, revision, range.start, range.end, hash]), title: relative.split('/').at(-1)!,
    label: range.start === range.end ? 'Line ' + range.start : 'Lines ' + range.start + '–' + range.end };
}

type Selection = ReturnType<typeof projectSelection>;
export type NativePacket = { operation: string; request: unknown; response: CallResult };

/** What a read of a result gave: its text with the origin to add it with, or why there is none. */
export type CitedRead = {
  content?: { text: string; truncated: boolean };
  origin?: QualifiedOrigin;
  native?: NativePacket;
  /** Why the text cannot be added. */
  refused?: string;
  /** The text is what the search found, and the index no longer confirms it. */
  outOfDate?: string;
  failure?: unknown;
  error?: string;
  /** The version that the result names can no longer be read, and the result kept no text. */
  superseded?: true;
  /** The same lines in the current version. They are another citation. */
  newer?: { citation: SearchCitation; origin: QualifiedOrigin };
};

export type WorkbenchSearchResult = {
  query: string;
  citations: SearchCitation[];
  coverage: SearchCoverage[];
  partial: boolean;
  rest?: 'more' | 'cut';
  /** Why a list without a next page ends early. */
  cut?: string[];
  notices: string[];
  titleReads?: NativePacket[];
  outlineEntries?: ReturnType<typeof outlineHeadings>;
  native: NativePacket[];
  selection?: Selection;
  scoring?: WorkbenchSearchScoring;
  /** The row of each scored result, in the order of the scores. A result without a row of its own has none. */
  scoredCodeIds?: readonly (string | undefined)[];
  scoredCount?: number;
  /** How to ask for the next page. It stays with the list on view when the project is read again. */
  continuation?: SearchContinuation;
};

/** Finds the row of each scored result. The best score of a row counts, and a result that is not on view has no row. */
function scoredRows(body: Record<string, unknown>, citations: readonly SearchCitation[], scored: readonly { ordinary_rank: number }[]) {
  const byPointer = new Map(citations.map(citation => [citation.resultPointer, citation]));
  const taken = new Set<string>();
  return scored.map(({ ordinary_rank }) => {
    const item = fields((Array.isArray(body.ranking) ? body.ranking : [])[ordinary_rank - 1]);
    const row = byPointer.get(string(item.result_pointer));
    if (!row || row.indexId !== item.index_id || taken.has(row.key)) return undefined;
    taken.add(row.key);
    return row.key;
  });
}

type SearchContinuation = {
  tool: string;
  args: Record<string, unknown>;
  selection: Selection;
  indexes: SearchIndex[];
  kind: 'code' | 'documents' | 'passages';
  tree?: TreeSearch;
  cursor: string;
};

function searchFailureError(message: string, cause: unknown, result: WorkbenchSearchResult): Error & { result: WorkbenchSearchResult } {
  return Object.assign(Error(message, { cause }), { result });
}

/** A part of a document that the service cannot read as one range of lines. */
export class LineRangeError extends Error {}

export const FILE_SUPERSEDED = 'The index has a newer version of this file, and the version that you chose can no longer be read.';
/** The version of an open file can no longer be read, and its file changed since or cannot be compared. */
export class SupersededFileError extends Error {
  constructor(readonly newer: TreeFile) { super(FILE_SUPERSEDED); }
}

/** The whole lines of one read. A line that the byte limit cut is left for the next read, unless it is the only one. */
export function completeLines(text: string, truncated: boolean): { lines: string[]; cut: boolean } {
  const lines = text.split('\n');
  const cut = truncated && lines.length === 1;
  // The service keeps the line break that ends each line.
  if (text.endsWith('\n') || truncated && !cut) lines.pop();
  return { lines: lines.map(line => line.replace(/\r$/, '')), cut };
}

function firstMemberError(raw: Record<string, unknown>): Record<string, unknown> | undefined {
  for (const value of array(raw.members)) {
    const member = fields(value);
    const packet = fields(fields(member.result).structuredContent ?? member.result);
    const error = fields(packet.error);
    if (Object.keys(error).length) return error;
  }
  return undefined;
}

/** File outlines and later pages arrive in any order. The list with more pages takes the titles and notes of the other. */
export function withOutlines(pages: WorkbenchSearchResult, outlined: WorkbenchSearchResult): WorkbenchSearchResult {
  const titles = new Map(outlined.citations.map(row => [row.key, row.title]));
  return { ...pages, citations: pages.citations.map(row => ({ ...row, title: titles.get(row.key) ?? row.title })),
    notices: outlined.notices, titleReads: outlined.titleReads, outlineEntries: outlined.outlineEntries };
}

export function browserWorkbenchSearch(project: KnownSpace, port: BrowserPort = call, scoped: typeof callProject = callProject) {
  let metadata: ReturnType<typeof createBrowserNativeMetadataCodec> | undefined;

  /** A read that a newer catalog refused goes out again when the folders are the same. Only the last packet is retained. */
  const read = async (selection: Selection, tool: string, args: Record<string, unknown>,
      check: CheckCurrent, retain: (packet: NativePacket) => void,
      scoring?: (value: WorkbenchSearchScoring | undefined) => void, materialized = false) => {
    let last: NativePacket | undefined;
    try {
      return await onCurrentSelection(selection, current => readAt(current, tool, args, check, packet => { last = packet; }, scoring, materialized));
    } finally { if (last) retain(last); }
  };
  const readAt = async (selection: Selection, tool: string, args: Record<string, unknown>,
      check: CheckCurrent, retain: (packet: NativePacket) => void,
      scoring?: (value: WorkbenchSearchScoring | undefined) => void, materialized = false) => {
    check();
    // Explicit subset fields keep singleton reads on the combined owner too.
    const arguments_ = tool === 'airk_query_scope'
      ? args : { ...args, project_ids: selection.project_ids, index_ids: selection.index_ids, member_availability: 'report' };
    const method = body.searchCall(tool, arguments_, 'full');
    const request = { selection, method };
    const reply = await scoped(project.id, 'search.call', request);
    check();
    if (reply.kind === 'failed') retain({ operation: tool, request, response: reply });
    const original = resultOf(reply);
    const raw = searchBody(original), observation = fields(fields(raw.selection).selection);
    if (fields(original.result).isError === true && !Array.isArray(raw.members)) {
      retain({ operation: tool, request, response: reply });
      throw Error(workerStartRefusal(raw.error) ?? (string(fields(raw.error).code) || 'AIRK refused this read. Try again.'),
        { cause: raw.error });
    }
    const binding: ReturnedScopeBinding = {
      scopeIdentity: string(observation.scope_identity), catalogRevision: selection.expected_catalog_revision,
      indexIds: selection.index_ids, projectIds: selection.project_ids,
    };
    if (tool === 'airk_query_scope') {
      const selected=fields(raw.selection);
      if (raw.schema !== 'airk.query-scope/1' || observation.owner !== 'admin'
          || !/^[0-9a-f]{64}$/.test(string(observation.scope_identity))
          || !/^[0-9a-f]{64}$/.test(string(raw.scope_identity)) || !/^[0-9a-f]{64}$/.test(string(selected.identity))
          || !sameIds(selected.project_ids,selection.project_ids,'prj_') || !sameIds(selected.index_ids,selection.index_ids,'idx_')
          || raw.catalog_revision !== selection.expected_catalog_revision || observation.catalog_revision !== selection.expected_catalog_revision) {
        throw movedCatalog('The folders of this project changed. Refresh the project, then search again.');
      }
      retain({ operation: tool, request, response: reply });
      return raw;
    }
    if (!returnedSearchScopeMatches(original, binding)) {
      throw Error(workerStartRefusal(raw.error) ?? (string(fields(raw.error).code) || 'AIRK answered for other folders than the ones you searched. Search again.'));
    }
    metadata ??= createBrowserNativeMetadataCodec();
    const verified = await confirmedMetadata(metadata, searchBody(original), check);
    check();
    if (!returnedSearchScopeMatches(verified, binding, true)) throw Error('AIRK answered for other folders than the ones you searched. Search again.');
    if (scoring) {
      const envelope = original.status === 'tool_result' ? fields(original.result) : original;
      scoring(scoredSearch(fields(envelope._meta)[SEARCH_SCORING_META], verified, {
        owner: 'admin', identity: binding.scopeIdentity, revision: binding.catalogRevision,
        indexes: binding.indexIds, projects: binding.projectIds,
      }));
    }
    retain({ operation: tool, request, response: reply });
    // Project the original native JSON so that agent pointers and publication
    // references address exactly the bytes delivered by the service.
    return materialized ? verified : raw;
  };

  /** The same lines as the index holds them now, whatever version the result names. Without an answer, the refusal of that version stands. */
  async function readCurrent(citation: Pick<SearchCitation, 'indexId' | 'rootId' | 'relative' | 'projects' | 'path' | 'range'>, check: CheckCurrent) {
    const { arguments: { revision: _named, known_hash: _hash, ...args }, tool } = citationRead({ path: citation.path, revision: '', start: citation.range.start, end: citation.range.end });
    try {
      let native: NativePacket | undefined;
      const raw = await read(projectSelection(project, [citation.indexId]), tool, args, check, packet => { native = packet; });
      const version = currentVersion(raw, citation.indexId);
      const origin = version && contextOrigin(raw, { ...citation, revision: version.revision });
      return version && origin ? { ...version, origin, native, content: citedText(raw, { ...citation, ...version }) } : undefined;
    } catch {
      check();
      return undefined;
    }
  }

  async function openCitation(citation: SearchCitation, check: CheckCurrent): Promise<CitedRead> {
    if (citation.projects.length !== 1 || citation.projects[0] !== project.id || !project.members.some(member =>
      member.id === citation.indexId && member.roots.some(root => root.id === citation.rootId && !root.missing))) {
      throw Error('This file is outside the folders of this project.');
    }
    const selection = projectSelection(project, [citation.indexId]);
    let native: NativePacket | undefined;
    const input = citationRead({ path: citation.path, revision: citation.revision, hash: citation.hash,
      start: citation.range.start, end: citation.range.end });
    const settled = (content: { text: string; truncated: boolean }, origin: QualifiedOrigin | undefined) => ({ content, native,
      origin: content.truncated ? undefined : origin,
      refused: content.truncated ? 'This passage is too long to add whole. Open the file and choose fewer lines.'
        : origin ? undefined : 'AIRK could not confirm where this passage came from, so it cannot be added.' });
    let raw: Record<string, unknown>;
    try {
      raw = await read(selection, input.tool, input.arguments, check, packet => { native = packet; });
    } catch (error) {
      check();
      if (!native) throw error;
      return { native, failure: error, error: plainFailure(error)?.message ?? (error instanceof Error ? error.message : 'AIRK could not read this file. Try again.') };
    }
    const content = citedText(raw, citation);
    if (content) return settled(content, contextOrigin(raw, citation));
    // The index keeps only its newest version. The same file in that version holds the same lines.
    const now = await readCurrent(citation, check);
    check();
    const newer = now && now.revision !== citation.revision ? now : undefined;
    if (now?.content && citation.hash && now.hash === citation.hash) {
      native = now.native;
      return settled(now.content, now.origin);
    }
    const refusal = firstMemberError(raw), held = passageOrigin(citation);
    if (held && (newer || refusal && refusal.retryable !== true)) {
      return { content: { text: citation.text!, truncated: false }, native, origin: held, outOfDate: newer ? PASSAGE_OUT_OF_DATE : PASSAGE_UNCONFIRMED };
    }
    if (newer) return { native, error: VERSION_SUPERSEDED, superseded: true,
      ...(newer.content && { newer: { citation: currentCitation(citation, newer), origin: newer.origin } }) };
    return { native, failure: refusal && Error(string(refusal.code), { cause: refusal }),
      error: 'The indexed text for this exact citation is unavailable. Search again to find the current version.' };
  }

  /** The same file in the version that the index holds now, if that is another one. */
  async function currentFile(file: TreeFile, check: CheckCurrent): Promise<TreeFile & { hash: string } | undefined> {
    const { origin } = file;
    const now = await readCurrent({ indexId: origin.index_id, rootId: origin.source_root_id, relative: file.path, projects: origin.project_ids,
      path: file.indexedPath, range: { start: 1, end: 1 } }, check);
    return now && now.revision !== origin.publication.token ? { path: file.path, indexedPath: file.indexedPath, origin: now.origin, hash: now.hash } : undefined;
  }

  /** Lines of one version of a listed file. With `show`, a range that does not fit gives the whole lines that do, and where they end. */
  async function fileLines(file: TreeFile, start: number, end: number, check: CheckCurrent, show: boolean) {
    if (!Number.isInteger(start) || !Number.isInteger(end) || start < 1 || end < start) {
      throw Error('Choose a valid line range.');
    }
    const { origin } = file;
    const member = project.members.find(item => item.id === origin.index_id);
    if (!fileMatchesBranch(file, project.id, origin.index_id, origin.source_root_id)
      || !member?.roots.some(root => !root.missing && root.id === origin.source_root_id)) {
      throw Error('The listed file is outside this project. Refresh the tree.');
    }
    const citation = { indexId: origin.index_id, rootId: origin.source_root_id, path: file.indexedPath, relative: file.path,
      revision: origin.publication.token, projects: origin.project_ids, range: { start, end } };
    const input = citationRead({ path: citation.path, revision: citation.revision, start, end });
    const raw = await read(projectSelection(project, [citation.indexId]), input.tool,
      { ...input.arguments, max_bytes: end > start ? 32768 : input.arguments.max_bytes, origin_publication: citation.revision },
      check, () => {}, undefined, true);
    const rows = combinedRows(raw);
    const hit = rows?.length === 1 ? rows[0] : undefined;
    if (!hit || hit.origin.index_id !== citation.indexId || hit.origin.project_ids.length !== 1 || hit.origin.project_ids[0] !== project.id
      || hit.origin.source_root_id !== citation.rootId || hit.origin.source_relative_path !== citation.relative
      || hit.origin.publication.token !== citation.revision) {
      const refused = firstMemberError(raw);
      if (refused?.field === 'range') throw new LineRangeError('These lines are on different pages or sections. Choose fewer lines.');
      throw Error('The read lines did not match the listed file. Refresh the project.');
    }
    const content = citedText(raw, citation), verified = contextOrigin(raw, citation);
    if (!verified || !content) throw Error('These lines are not available in the indexed version. Refresh the project.');
    if (!show && content.truncated) throw Error('These lines are too long to add together. Choose fewer lines.');
    const { lines, cut } = completeLines(content.text, content.truncated);
    if (lines.length > end - start + 1 || !content.truncated && lines.length !== end - start + 1) {
      throw new LineRangeError('AIRK returned a different number of lines. Refresh the project.');
    }
    const sourceHash = string(fields(hit.row.citation).content_hash);
    return {
      origin: verified, text: content.text, lines, cut, end: start + lines.length - 1,
      sourceHash: /^[a-f0-9]{64}$/.test(sourceHash) ? sourceHash : undefined,
    };
  }

  async function treeWatchAt(selection: Selection, ids: string[], check: CheckCurrent) {
    const states: Record<string,string>={}, cursors=new Set<string>();
    let cursor:string|undefined, identity:string|undefined;
    for(let n=0;n<128;n++) {
      const raw=await readAt(selection,'airk_query_scope',{view:'indexes',project_id:project.id,include_watch:true,
        limit:32,max_bytes:32768,...(cursor && {cursor})},check,()=>{});
      const selected=fields(raw.selection);
      const observed=JSON.stringify([raw.scope_identity,selected.identity,fields(selected.selection).scope_identity]);
      if(raw.view!=='indexes' || !Array.isArray(raw.items) || (identity && identity!==observed))
        throw Error('The folders of this project changed while they were checked. Refresh the tree.');
      identity=observed;
      for(const value of raw.items) {
        const row=fields(value), index=string(row.index_id), member=fields(fields(row.membership).membership);
        const label=watchLabel(row.watch_state);
        if(!ids.includes(index) || member.index_id!==index || member.project_id!==project.id || Object.hasOwn(states,index) || !label)
          throw Error('AIRK gave an answer about another folder. Refresh the tree.');
        states[index]=label;
      }
      if(raw.truncated===false && raw.cursor===null) {
        if(Object.keys(states).length!==ids.length)throw Error('AIRK did not answer about every folder. Refresh the tree.');
        return states;
      }
      cursor=string(raw.cursor);
      if(!cursor || cursors.has(cursor))throw Error('Watch status is incomplete. Refresh the tree.');
      cursors.add(cursor);
    }
    throw Error('This project has more folders than this page can check.');
  }

  return {
    async treeWatch(check: CheckCurrent): Promise<Record<string, string>> {
      const ids=composerIndexes(project).map(row=>row.id).sort();
      // The pages of one list belong to one revision, so a newer catalog starts the list over.
      if (!ids.length) return {};
      return onCurrentSelection(projectSelection(project,ids), selection => treeWatchAt(selection,ids,check));
    },
    async captureEvidence(check: CheckCurrent) {
      const scope = await catalog(port, project, check);
      if (!scope.indexes.length) throw Error('No readable indexes are available in this project.');
      const indexes = scope.indexes.map(({ id, name }) => ({ id, name }));
      const readEvidence = async (input: EvidenceRequest, current: CheckCurrent, retain: (packet: NativePacket) => void, materialized = false): Promise<VerifiedRead> => {
        let packet: NativePacket | undefined;
        const selection = projectSelection(project, selectedEvidenceIndexes(input, indexes.map(index => index.id)).sort());
        const { index_ids: _selected, ...arguments_ } = input.arguments;
        const payload = await read(selection, input.tool, arguments_, current, observed => {
          packet = observed;
          retain(observed);
        }, undefined, materialized);
        if (!packet) throw Error('AIRK gave an answer that this page cannot use. Try again.');
        return { payload, observation: packet };
      };
      return { indexes, read: readEvidence };
    },

    async missingFolders(workspace: string, check: CheckCurrent): Promise<{ missing: FolderCandidate[]; partial: boolean }> {
      const scope = await catalog(port, project, check);
      return missingFolders(port, workspace, scope.registered, check);
    },

    async indexingJob(indexId: string, check: CheckCurrent): Promise<string | undefined> {
      const detailReply = await onCurrentProject(project.id, project.revision, async revision => {
        const reply = await port(OPS.catalogDetail, body.catalogDetail({ kind: 'index', id: indexId }, revision)), code = refusalCode(reply);
        if (catalogMoved(code)) throw Error(code);
        return reply;
      });
      check();
      if (detailReply.kind !== 'ok') return undefined;
      const detail = fields(fields(detailReply.envelope.result).detail);
      const item = fields(detail.item);
      const value = fields(item.value);
      const binding = string(fields(value.backing).binding);
      if (detail.namespace !== project.namespace || detail.revision !== project.revision
        || item.kind !== 'index' || value.id !== indexId || !isDigest(binding)) return undefined;
      const progressReply = await port(OPS.indexesProgress, body.indexesProgress(binding));
      check();
      if (progressReply.kind !== 'ok') return undefined;
      const read = fields(progressReply.envelope.result);
      if (read.status !== 'progress' || read.project !== binding || read.project_paused === true) return undefined;
      const { job } = jobsOf(withWork({}, progressReply));
      return job && !READ_ONLY_JOBS.has(job.kind) && typeof job.id === 'string' && job.id ? job.id : undefined;
    },

    async search(query: string, check: CheckCurrent, selectedIndex?: string,
      kind: 'code' | 'documents' | 'passages' = 'code', tree?: TreeSearch,
      showPassages?: (snapshot: WorkbenchSearchResult) => void): Promise<WorkbenchSearchResult> {
      if(tree && (tree.index!==selectedIndex || kind!=='passages')) throw Error('Select the tree item again.');
      if (tree?.file && !fileMatchesBranch(tree.file, project.id, tree.index, tree.root)) {
        throw Error('The listed file does not belong to the selected tree item. Refresh the tree.');
      }
      const scope = await catalog(port, project, check, selectedIndex);
      const branch = tree;
      if (branch?.root && scope.indexes.length && !scope.indexes.find(index => index.id === branch.index)?.roots.has(branch.root)) {
        throw Error('The folder that you selected is unavailable. Refresh the tree.');
      }
      const result: WorkbenchSearchResult = {
        query, citations: [], coverage: [...scope.excluded], native: [], notices: [],
        partial: project.state === 'partial' || project.truncated || scope.excluded.length > 0,
      };
      if (selectedIndex) result.notices.push('Search is limited to the selected index.');
      if (!scope.indexes.length) {
        result.notices.push('No readable indexes are available. Add a folder or add an index to a project.');
        result.partial = true;
        return result;
      }
      const selection = projectSelection(project, scope.indexes.map(index => index.id).sort());
      result.selection = selection;
      const toolInput: { tool: string; arguments: Record<string, unknown> } = kind === 'passages'
        ? { tool: 'airk_search', arguments: { query, limit: 32, max_bytes: 65536,
          ...(tree?.root && { source_root_id: tree.root }),
          ...(tree?.file && { exact_path: tree.file.indexedPath, origin_publication: tree.file.origin.publication.token }) } }
        : kind === 'code' ? defaultCodeSearch(query)
        : { tool: 'airk_document_facts', arguments: { name: query, limit: 32, max_bytes: 65536, compact: false } };
      let raw: Record<string, unknown>;
      let annotation: WorkbenchSearchScoring | undefined;
      const ask = () => read(selection, toolInput.tool, toolInput.arguments, check,
        packet => result.native.push(packet),
        kind === 'passages' ? scoring => { result.scoring = scoring; }
          : kind === 'code' ? value => { annotation = value; } : undefined);
      try {
        raw = await ask();
        // A search inside a file is a new question about that file, so it goes to the version that the index holds now.
        const newer = tree?.file && firstMemberError(raw) && await currentFile(tree.file, check);
        if (tree && newer) {
          tree = { ...tree, file: newer };
          toolInput.arguments = { ...toolInput.arguments, origin_publication: newer.origin.publication.token };
          result.native.length = 0;
          raw = await ask();
        }
      } catch (error) {
        check();
        const reason = error instanceof Error ? error.message : 'Search could not be completed.';
        const coverageKind = kind === 'code' ? 'Code' as const : kind === 'documents' ? 'Documents' as const : 'Scope' as const;
        result.coverage.push(...scope.indexes.map(index => ({
          indexId: index.id, name: index.name, kind: coverageKind, state: 'unavailable' as const, reasons: [reason],
        })));
        result.partial = true;
        throw searchFailureError(reason, error instanceof ProjectRefusal ? error : error instanceof Error ? error.cause : undefined, result);
      }
      const { cursor, rest, cut } = pageLimits(raw);
      if (rest) Object.assign(result, { rest, cut, partial: true });
      const continuation: SearchContinuation | undefined = cursor
        ? { tool: toolInput.tool, args: toolInput.arguments, selection, indexes: scope.indexes, kind, tree, cursor }
        : undefined;
      if (kind === 'passages') {
        const projected = projectPassages(raw, scope.indexes, query);
        const within = tree;
        if(within && projected.citations.some(hit=>hit.indexId!==within.index || hit.projects.length!==1 || hit.projects[0]!==project.id
          || within.root && hit.rootId!==within.root || within.file && (hit.path!==within.file.indexedPath
          || hit.relative!==within.file.path || hit.revision!==within.file.origin.publication.token))){
          throw Error('AIRK answered for another file or folder than the one you chose. Refresh the project, then try again.');
        }
        result.citations = projected.citations.map(hit => ({ ...hit, title: passageTitle(hit, []) }));
        result.coverage.push(...projected.coverage);
        result.partial ||= projected.partial;
        if (result.scoring) result.scoredCount = result.citations.length;
        if (!projected.coverage.some(row => row.state === 'complete' || row.state === 'partial') && !result.citations.length) {
          const cause = firstMemberError(raw);
          throw searchFailureError(string(cause?.message) || string(cause?.code) || 'Search could not be completed.', cause, result);
        }
        if (continuation) result.continuation = continuation;
        if (result.citations.length === 0) return result;

        // The validated passages are usable while optional same-publication titles load.
        showPassages?.(result);
        let enriched = result;
        const current = () => {
          try { check(); return true; } catch { return false; }
        };
        await enrichPassageOutlines<NativePacket>(result.citations, async (hit, retain) => {
          const index = scope.indexes.find(index => index.id === hit.indexId)!;
          const outline = await read(projectSelection(project, [index.id]), 'airk_outline', {
            path: hit.path, origin_publication: hit.revision, compact: false, limit: 100, max_bytes: 16384,
          }, check, retain);
          return projectDocuments(outline, [index]);
        }, current, ({ titles, outlineEntries, outlineNotes, titleReads }) => {
          enriched = { ...result, citations: result.citations.map((hit, i) => ({ ...hit, title: titles[i] })),
            notices: [...result.notices, ...outlineNotes], titleReads, outlineEntries };
          showPassages?.(enriched);
        });
        return enriched;
      }
      const projected = kind === 'code' ? projectCode(raw, scope.indexes) : projectDocuments(raw, scope.indexes);
      // The service lists a definition and its uses one by one. Those with the same lines are one row here, the first of them.
      const rows = new Map<string, SearchCitation>();
      for (const citation of projected.citations) if (!rows.has(citation.key)) rows.set(citation.key, citation);
      const citations = [...rows.values()];
      if (annotation) {
        if (annotation.state === 'scored') result.scoredCodeIds = scoredRows(raw, projected.citations, annotation.scored);
        result.scoring = annotation;
        result.scoredCount = citations.length;
      }
      result.citations = citations;
      result.coverage.push(...projected.coverage);
      result.partial ||= projected.partial;
      if (!projected.coverage.some(row => row.state === 'complete' || row.state === 'partial') && !result.citations.length) {
        const cause = firstMemberError(raw);
        throw searchFailureError(string(cause?.message) || string(cause?.code) || 'Search could not be completed.', cause, result);
      }
      if (continuation) result.continuation = continuation;
      return result;
    },

    async more(previous: WorkbenchSearchResult, check: CheckCurrent): Promise<WorkbenchSearchResult> {
      const next = previous.continuation;
      if (!next || previous.rest !== 'more') throw Error('No more results are available.');
      const packets: NativePacket[] = [];
      const raw = await read(next.selection, next.tool, { ...next.args, cursor: next.cursor }, check,
        packet => packets.push(packet));
      const { cursor, rest, cut } = pageLimits(raw);
      const projected = next.kind === 'passages'
        ? projectPassages(raw, next.indexes, previous.query)
        : next.kind === 'code' ? projectCode(raw, next.indexes) : projectDocuments(raw, next.indexes);
      if (next.kind === 'passages' && next.tree && projected.citations.some(hit =>
        hit.indexId !== next.tree!.index || hit.projects.length !== 1 || hit.projects[0] !== project.id
        || next.tree!.root && hit.rootId !== next.tree!.root || next.tree!.file && (hit.path !== next.tree!.file.indexedPath
        || hit.relative !== next.tree!.file.path || hit.revision !== next.tree!.file.origin.publication.token))) {
        throw Error('AIRK answered for another file or folder than the one you chose. Refresh the project, then try again.');
      }
      const shown = previous.citations.length;
      // A passage key ends with its position in the list, so a later page counts on from the rows before it.
      const added = next.kind === 'passages'
        ? projected.citations.map((hit, at) => ({ ...hit, title: passageTitle(hit, []),
          key: hit.key.replace(/:\d+$/, ':' + (shown + at + 1)) }))
        : [...new Map(projected.citations.map(citation => [citation.key, citation])).values()]
          .filter(citation => !previous.citations.some(row => row.key === citation.key));
      return {
        ...previous,
        citations: [...previous.citations, ...added],
        coverage: mergeCoverage(previous.coverage, projected.coverage),
        native: [...previous.native, ...packets],
        partial: previous.partial || projected.partial || rest !== undefined,
        rest,
        cut,
        continuation: cursor ? { ...next, cursor } : undefined,
      };
    },

    /** Lines of an open file. The index keeps one version: an unchanged file is read from the newest one, and `origin` names it. */
    async treeLines(file: TreeFile, start: number, end: number, check: CheckCurrent, show = false): ReturnType<typeof fileLines> {
      try {
        return await fileLines(file, start, end, check, show);
      } catch (error) {
        check();
        // A read that AIRK refused as a whole says nothing about the version.
        if (error instanceof LineRangeError || error instanceof Error && error.cause !== undefined) throw error;
        const now = await currentFile(file, check);
        if (!now) throw error;
        if (!file.hash || now.hash !== file.hash) throw new SupersededFileError(now);
        return fileLines(now, start, end, check, show);
      }
    },
    currentFile,
    openCitation,
    async open(result: WorkbenchSearchResult, citation: SearchCitation, check: CheckCurrent) {
      if (!result.selection || !result.citations.includes(citation)) throw Error('Search again to open this citation.');
      return openCitation(citation, check);
    },
  };
}
