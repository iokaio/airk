// SPDX-License-Identifier: Apache-2.0
import { savedSourceObservation } from '../../../vscode/src/savedSourceObservation';
import { presentError } from '../errorCatalog';
import type { VectorEngineReindexRequired } from '../../../contracts-gen/vector_engine';
import type { AgentCoverage, AgentEvidence, AgentLocation, LineRange, QualifiedOrigin, RankedOrigin, ScoredSearchPosition, WorkbenchSearchScoring } from '../../../contracts-gen/i3';

export const ROLE_GUIDES = [
  { role: 'Architect', question: 'Which behavior governs when the contract and implementation disagree?', query: 'Manuscript DOCX' },
  { role: 'Developer', question: 'Which date should the v2 payout export write?', query: 'settlement date' },
  { role: 'QA', question: 'What proves the patched export omitted the Cut scene?', query: 'Cut scene' },
  { role: 'Writer', question: 'What can the compatibility guide safely say?', query: 'omit scenes marked Cut' },
] as const;

export type Fields = Record<string, unknown>;
export const fields = (value: unknown): Fields =>
  value !== null && typeof value === 'object' && !Array.isArray(value) ? value as Fields : {};
export const array = (value: unknown): unknown[] => Array.isArray(value) ? value : [];
export const string = (value: unknown): string => typeof value === 'string' ? value : '';
const WORKER_START_EXHAUSTED = 'worker_start_exhausted';
const REINDEX_MESSAGE = 'This index was built with a previous vector engine. Open Management and reindex it to search again.';
const revisionToken = /^airk-r1:([a-f0-9]{32}):(0|[1-9][0-9]{0,19}):([a-f0-9]{64})$/;

export function indexedVersion(revision: string | undefined): string {
  const generation = revision && revisionToken.exec(revision)?.[2];
  return generation ? 'Indexed version ' + generation : 'Indexed copy';
}

/** Both the editor and browser use the message from the native read. */
export function vectorEngineRefusal(error: unknown): string | undefined {
  const {code, action, collection, expected_engine, indexed_revision, recorded_engine, retryable, message, ...unknown} =
    fields(error) as Partial<VectorEngineReindexRequired>;
  const identifier = (value: unknown) => typeof value === 'string' && /^[a-z0-9_-]{1,64}$/.test(value);
  const generation = typeof indexed_revision === 'string' && revisionToken.exec(indexed_revision)?.[2];
  return code === 'vector_engine_reindex_required' && action === 'reindex' && message === REINDEX_MESSAGE
    && expected_engine === 'candle-cpu' && retryable === false && identifier(collection)
    && (recorded_engine == null || identifier(recorded_engine))
    && generation && (generation.length < 20 || generation <= '18446744073709551615')
    && Object.keys(unknown).length === 0 ? message : undefined;
}

function registryBusyMessage(): string {
  const { message, nextStep } = presentError({ code: 'registry_busy' }, { dispatch: 'read' });
  return message + ' ' + nextStep;
}

export function nativeReadRefusal(error: unknown): string | undefined {
  const vector = vectorEngineRefusal(error);
  if (vector) return vector;
  const {code, message} = fields(error);
  if (code === 'registry_busy') return registryBusyMessage();
  if (code !== WORKER_START_EXHAUSTED) return undefined;
  return typeof message === 'string' && message ? `${code} — ${message}` : code;
}

// Existing editor transports import this symbol from their bundled projection.
export { nativeReadRefusal as workerStartRefusal };

export function searchCoverageReason(reason: string): string {
  if (reason === 'registry_busy') return registryBusyMessage();
  return reason === WORKER_START_EXHAUSTED || reason.startsWith(WORKER_START_EXHAUSTED + ' — ')
    ? reason : reason.replaceAll('_', ' ');
}

function memberSearchError(member: Fields): Fields {
  return fields(fields(fields(member.result).structuredContent ?? member.result).error);
}

export function codeCoverageReasons(member: unknown, reasons: readonly string[]): readonly string[] {
  const error = memberSearchError(fields(member));
  const refusal = nativeReadRefusal(error);
  return refusal ? [refusal, ...reasons.filter(reason => reason !== error.code)] : reasons;
}

const utf8 = (value: string): number => new TextEncoder().encode(value).length;
const control = /[\u0000-\u001f\u007f]/;
const drive = /^[A-Za-z]:\\/;
const id = (prefix: string, value: unknown): boolean => new RegExp('^' + prefix + '_[a-f0-9]{32}$').test(string(value));
const safeSegment = (part: string): boolean => !!part && part !== '.' && part !== '..' && !control.test(part);
const windowsSegment = (part: string): boolean => safeSegment(part)
  && !/[:*?"<>|]|[ .]$|^(?:con|prn|aux|nul|com[1-9]|lpt[1-9])(?:\.|$)/i.test(part);

export function searchQuery(value: string): string | undefined {
  const query = value.trim();
  return query && !control.test(query) && utf8(query) <= 4096 ? query : undefined;
}

/** A canonical indexed path is only ever sent as a JSON field to a scoped I3 read. */
export function relativePath(value: unknown): string | undefined {
  const path = string(value);
  return path && utf8(path) <= 4096 && !/[\\:]/.test(path) && path.split('/').every(safeSegment) ? path : undefined;
}

/** Check absolute folder spellings before treating any catalog or browse row as a root. */
export function absoluteRoot(value: unknown): string | undefined {
  const raw = string(value);
  const path = raw.startsWith("\\\\?\\UNC\\") ? '\\\\' + raw.slice(8)
    : /^\\\\\?\\[A-Za-z]:\\/.test(raw) ? raw.slice(4) : raw;
  if (!path || utf8(path) > 4096 || control.test(path)) return undefined;
  if (drive.test(path)) return !path.includes('/') && (path.length === 3 || path.slice(3).split('\\').every(windowsSegment)) ? path : undefined;
  if (path.startsWith('\\\\')) {
    const segments = path.slice(2).split('\\');
    return segments.length >= 2 && !path.includes('/') && segments.every(windowsSegment) ? path : undefined;
  }
  return path === '/' || (path.startsWith('/') && !path.includes('\\') && path.slice(1).split('/').every(safeSegment)) ? path : undefined;
}

export function rootKey(root: string): string {
  return root.startsWith('/') ? root : root.toLowerCase();
}

export function rootContains(parent: string, child: string): boolean {
  const outer = rootKey(parent), inner = rootKey(child);
  const separator = outer.startsWith('/') ? '/' : '\\';
  return inner === outer || inner.startsWith(outer.endsWith(separator) ? outer : outer + separator);
}

export type WriteAccess = { folder: string; enforced: boolean; readOnly: boolean };

export function nativeRoot(path: string): string | undefined {
  return absoluteRoot(/^(?:[A-Za-z]:|\/\/)/.test(path) ? path.replaceAll('/', '\\') : path);
}

export function rootWriteAccess(path: string, mode: WriteAccess): string {
  if (mode.readOnly) return 'read-only';
  const folder = nativeRoot(mode.folder), root = nativeRoot(path);
  if (!folder || !root) return 'in scope';
  if (rootContains(folder, root)) return mode.enforced ? 'writable' : 'intended folder';
  if (rootContains(root, folder)) return mode.enforced ? 'partly writable' : 'contains intended folder';
  return mode.enforced ? 'read-only' : 'in scope';
}

export function directFolderPath(parent: string, name: string, value: unknown): string | undefined {
  const path = absoluteRoot(value);
  const separator = parent.startsWith('/') ? '/' : '\\';
  const expected = (parent.endsWith(separator) ? parent : parent + separator) + name;
  return path && safeSegment(name) && !/[\\/]/.test(name) && rootKey(path) === rootKey(expected) ? path : undefined;
}

/** Only exact, visible, direct children from the selected folder listing are index actions. */
export function browseChild(parent: string, value: unknown): { name: string; path: string } | undefined {
  const entry = fields(value), name = string(entry.name), path = directFolderPath(parent, name, entry.path);
  if (!path || name.startsWith('.') || entry.hidden === true
      || entry.kind !== 'folder' || entry.airk_location !== undefined
      || array(entry.indexes).some(mark => ['index_data', 'indexed_root'].includes(string(fields(mark).use)))) return undefined;
  return { name, path };
}

export type SourceFolder = { path: string; primary: boolean; aliases: readonly string[] };
export type SourceScope = { root: string; kind: 'exact' | 'subtree'; path: string };
export type SearchIndex = {
  id: string;
  name: string;
  collection: string;
  roots: ReadonlyMap<string, SourceFolder>;
  projects: ReadonlyMap<string, readonly SourceScope[]>;
  open?: true;
};
export type SearchCitation = {
  key: string;
  resultPointer?: string;
  indexId: string;
  indexName: string;
  rootId: string;
  projects: readonly string[];
  path: string;
  relative: string;
  revision: string;
  range: LineRange;
  liveRange?: LineRange;
  title: string;
  label: string;
  kind: string;
  sourceState: AgentLocation['source_state'] | 'document';
  text?: string;
  /** `text` is the text of these lines, as the search itself returned it, and not only a name. */
  passage?: { collection: string };
  hash?: string;
  excerpt?: string;
  excerptLine?: number;
  outlineName?: string;
};
export type SearchCoverage = {
  indexId: string;
  name: string;
  kind: 'Code' | 'Documents' | 'Scope';
  state: AgentCoverage;
  reasons: readonly string[];
  summary?: string;
  /** What the summary says, so that a later page of the same search can be added to it. */
  facts?: MemberFacts;
};
// Code scores carry a verified location ID. Passage scores refer directly to
// the ordinary native ranking. Both graphical hosts retain that original list.
export function searchResultOrder<T>(rows: readonly T[], keyOf: (row: T) => string,
  scoring: WorkbenchSearchScoring | undefined, codeIds: readonly (string | null | undefined)[] | undefined, ordinary: boolean) {
  const original = { ordered: rows, scores: new Map<string, ScoredSearchPosition>(), canToggle: false };
  if (scoring?.state !== 'scored' || !scoring.scored.length) return original;
  if (codeIds ? codeIds.length !== scoring.scored.length : rows.length !== scoring.ordinary_count) return original;
  const scores = new Map<string, ScoredSearchPosition>();
  const byId = new Map(rows.map(row => [keyOf(row), row]));
  const prefix: T[] = [];
  for (const [offset, position] of scoring.scored.entries()) {
    const id = codeIds?.[offset];
    // A scored code result without a row of its own leaves the other scores in place.
    if (codeIds && id == null) continue;
    const row = id != null ? byId.get(id) : rows[position.ordinary_rank - 1];
    if (row === undefined || scores.has(keyOf(row))) return original;
    scores.set(keyOf(row), position);
    prefix.push(row);
  }
  if (!prefix.length) return original;
  if (ordinary) return { ...original, canToggle: true };
  return { ordered: [...prefix, ...rows.filter(row => !scores.has(keyOf(row)))], scores, canToggle: true };
}

export function searchSummary(options: {
  busy: boolean; completed: boolean; failed?: boolean; partial: boolean; stale?: boolean;
  matches: number; folders: readonly { id: string; state: string }[];
}): string {
  if (options.busy) return 'Searching…';
  if (options.failed) return '';
  if (!options.completed) return 'Enter a query to search the selected folders.';
  const searched = new Set(options.folders.filter(row => row.state === 'complete' || row.state === 'partial').map(row => row.id)).size;
  if (!searched && !options.matches) return 'No folders could be searched. Check the selected folders and try again.';
  const matches = options.matches === 1 ? '1 match' : options.matches ? options.matches.toLocaleString() + ' matches' : 'No matches';
  const scope = searched ? ' in ' + searched.toLocaleString() + (searched === 1 ? ' folder searched' : ' folders searched') : '';
  const skipped = options.partial ? '. Some folders or results could not be included.' : '';
  const stale = options.stale ? 'Previous results. ' : '';
  return stale + matches + scope + skipped;
}

export function searchFolderStatus(state: string): string {
  switch (state) {
    case 'complete': return 'Searched';
    case 'partial': return 'Partly searched';
    case 'unqueried': return 'Not searched';
    default: return 'Could not search';
  }
}

export type SearchProjection = { citations: SearchCitation[]; coverage: SearchCoverage[]; partial: boolean };

const positive = (value: unknown): value is number => Number.isSafeInteger(value) && Number(value) > 0;
function range(value: unknown): LineRange | undefined {
  const { start, end } = fields(value);
  return positive(start) && positive(end) && start <= end ? { start, end } : undefined;
}

const coverageReasons: Record<string, string> = {
  count_limit: 'result limit reached', byte_limit: 'response size limit reached', deadline: 'time limit reached',
  source_check_limit: 'source check limit reached', source_unconfirmed: 'source verification incomplete',
  worker_start_exhausted: 'the search worker could not start',
  root_unavailable: 'a source folder was unavailable', member_unavailable: 'the folder was unavailable',
  shared_budget_exhausted: 'shared search budget used', member_not_queried: 'the read did not reach this folder',
  helper_unavailable: 'meaning-based search could not run', semantic_coverage_incomplete: 'its meaning-based search is not finished yet',
  semantic_failed: 'its meaning-based search could not be built', semantic_upgrade_pending: 'its meaning-based search needs an update',
  discovery_incomplete: 'some of its files are not indexed yet', 'unverified citation': 'some citations could not be verified',
  member_failure_or_budget_cutoff: 'an index did not answer, so the list cannot go on',
  combined_cursor_unavailable: 'the list is too long to go on',
};

function memberMessage(value: unknown): string {
  const message = string(value).trim();
  return /[A-Za-z]\s+[A-Za-z]/.test(message) && !/\b(?:idx_|prj_|src_|grt_|dny_|airk-r1:)|\b[0-9a-f]{32,}\b|\b[a-z]+(?:_[a-z0-9]+){1,}\b/i.test(message)
    ? message : '';
}

export function coverageReason(value: unknown): string {
  const key = string(fields(value).reason ?? value);
  const refusal = key.startsWith(WORKER_START_EXHAUSTED + ' — ') && memberMessage(key.slice(WORKER_START_EXHAUSTED.length + 3));
  return refusal || (Object.hasOwn(coverageReasons, key) ? coverageReasons[key] : memberMessage(key));
}


export function searchMemberPacket(member: Fields): Fields {
  return fields(fields(member.result).structuredContent ?? member.result);
}

/** An index whose last results were on an earlier page answered whole as well. */
export const memberAnswered = (member: Fields): boolean => (member.outcome === 'complete' || member.outcome === 'exhausted') && member.is_error !== true;

/** The result limit and the size limit end a list. The index itself was searched whole. */
const LIST_LIMITS = ['count_limit', 'byte_limit'];

/**
 * Why the list of one index ends before its last match. AIRK also marks a passage search as truncated when it shortened an
 * excerpt, or ranked more candidates than it lists. Neither leaves a match out of a list that still had room.
 */
export function listLimit(member: Fields, packet: Fields): 'count_limit' | 'byte_limit' | undefined {
  if (packet.truncated !== true) return undefined;
  const { limit, max_bytes: size } = fields(member.allocation), { hits } = packet;
  const rows = [hits, packet.facts, packet.items, packet.results, packet.symbols, packet.paths].find(Array.isArray) ?? [];
  if (positive(limit) && rows.length >= limit) return 'count_limit';
  if (!Array.isArray(hits)) return 'byte_limit';
  // The size limit can end inside a character.
  return positive(size) && hits.reduce((sum, hit) => sum + utf8(string(fields(hit).text)), 0) > size - 4 ? 'byte_limit' : undefined;
}

/** Why one index was searched only in part, as AIRK gives it. */
export function packetReasons(member: Fields, packet: Fields): string[] {
  const { incomplete, incomplete_reason: reason } = fields(packet.execution), stop = packet.stop ?? member.stop ?? member.cutoff;
  const found = fields(packet.discovery_readiness).state;
  return [
    ...(stop && stop !== 'continuation_exhausted' ? [coverageReason(stop) ? string(fields(stop).reason ?? stop) : 'stop reason unavailable'] : []),
    string(fields(packet.coverage ?? member.coverage).reason),
    incomplete !== true ? '' : reason === 'semantic_coverage_incomplete' && fields(packet.semantic_readiness).state === 'failed' ? 'semantic_failed' : string(reason),
    Array.isArray(packet.hits) && typeof found === 'string' && found !== 'ready' ? 'discovery_incomplete' : '',
  ].filter(Boolean);
}

type MemberSummaryOptions = {
  state: AgentCoverage;
  reasons?: readonly unknown[];
  more?: boolean;
  resultNoun?: 'passages' | 'document results';
  returned?: number;
  total?: number;
};

/** A list that ends early is not a part of an index that was left out. `pageLimits` says that. */
export function searchMemberCoverage(member: Fields, packet: Fields, fallback: AgentCoverage): AgentCoverage {
  if (fallback === 'unavailable' || fallback === 'unqueried') return fallback;
  const coverage = fields(packet.coverage ?? member.coverage);
  return coverage.complete === false || ['partial', 'bounded'].includes(string(coverage.state ?? coverage.coverage ?? packet.coverage))
    || packet.partial === true || packetReasons(member, packet).length > 0 || fallback === 'partial' ? 'partial' : fallback;
}

/** What one index says about a Code search, without the limits of the list. */
export function codeMemberCoverage(native: Fields, coverage: AgentCoverage, reasons: readonly string[], notice?: string): { state: AgentCoverage; reasons: string[] } {
  const own = reasons.filter(reason => !LIST_LIMITS.includes(reason));
  const state = searchMemberCoverage(native, searchMemberPacket(native),
    notice && coverage === 'complete' ? 'unavailable' : coverage === 'partial' && reasons.length && !own.length ? 'complete' : coverage);
  return { state, reasons: union([...(notice ? [notice] : []), ...own], state === 'partial' ? packetReasons(native, searchMemberPacket(native)) : []) };
}

/** What the pages read so far say about one folder. */
export type MemberFacts = {
  folder: string;
  version?: string;
  missingVersion: string;
  freshness: typeof FRESHNESS[number];
  state: AgentCoverage;
  causes: readonly string[];
  notes: readonly string[];
  /** Why results were left out that no later page holds. */
  cut?: string;
  more: boolean;
  noun: 'passages' | 'document results';
  returned?: number;
  total?: number;
  verification: typeof VERIFICATION[number];
  assessments: readonly { key: string; text: string }[];
  warnings: readonly string[];
};

const OMITTED = 'Some results omitted', MORE_DOCUMENTS = 'more document results';
// Each list starts with the word that counts when two pages differ.
const FRESHNESS = ['May be out of date', 'Couldn’t confirm whether the index is up to date', 'Up to date'] as const;
const VERIFICATION = ['unavailable', 'incomplete', 'not_checked', 'verified'] as const;
const weaker = <T>(order: readonly T[], left: T, right: T): T => order.find(value => value === left || value === right)!;
const union = <T>(left: readonly T[], right: readonly T[]): T[] => [...new Set([...left, ...right])];

function memberFacts(folder: string, member: Fields, packet: Fields, publicationRow: Fields | undefined,
  { state, reasons = [], more = false, resultNoun = 'passages', returned, total }: MemberSummaryOptions): MemberFacts {
  // A combined member may carry only a publication reference. The already
  // matched vector entry names the actual immutable revision for this folder.
  const publication = fields(publicationRow?.publication ?? packet.publication ?? member.publication);
  const version = publication.generation;
  const indexed = Number.isSafeInteger(version) && Number(version) >= 0
    ? 'Indexed version ' + version : indexedVersion(string(publication.token));
  const freshness = fields(packet.freshness ?? member.freshness);
  const causes = union([...packetReasons(member, packet), ...reasons].map(coverageReason).filter(Boolean), []);

  const completeness = packet.completeness ?? member.completeness;
  const completenessNotes: Record<string, string> = {
    complete: 'Returned results complete', partial: OMITTED, bounded: OMITTED,
    unavailable: 'Result completeness unavailable', truncated: OMITTED,
  };
  const notes = (Array.isArray(completeness) ? completeness : completeness == null ? [] : [completeness]).map(value => {
    const key = string(fields(value).state ?? fields(value).status ?? value);
    return Object.hasOwn(completenessNotes, key) ? completenessNotes[key]
      : memberMessage(fields(value).message ?? value) || 'Result completeness unavailable';
  });
  const warnings = [packet.warnings, member.warnings].flatMap(value => Array.isArray(value) ? value : value == null ? [] : [value]);

  const receipt = packet.source_verification ?? member.source_verification;
  const assessment = packet.assessment ?? member.assessment;
  const assessmentLabel: Record<string, string> = {
    partial: 'Assessment incomplete', unavailable: 'Assessment unavailable', unverified: 'Assessment unverified',
  };
  const key = string(fields(assessment).state ?? fields(assessment).status ?? assessment);
  const text = memberMessage(fields(assessment).message ?? assessment)
    || (Object.hasOwn(assessmentLabel, key) ? assessmentLabel[key] : '');
  return {
    folder, state, causes, more, noun: resultNoun, returned, total,
    ...(indexed !== 'Indexed copy' && { version: indexed }),
    missingVersion: publicationRow?.state === 'unpublished' ? 'No indexed version available' : 'Indexed version unavailable',
    freshness: freshness.live_source_verified === true ? 'Up to date'
      : ['pending', 'running', 'paused', 'blocked', 'failed'].includes(string(freshness.state)) ? 'May be out of date'
        : 'Couldn’t confirm whether the index is up to date',
    // While another page is available, what this one leaves out is on that page.
    notes: more ? notes.filter(note => note !== OMITTED) : notes,
    cut: more ? undefined : listLimit(member, packet),
    verification: receipt == null ? 'not_checked' : savedSourceObservation(receipt).state,
    assessments: text ? [{ key, text }] : [],
    warnings: union(warnings.map(value => memberMessage(fields(value).message ?? value)
      || 'The service reported a warning for this folder.'), []),
  };
}

/** One wrapping line, in the order of the native evidence: publication, freshness, coverage, completeness, verification and warnings. */
function memberLine(facts: MemberFacts): string {
  const { state, returned, total, noun, warnings } = facts;
  const reason = union(facts.causes, []).join(', ');
  const status = searchFolderStatus(state) + (state !== 'complete' && reason ? ' (' + reason + ')' : '');
  const count = positive(total) && typeof returned === 'number' && Number.isSafeInteger(returned) && returned >= 0 && returned < total
    ? 'Showing ' + returned + ' of ' + total + ' ' + noun : '';
  const page = [count, facts.more ? 'More ' + noun + ' available' : ''].filter(Boolean).join(' · ');
  const omittedWarning = warnings.some(message => /\b(?:(?:omit|exclud|limit|miss)\w*|cut off|left out|outside (?:this|the) page)\b/i.test(message));
  const unexplained = !page && !omittedWarning;
  const completeness = [...facts.notes.filter(note => note !== OMITTED || unexplained), ...(facts.cut && unexplained ? [OMITTED + ' (' + coverageReason(facts.cut) + ')'] : [])];
  const verification = {
    verified: 'Returned text matches the source', incomplete: 'Text verification incomplete',
    unavailable: 'Text verification unavailable', not_checked: 'Text not checked',
  }[facts.verification];
  const assessments = facts.assessments.filter(row => row.key !== 'unverified' || facts.verification === 'verified').map(row => row.text);
  const warning = warnings.length
    ? [warnings.length + (warnings.length === 1 ? ' warning' : ' warnings'), ...warnings].join(' · ') : '';
  return union([facts.folder, facts.version ?? facts.missingVersion, facts.freshness, status, page, ...completeness, verification,
    ...assessments, warning].filter(Boolean), []).join(' · ');
}

export function searchMemberSummary(folder: string, member: Fields, packet: Fields, publicationRow: Fields | undefined,
  options: MemberSummaryOptions): string {
  return memberLine(memberFacts(folder, member, packet, publicationRow, options));
}

const summarized = (...input: Parameters<typeof memberFacts>): Pick<SearchCoverage, 'facts' | 'summary'> => {
  const facts = memberFacts(...input);
  return { facts, summary: memberLine(facts) };
};

/** Adds the next page of the same search to what is known of one folder. Only the last page says whether more follows. */
export function joinSearchCoverage(row: SearchCoverage, next: SearchCoverage): SearchCoverage {
  const searched = (state: AgentCoverage) => state === 'complete' || state === 'partial';
  const state = row.state === next.state ? row.state : searched(row.state) || searched(next.state) ? 'partial' : row.state;
  const joined = { ...row, state, reasons: union(row.reasons.filter(reason => reason !== MORE_DOCUMENTS), next.reasons) };
  const left = row.facts, right = next.facts;
  if (!left || !right) return { ...joined, facts: left ?? right, summary: row.summary ?? next.summary };
  const facts: MemberFacts = {
    folder: left.folder, noun: left.noun, state,
    version: left.version ?? right.version, missingVersion: left.missingVersion,
    freshness: weaker(FRESHNESS, left.freshness, right.freshness),
    causes: union(left.causes.filter(cause => cause !== MORE_DOCUMENTS), right.causes),
    notes: union(left.notes, right.notes),
    cut: left.cut ?? right.cut,
    more: right.more,
    returned: left.returned === undefined || right.returned === undefined ? undefined : left.returned + right.returned,
    total: right.total ?? left.total,
    verification: weaker(VERIFICATION, left.verification, right.verification),
    assessments: [...left.assessments, ...right.assessments.filter(row => !left.assessments.some(known => known.text === row.text))],
    warnings: union(left.warnings, right.warnings),
  };
  return { ...joined, facts, summary: memberLine(facts) };
}

/** The cursor of one native reply. Two different ones are no cursor. */
function pageCursor(raw: Fields): string | undefined {
  const root = raw.cursor, page = fields(raw.page).cursor, cursor = root ?? page;
  return !(root != null && page != null) && typeof cursor === 'string' && cursor.length > 0
    && new TextEncoder().encode(cursor).length <= 32768 ? cursor : undefined;
}

/** Whether a list goes on: with a cursor the next page can be read, and without one `cut` gives each reason that it ends early. */
export function pageLimits(raw: Fields): { cursor?: string; rest?: 'more' | 'cut'; cut?: string[] } {
  const cursor = pageCursor(raw);
  if (cursor) return { cursor, rest: 'more' };
  const members = array(raw.members).map(fields), code = array(fields(raw.agent_evidence).members).map(fields);
  const lost = string(raw.continuation_unavailable), next = (row: Fields) => row.cursor != null || fields(row.page).cursor != null;
  const cut = union([
    ...(members.length ? members : [{ outcome: 'complete', result: raw }]).filter(memberAnswered).flatMap((member, at) => {
      const packet = searchMemberPacket(member);
      return [listLimit(member, packet) ?? '', ...array(code[at]?.reasons).filter(reason => LIST_LIMITS.includes(reason as string)) as string[],
        next(member) || next(packet) ? lost || 'combined_cursor_unavailable' : ''];
    }), lost === 'combined_cursor_unavailable' ? lost : ''].filter(Boolean), []);
  return cut.length ? { rest: 'cut', cut } : {};
}

/**
 * One read looks at a limited number of files, so a page can be empty while later ones are not. A search reads on
 * through this many empty pages before it stops and leaves it to the person.
 */
export const EMPTY_PAGES = 16;

/** The line for a list that ends early. */
export const cutLine = (reasons: readonly string[]): string =>
  'Results were cut short' + (reasons.length ? ': ' + union(reasons.map(coverageReason), []).join(', ') : '') + '; narrow the search.';

/** Adds the coverage of the next page of the same search. */
export function mergeCoverage(previous: readonly SearchCoverage[], page: readonly SearchCoverage[]): SearchCoverage[] {
  const byIndex = new Map(page.map(row => [row.indexId, row]));
  const merged = previous.map(row => {
    const next = byIndex.get(row.indexId);
    byIndex.delete(row.indexId);
    return next ? joinSearchCoverage(row, next) : row;
  });
  return [...merged, ...byIndex.values()];
}

/** Disclose what the native member read established about the publication. */
export function publicationNotice(member: Fields, indexId?: string): string | undefined {
  if (indexId !== undefined && member.index_id !== indexId) return 'could not verify';
  if (member.state === 'unpublished' && member.publication == null) return 'unpublished';
  if ((member.state === 'published' || member.state === undefined) && member.publication) return undefined;
  return 'could not verify';
}

function indexedRevision(body: Fields, ref: unknown, position: number, index: SearchIndex): string | undefined {
  if (fields(ref).member !== position) return undefined;
  const entry = fields(array(fields(body.publication_vector).members)[position]);
  const { token, collection, generation, incarnation, revision } = fields(entry.publication);
  const match = revisionToken.exec(string(token));
  if ((entry.state !== undefined && entry.state !== 'published') || entry.index_id !== index.id || collection !== index.collection || !match || incarnation !== match[1]
      || revision !== match[3] || !Number.isSafeInteger(generation) || String(generation) !== match[2]) return undefined;
  return match[0];
}

function authorizedPath(value: unknown, index: SearchIndex, candidate: unknown) {
  const origin = fields(value) as Partial<RankedOrigin>;
  const rootId = string(origin.source_root_id), relative = relativePath(origin.source_relative_path);
  const root = index.roots.get(rootId), path = relativePath(candidate), projects = origin.project_ids;
  if (origin.index_id !== index.id || !id('src', rootId) || !root || !relative || !path
      || !Array.isArray(projects) || (index.open ? projects.length !== 0 : !projects.length)
      || new Set(projects).size !== projects.length) return undefined;
  const validPath = root.primary ? path === relative
    && ![...index.roots.values()].some(other => other.aliases.some(alias => path.startsWith('@' + alias + '/')))
    : root.aliases.some(alias => path === '@' + alias + '/' + relative);
  if (!validPath || (!root.path.startsWith('/') && !relative.split('/').every(windowsSegment))) return undefined;
  if (!projects.every(project => index.projects.get(project)?.some(atom => atom.root === rootId
      && (atom.path === relative || (atom.kind === 'subtree' && (!atom.path || relative.startsWith(atom.path + '/'))))))) return undefined;
  return { rootId, relative, path, projects };
}

function pointerTarget(body: Fields, pointer: string): unknown {
  // Only the fixed native pointer shapes below are passed here.
  return pointer.slice(1).split('/').reduce<unknown>((current, segment) => Array.isArray(current)
    ? current[Number(segment)] : fields(current)[segment], body);
}

// Find returns a result object, a first-use path with a line, or a test path.
// Resolve only the emitted pointer into this member's own result.
export function nativeCodeLocation(body: Fields, position: number, pointer: string, lines: LineRange) {
  const match = new RegExp('^/members/' + position + '/result(?:/structuredContent)?/results/(?:0|[1-9][0-9]*)(?:/(first_uses|tests)/(?:0|[1-9][0-9]*))?$').exec(pointer);
  if (!match) return undefined;
  const target = pointerTarget(body, pointer), row = fields(target);
  const supporting = match[1];
  if (supporting === 'first_uses') {
    const use = /^(.*):([1-9][0-9]*)$/.exec(string(target));
    if (!use || Number(use[2]) !== lines.start || lines.start !== lines.end) return undefined;
    return { row, path: use[1], role: 'First use' };
  }
  if (supporting === 'tests') return { row, path: string(target), role: 'Covering test' };
  return { row, path: string(row.path), role: string(row.role) || 'Code' };
}

function lineLabel(lines: LineRange): string {
  return lines.start === lines.end ? 'Line ' + lines.start : 'Lines ' + lines.start + '–' + lines.end;
}

export function sourceLabel(native: Fields, lines: LineRange): string {
  const loc = fields(fields(native.citation).location);
  const worksheet = fields(loc.WorksheetRow);
  if (typeof worksheet.sheet === 'string' && worksheet.sheet && !control.test(worksheet.sheet) && positive(worksheet.row)) {
    const table = fields(fields(native.document).table), cells = array(table.cells);
    const cell = fields(cells[0]);
    const address = /^([A-Z]{1,3})([1-9][0-9]{0,6})$/.exec(string(cell.address));
    return native.kind === 'table_cell' && table.sheet === worksheet.sheet && table.row === worksheet.row
      && cells.length === 1 && address && Number(address[2]) === worksheet.row
      ? worksheet.sheet + '!' + address[0]
      : worksheet.sheet + ' · row ' + worksheet.row;
  }
  for (const kind of ['Page', 'Slide', 'Block']) {
    const number = fields(loc[kind]).number;
    if (positive(number)) return kind + ' ' + number;
  }
  const row = fields(loc.TableRow);
  if (positive(row.table) && positive(row.row)) return 'Table ' + row.table + ' · row ' + row.row;
  return lineLabel(lines);
}

const citationKey = (citation: Omit<SearchCitation, 'key'>): SearchCitation => ({
  ...citation,
  key: JSON.stringify([citation.indexId, citation.rootId, citation.relative, citation.revision,
    citation.range.start, citation.range.end, citation.label]),
});

export function projectCode(body: Fields, indexes: readonly SearchIndex[]): SearchProjection {
  const evidence = fields(body.agent_evidence) as Partial<AgentEvidence>;
  if (evidence.schema !== 'airk.combined.agent-evidence/1' || evidence.operation !== 'find_code'
      || !Array.isArray(evidence.members)) throw Error('The service returned no versioned code coverage.');
  const citations: SearchCitation[] = [], coverage: SearchCoverage[] = [];
  const byId = new Map(indexes.map(index => [index.id, index]));
  const members = array(body.members);
  if (evidence.members.length !== indexes.length || evidence.members.length !== members.length) {
    throw Error('AIRK answered for other folders than the ones you searched. Search again.');
  }
  let partial = body.partial === true || body.truncated === true || evidence.continuation?.state !== 'complete';
  for (const [position, member] of evidence.members.entries()) {
    const index = byId.get(member?.index_id);
    if (!index || fields(members[position]).index_id !== index.id || coverage.some(row => row.indexId === index.id)
        || !['complete', 'partial', 'unavailable', 'unqueried'].includes(member.coverage)
        || !Array.isArray(member.locations) || !Array.isArray(member.reasons)) throw Error('The service returned invalid code coverage.');
    let invalid = false;
    const nativeMember = fields(members[position]);
    for (const item of member.locations) {
      const location = fields(item), pointer = string(location.result_pointer);
      const origin = fields(location.origin);
      const revision = indexedRevision(body, origin.publication_ref, position, index);
      const lines = range(location.indexed_range), liveRange = range(location.live_range);
      const sourceState = location.source_state as AgentLocation['source_state'];
      const native = lines && nativeCodeLocation(body, position, pointer, lines);
      const path = native && authorizedPath(origin, index, native.path);
      if (!path || !revision || !lines || nativeMember.outcome !== 'complete' || nativeMember.is_error === true
          || !array(member.admitted_source_root_ids).includes(path.rootId)
          || !['current', 'moved', 'unchecked', 'indexed_only'].includes(sourceState)
          || (sourceState === 'current' && (liveRange?.start !== lines.start || liveRange.end !== lines.end))
          || (sourceState === 'moved' && !liveRange)
          || (['unchecked', 'indexed_only'].includes(sourceState) && location.live_range != null)) {
        invalid = true;
        continue;
      }
      const row = native.row;
      citations.push(citationKey({ ...path, resultPointer: pointer, indexId: index.id, indexName: index.name, revision, range: lines, liveRange,
        title: string(row.name) || path.relative.split('/').at(-1)!, label: lineLabel(lines),
        kind: native.role,
        sourceState, text: string(row.why) || string(row.signature) || undefined, excerpt: string(row.signature) || undefined }));
    }
    const publication = fields(array(fields(body.publication_vector).members)[position]);
    const notice = publicationNotice(publication, index.id);
    const packet = searchMemberPacket(nativeMember);
    const read = codeMemberCoverage(nativeMember, member.coverage, codeCoverageReasons(nativeMember, member.reasons.filter(reason => typeof reason === 'string')), notice);
    const state = invalid && read.state === 'complete' ? 'partial' : read.state;
    const reasons = [...read.reasons, ...(invalid ? ['unverified citation'] : [])];
    coverage.push({ indexId: index.id, name: index.name, kind: 'Code', state, reasons,
      ...summarized(index.name, nativeMember, packet, publication.index_id === index.id ? publication : undefined, { state, reasons }) });
    partial ||= invalid || state !== 'complete';
  }
  return { citations, coverage, partial };
}

export function projectDocuments(body: Fields, indexes: readonly SearchIndex[]): SearchProjection {
  const citations: SearchCitation[] = [];
  const members = array(body.members), ranking = array(body.ranking);
  const coverage: SearchCoverage[] = [];
  if (members.length !== indexes.length) throw Error('AIRK answered for other folders than the ones you searched. Search again.');
  for (const [position, value] of members.entries()) {
    const member = fields(value), index = indexes.find(item => item.id === member.index_id);
    if (!index || coverage.some(row => row.indexId === index.id)) {
      throw Error('AIRK answered for other folders than the ones you searched. Search again.');
    }
    const visible = ranking.map(fields).filter(row => row.index_id === index.id);
    const nativeBody = fields(fields(member.result).structuredContent ?? member.result);
    let invalid = false;
    for (const row of visible) {
      const pointer = string(row.result_pointer);
      const valid = new RegExp('^/members/' + position + '/result(?:/structuredContent)?/(?:facts|items)/(?:0|[1-9][0-9]*)$').test(pointer);
      const fact = fields(valid ? pointerTarget(body, pointer) : undefined), native = fields(fact.citation);
      const origin = fields(row.origin), path = authorizedPath(origin, index, native.path);
      const revision = indexedRevision(body, origin.publication_ref, position, index);
      const lines = range({ start: native.start_line, end: native.end_line });
      const hash = /^[a-f0-9]{64}$/.test(string(native.content_hash)) ? String(native.content_hash) : undefined;
      if (!path || !revision || !lines || !hash || !memberAnswered(member)) {
        invalid = true;
        continue;
      }
      const sheet = string(fields(fields(native.location).WorksheetRow).sheet);
      const sheetName = sheet && !control.test(sheet) ? sheet : undefined;
      const heading = string(array(fields(fact.document).heading_path ?? fact.heading_path).at(-1));
      // A document parser can label every paragraph "section". Only structural metadata supplies a heading.
      const namedFact = fact.kind === 'heading' || fact.kind === 'definition'
        || !!(fields(fact.code).symbol_id || fact.symbol_id);
      const outlineName = sheetName || (namedFact && string(fact.name)) || heading || undefined;
      const title = sheetName || string(fact.name) || heading;
      citations.push(citationKey({ ...path, indexId: index.id, indexName: index.name, revision, range: lines,
        outlineName, title: title || path.relative.split('/').at(-1)!, label: sourceLabel(fact, lines), kind: string(fact.kind) || 'Document',
        sourceState: 'document', hash, text: array(fields(fields(fact.document).table).cells).map(cell=>string(fields(cell).value)).filter(Boolean).join(' · ') || string(fact.name) }));
    }
    const error = nativeReadRefusal(nativeBody.error) ?? (memberMessage(fields(nativeBody.error).message) || string(fields(nativeBody.error).code));
    const more = typeof nativeBody.cursor === 'string';
    const publication = fields(array(fields(body.publication_vector).members)[position]);
    const notice = publicationNotice(publication, index.id);
    const incomplete = invalid || (!more && visible.length < array(nativeBody.facts ?? nativeBody.items).length);
    const state = searchMemberCoverage(member, nativeBody, member.outcome === 'unqueried' ? 'unqueried'
      : !memberAnswered(member) || notice ? 'unavailable' : incomplete ? 'partial' : 'complete');
    const reasons = [notice ?? '', error, ...packetReasons(member, nativeBody), more ? MORE_DOCUMENTS : '',
      invalid ? 'unverified citation' : incomplete ? 'some results could not be listed' : ''].filter(Boolean);
    coverage.push({ indexId: index.id, name: index.name, kind: 'Documents', state, reasons,
      ...summarized(index.name, member, nativeBody, publication.index_id === index.id ? publication : undefined, { state, reasons, more, resultNoun: 'document results' }) });
  }
  return { citations, coverage, partial: body.partial === true || pageLimits(body).rest !== undefined || coverage.some(row => row.state !== 'complete') };
}

/** Preserve the native global passage order, checking every displayed origin
 * against the roots and memberships resolved for this project. */
export function projectPassages(body: Fields, indexes: readonly SearchIndex[], query = ''): SearchProjection {
  const members = array(body.members).map(fields), ranking = array(body.ranking).map(fields);
  if (members.length !== indexes.length || !Array.isArray(body.ranking) || ranking.length > 100
      || new Set(members.map(row => row.index_id)).size !== members.length) throw Error('AIRK answered for other folders than the ones you searched. Search again.');
  const coverage = members.map(member => {
    const id = string(member.index_id), index = indexes.find(index => index.id === id);
    if (!index) throw Error('The passage result named a different index.');
    const nativeError = memberSearchError(member);
    const error = nativeReadRefusal(nativeError) ?? (memberMessage(nativeError.message) || string(nativeError.code));
    const observed = array(fields(body.publication_vector).members).map(fields).find(row => row.index_id === id);
    const notice = publicationNotice(observed ?? {});
    const packet = searchMemberPacket(member);
    const more = memberAnswered(member) && !notice && (
      !!string(packet.cursor) || members.length === 1 && !!string(body.cursor ?? fields(body.page).cursor)
    );
    const state = searchMemberCoverage(member, packet, member.outcome === 'unqueried' ? 'unqueried'
      : !memberAnswered(member) || notice ? 'unavailable' : 'complete');
    const reasons = [notice ?? '', error, ...packetReasons(member, packet)].filter(Boolean);
    return { indexId: id, name: index.name, kind: 'Scope' as const, state, reasons,
      ...summarized(index.name, member, packet, observed, { state, reasons, more,
        returned: ranking.filter(row => row.index_id === id).length, total: positive(packet.total) ? packet.total : undefined }) };
  });
  const citations = ranking.map((row, order) => {
    const index = indexes.find(index => index.id === row.index_id);
    const position = members.findIndex(member => member.index_id === row.index_id);
    const pointer = string(row.result_pointer);
    const valid = new RegExp('^/members/' + position + '/result(?:/structuredContent)?/hits/(?:0|[1-9][0-9]*)$').test(pointer);
    const member = members[position];
    if (!index || !valid || !member || member.outcome !== 'complete' || member.is_error === true) {
      throw Error('A passage does not belong to a readable selected index.');
    }
    const hit = fields(pointerTarget(body, pointer)), citation = fields(hit.citation), origin = fields(row.origin);
    const path = authorizedPath(origin, index, citation.path), revision = indexedRevision(body, origin.publication_ref, position, index);
    const lines = range({ start: citation.start_line, end: citation.end_line });
    const hash = string(citation.content_hash);
    if (!path || !revision || !lines || !/^[a-f0-9]{64}$/.test(hash) || typeof hit.text !== 'string') {
      throw Error('A passage does not match the granted root, indexed revision or locator.');
    }
    const textLines = hit.text.split(/\r?\n/);
    const terms = query.toLowerCase().match(/[\p{L}\p{N}_]+/gu) ?? [];
    const literal = textLines.findIndex(line=>terms.length > 0 && terms.every(term=>line.toLowerCase().includes(term)));
    const sheet = string(fields(fields(citation.location).WorksheetRow).sheet);
    const card = citationKey({ ...path, indexId: index.id, indexName: index.name, revision, range: lines,
      outlineName: sheet || undefined, title: sheet || path.relative.split('/').at(-1)!, label: sourceLabel(hit, lines), kind: 'Passage', sourceState: 'document', text: hit.text, passage: { collection: index.collection }, hash,
      excerpt: literal >= 0 ? textLines[literal] : undefined,
      excerptLine: literal >= 0 && textLines.length === lines.end-lines.start+1 ? lines.start+literal : undefined, });
    return { ...card, key: card.key + ':' + String(order + 1) };
  });
  return { citations, coverage, partial: body.partial === true || pageLimits(body).rest !== undefined || coverage.some(row => row.state !== 'complete') };
}

export type OutlineHeading = { title: string; file: string; location: string; index: string };

export function outlineHeadings(facts: Iterable<readonly SearchCitation[]>): OutlineHeading[] {
  const unique = new Map<string, OutlineHeading>();
  for (const rows of facts) for (const fact of rows) {
    if (fact.outlineName && (fact.kind === 'heading' || fact.kind === 'section')) {
      unique.set(fact.key, { title: fact.outlineName, file: fact.relative, location: fact.label, index: fact.indexName });
    }
  }
  return [...unique.values()];
}

/** Optional native names must describe the same publication and source span. */
export function passageTitle(hit: SearchCitation, facts: readonly SearchCitation[]): string {
  const line = hit.excerptLine ?? hit.range.start;
  const matching = facts.filter(fact=>fact.indexId===hit.indexId && fact.rootId===hit.rootId && fact.relative===hit.relative
    && fact.revision===hit.revision && fact.hash===hit.hash && fact.range.start<=line);
  const enclosing = matching.filter(fact=>fact.outlineName && fact.range.end>=line)
    .sort((a,b)=>(a.range.end-a.range.start)-(b.range.end-b.range.start));
  const heading = matching.filter(fact=>fact.outlineName && (fact.kind==='heading' || fact.kind==='section')).sort((a,b)=>b.range.start-a.range.start)[0];
  const block = /^(?:Block|Page|Slide) [1-9][0-9]*$/.test(hit.label) ? hit.label : undefined;
  return enclosing[0]?.outlineName || heading?.outlineName || hit.outlineName || block || hit.relative.split('/').at(-1)!;
}

type OutlineProgress<Receipt> = {
  titles: string[];
  outlineEntries: OutlineHeading[];
  outlineNotes: string[];
  titleReads: Receipt[];
};

const MAX_OUTLINE_SOURCES = 32;
const OUTLINE_CONCURRENCY = 4;

const outlineSource = (hit: SearchCitation) =>
  JSON.stringify([hit.indexId, hit.rootId, hit.relative, hit.revision, [...hit.projects].sort()]);

/** Enrich already published passages. Only active searches may start reads or publish updates. */
export async function enrichPassageOutlines<Receipt>(
  passages: readonly SearchCitation[],
  read: (hit: SearchCitation, retain: (receipt: Receipt) => void) => Promise<Pick<SearchProjection, 'citations' | 'partial'>>,
  current: () => boolean,
  publish: (progress: OutlineProgress<Receipt>) => void,
): Promise<void> {
  const sources = new Map<string, SearchCitation>();
  for (const hit of passages) {
    const key = outlineSource(hit);
    if (!sources.has(key)) sources.set(key, hit);
  }
  const jobs = [...sources].slice(0, MAX_OUTLINE_SOURCES).map(([key, hit]) => ({
    key, hit, last: Math.max(...passages.filter(row => outlineSource(row) === key).map(row => row.range.end)), facts: [] as SearchCitation[], note: undefined as string | undefined, receipts: [] as Receipt[],
  }));
  const factsBySource = new Map(jobs.map(job => [job.key, job]));
  const passageSources = passages.map(hit => factsBySource.get(outlineSource(hit)));
  let next = 0;
  async function worker() {
    while (next < jobs.length && current()) {
      const job = jobs[next++];
      try {
        const result = await read(job.hit, receipt => job.receipts.push(receipt));
        job.facts = result.citations;
        // A long outline that goes past the last of these passages has every title that they need.
        const reached = result.citations.reduce((line, fact) => Math.max(line, fact.range.start), 0);
        if (result.partial && reached < job.last) job.note = 'Partial source outline · ' + job.hit.relative;
      } catch {
        job.note = 'Source outline unavailable · ' + job.hit.relative;
      }
      if (!current()) return;
      const outlineNotes = jobs.flatMap(row => row.note ? [row.note] : []);
      if (sources.size > jobs.length) outlineNotes.push('Some sources were left with their original passage titles.');
      publish({
        titles: passages.map((hit, i) => passageTitle(hit, passageSources[i]?.facts ?? [])),
        outlineEntries: outlineHeadings(jobs.map(row => row.facts)),
        outlineNotes,
        titleReads: jobs.flatMap(row => row.receipts),
      });
    }
  }
  await Promise.all(Array.from({ length: Math.min(OUTLINE_CONCURRENCY, jobs.length) }, worker));
}

/** Only text for the exact indexed publication, path and lines reaches the viewer. */
export function citedText(body: Fields, citation: Pick<SearchCitation,'indexId'|'path'|'revision'|'range'|'hash'>): { text: string; truncated: boolean } | undefined {
  const member = fields(array(body.members)[0]);
  if (member.index_id !== citation.indexId || member.outcome !== 'complete' || member.is_error === true) return undefined;
  const packet = fields(fields(member.result).structuredContent ?? member.result);
  const publication = fields(array(fields(body.publication_vector).members)[0]);
  const read = fields(packet.read);
  if (publicationNotice(publication) || publication.index_id !== citation.indexId || fields(publication.publication).token !== citation.revision
      || read.status !== 'content' || read.requested_path !== citation.path || read.resolved_path !== citation.path) return undefined;
  const hits = array(packet.hits).map(fields);
  const matching = hits.filter(hit => {
    const observed = fields(hit.citation);
    return observed.path === citation.path && observed.start_line === citation.range.start
      && positive(observed.end_line) && observed.end_line >= observed.start_line && observed.end_line <= citation.range.end
      && (!citation.hash || observed.content_hash === citation.hash) && typeof hit.text === 'string';
  });
  if (!matching.length || matching.length !== hits.length) return undefined;
  return { text: matching.map(hit => string(hit.text)).join('\n'),
    truncated: body.partial === true || body.truncated === true || packet.truncated === true
      || matching.some(hit => hit.truncated === true) || fields(matching.at(-1)?.citation).end_line !== citation.range.end };
}

/** The origin of the text that a search returned with a result. The index may have a newer version by now. */
export function passageOrigin(citation: SearchCitation): QualifiedOrigin | undefined {
  const version = revisionToken.exec(citation.revision), collection = citation.passage?.collection;
  return version && collection && citation.text !== undefined ? {
    index_id: citation.indexId, source_root_id: citation.rootId, source_relative_path: citation.relative, project_ids: [...citation.projects],
    publication: { collection, token: citation.revision, incarnation: version[1], generation: Number(version[2]), revision: version[3] },
  } : undefined;
}

/** The version and the content that a read without a version answered from. */
export function currentVersion(body: Fields, indexId: string): { revision: string; hash: string } | undefined {
  const entry = fields(array(fields(body.publication_vector).members)[0]), member = fields(array(body.members)[0]);
  const revision = string(fields(entry.publication).token), hits = array(searchMemberPacket(member).hits).map(fields);
  const hash = string(fields(hits[0]?.citation).content_hash);
  return !publicationNotice(entry, indexId) && member.index_id === indexId && member.outcome === 'complete' && member.is_error !== true
    && revisionToken.test(revision) && /^[a-f0-9]{64}$/.test(hash) ? { revision, hash } : undefined;
}

/** A result keeps the text that its search returned, also after the index has a newer version. */
export const PASSAGE_OUT_OF_DATE = 'May be out of date. This is the text that the search found, and the index has a newer version since.';
export const PASSAGE_UNCONFIRMED = 'May be out of date. This is the text that the search found, and AIRK could not check it against the index.';
/** A result without text of its own, after the index has a newer version. */
export const VERSION_SUPERSEDED = 'The index has a newer version, and the version of this result can no longer be read.';
export const OPEN_CURRENT_VERSION = 'Open the current version';
export const currentVersionNote = (revision: string): string => 'This is the current text of these lines, from ' + indexedVersion(revision).toLowerCase() + '. The result named an older version.';

export const SEARCH_KINDS = [
  { id: 'passages', label: 'Passages', description: 'Passages find code and text by words or meaning.' },
  { id: 'code', label: 'Code', description: 'Code finds a function, type or other name in source code.' },
  { id: 'documents', label: 'Document facts by name', description: 'Document facts find a named heading, table or definition in a document.' },
] as const;
export type SearchKind = (typeof SEARCH_KINDS)[number]['id'];

/** One status line above Search results: match count, continuation state and index coverage. */
export function searchStatusLine(facts: {
  matches: number;
  searched: number;
  indexes: number;
  busy?: boolean;
  rest?: 'more' | 'cut';
}): string {
  const noun = (count: number, one: string, many: string) =>
    count.toLocaleString('en-US') + ' ' + (count === 1 ? one : many);
  if (facts.busy) return 'Searching ' + noun(facts.indexes, 'index', 'indexes') + '…';
  const scope = facts.searched.toLocaleString('en-US') + ' of ' + noun(facts.indexes, 'index', 'indexes') + ' searched';
  if (!facts.matches) return (facts.rest === 'more' ? 'No matches yet · more to read · '
    : facts.rest === 'cut' ? 'No matches · cut short · ' : 'No matches · ') + scope;
  const found = noun(facts.matches, 'match', 'matches');
  if (facts.rest === 'more') return found + ' shown · more available · ' + scope;
  if (facts.rest === 'cut') return found + ' shown · cut short · ' + scope;
  return found + ' · ' + scope;
}

export type SearchNoteGroup = { title: string; files: string[] };

const PARTIAL_OUTLINE = 'Partial source outline · ', NO_OUTLINE = 'Source outline unavailable · ';
const outlineFiles = (notes: readonly string[], prefix: string): string[] =>
  [...new Set(notes.filter(note => note.startsWith(prefix)).map(note => note.slice(prefix.length)))];

/** Group repeated source-outline notes with each file listed once, keeping other notes intact. */
export function searchNoteGroups(notes: readonly string[]): { groups: SearchNoteGroup[]; other: string[] } {
  const groups = ([['Partial source outlines', PARTIAL_OUTLINE, ', longer than AIRK reads for titles'], ['Source outlines unavailable', NO_OUTLINE, '']] as const)
    .map(([title, prefix, effect]) => ({ title, effect, files: outlineFiles(notes, prefix) })).filter(group => group.files.length)
    .map(({ title, effect, files }) => ({ title: title + ' (' + files.length + ')' + effect, files }));
  return { groups, other: notes.filter(note => !note.startsWith(PARTIAL_OUTLINE) && !note.startsWith(NO_OUTLINE)) };
}

/** Label for the closed Details disclosure under Search results. */
export function searchDetailsLabel(facts: {
  indexes: number;
  searched: number;
  indexing: number;
  notes: readonly string[];
  unscored?: string;
}): string {
  const partial = outlineFiles(facts.notes, PARTIAL_OUTLINE).length, unavailable = outlineFiles(facts.notes, NO_OUTLINE).length;
  const missing = Math.max(0, facts.indexes - facts.searched);
  const unsearched = Math.max(0, missing - facts.indexing);
  const scoring = facts.unscored ? [facts.unscored] : [];
  if (!missing && !partial && !unavailable) return ['Details', ...scoring].join(' · ');
  const parts = ['Details'];
  if (missing) {
    parts.push(facts.searched + (facts.searched === 1 ? ' index searched' : ' indexes searched'));
    if (facts.indexing) parts.push(facts.indexing + ' still indexing');
    if (unsearched) parts.push(unsearched + ' not searched');
  } else {
    parts.push(facts.indexes + (facts.indexes === 1 ? ' index' : ' indexes'));
  }
  if (partial) parts.push(partial + (partial === 1 ? ' partial source outline' : ' partial source outlines'));
  if (unavailable) parts.push(unavailable + (unavailable === 1 ? ' source outline unavailable' : ' source outlines unavailable'));
  return [...parts, ...scoring].join(' · ');
}

/** One line naming each index that was not fully searched and the service's reason. */
export function partialCoverageLine(coverage: readonly SearchCoverage[], indexing: ReadonlySet<string>): string {
  const sentences: string[] = [];
  for (const row of coverage) {
    if (row.state === 'complete') continue;
    if (indexing.has(row.indexId)) {
      sentences.push(row.name + ' is still indexing.');
      continue;
    }
    // A folder that has its own reason is not also reported as one that the read did not reach.
    const own = row.reasons.filter(reason => reason !== 'member_not_queried');
    const reasons = [...new Set((own.length ? own : row.reasons).map(reason =>
      reason === 'unpublished' ? 'it has no published index yet' : coverageReason(reason)).filter(Boolean))].join(', ');
    const verb = row.state === 'partial' ? ' was partly searched' : ' was not searched';
    sentences.push(row.name + verb + ': ' + (reasons.replace(/\.$/, '') || 'AIRK gave no reason') + '.');
  }
  return sentences.length ? 'Partial coverage · ' + sentences.join(' ') : '';
}

export type SearchFailureView = { title: string; message: string; code?: string; command?: string };

/** Plain-language summary for a failed search, keeping the native code for Details only. */
export function searchFailure(input: { code?: string; message?: string; transport?: boolean }): SearchFailureView {
  if (input.transport) {
    return { title: 'Search failed.', message: 'AIRK could not reach its local service.', command: 'airk service start' };
  }
  // A busy service has one wording on every screen.
  const own = input.code === 'registry_busy' ? '' : memberMessage(input.message);
  const presented = own ? undefined
    : presentError(input.code ? { code: input.code } : {}, { action: 'searching this project', dispatch: 'read' });
  const message = own || (presented!.message + ' ' + presented!.nextStep);
  return { title: 'Search failed.', message, ...(input.code ? { code: input.code } : {}) };
}

export function searchBody(value: unknown): Record<string, unknown> {
  const outer = fields(value), result = outer.status === 'tool_result' ? fields(outer.result) : outer;
  if (Object.keys(fields(result.structuredContent)).length) return fields(result.structuredContent);
  const content = Array.isArray(result.content) ? result.content.map(fields) : [];
  const text = content.find(part => part.type === 'text' && typeof part.text === 'string');
  if (text) { try { return fields(JSON.parse(String(text.text))); } catch { /* Full original result is retained below. */ } }
  return result;
}
