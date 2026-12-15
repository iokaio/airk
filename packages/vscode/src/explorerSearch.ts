// SPDX-License-Identifier: Apache-2.0
import type { HitView, PassageView, SearchResultView, SearchScopeSummary, SemanticState } from './explorerContracts';
import { orderSearchHitsByRank } from './explorerContracts';
import type { SearchLocation, SearchState } from './workbench/contracts';
import type { WorkbenchSearchScoring } from './generated/i3';
import { VERIFIED_SCORING_LABEL, scoredTokens, scoringCoverageNotes } from './scoringPresentation';
export { VERIFIED_SCORING_LABEL, SCORING_RELEVANCE, scoredPassageNote, scoringStatusFacts, scoringStatusLines } from './scoringPresentation';
import { CHANGED_VERSION, explorerError } from './explorerErrors';
import { EvidenceFailure } from './explorerEvidenceCore';
import { evidenceRows } from './evidenceRows';
import { readResultBody } from './sourceVerification';
import type { OpenDefaultSelection } from './explorerContracts';

type Value = Record<string, unknown>;
const obj = (value: unknown): Value => value && typeof value === 'object' && !Array.isArray(value) ? value as Value : {};
const line = (value: unknown): number | undefined => typeof value === 'number' && Number.isSafeInteger(value) && value >= 1 ? value : undefined;

export type SearchReadScope = {
    owner: 'window' | 'admin' | 'agent';
    identity: string;
    revision: number;
    indexes: readonly string[];
    projects: readonly string[];
};

export const SEARCH_SCORING_META = 'airk.workbench.search-scoring/1';
const matchingIds = (observed: unknown, expected: readonly string[]) =>
    Array.isArray(observed) && observed.length === expected.length
    && new Set(observed).size === expected.length && observed.every(id => expected.includes(id));

/** Only project native scores attached to this exact admitted ordinary response. */
export function scoredSearch(raw: unknown, payload: Value, expected?: SearchReadScope): WorkbenchSearchScoring | undefined {
    // Nothing here compares a citation with the index, so the general sentence of this code would be wrong.
    const failed = (message: string) => new EvidenceFailure({ code: 'EVIDENCE_MISMATCH', message });
    const refusal = () => failed('The search reply does not match the folders that this window searches.');
    const unverified = () => failed('The search reply could not be verified. Search again.');
    if (!expected) {
        if (raw === undefined) return undefined;
        throw unverified();
    }
    const value = obj(raw);
    const matches = (scope: unknown) => {
        const record = obj(scope);
        return expected && record.owner === expected.owner && record.scope_identity === expected.identity
            && record.catalog_revision === expected.revision;
    };

    const combined = payload.schema === 'airk.combined-read/1';
    if (combined) {
        const selection = obj(payload.selection);
        if (!matches(selection.selection) || !matchingIds(selection.index_ids, expected.indexes)
            || !matchingIds(selection.project_ids, expected.projects)) throw refusal();
        const members = Array.isArray(payload.members) ? payload.members.map(obj) : [];
        if (!matchingIds(members.map(member => member.index_id), expected.indexes)) throw refusal();
        for (const row of combinedRows(payload) ?? []) {
            const scope = obj(row.body.scope_observation);
            const bound = Array.isArray(scope.members) && scope.members.length === 1 ? obj(scope.members[0]) : {};
            const roots = Array.isArray(bound.source_root_ids) ? bound.source_root_ids : [];
            const memberships = Array.isArray(bound.memberships) ? bound.memberships.map(obj) : [];
            const relative = row.origin.source_relative_path;
            const placed = !!relative && !/[\\:\u0000-\u001f]/.test(relative) && !relative.split('/').some(part => !part || part === '.' || part === '..');
            if (!matches(scope.selection) || bound.index_id !== row.origin.index_id || !roots.includes(row.origin.source_root_id)
                || !row.origin.project_ids.every(id => expected.projects.includes(id) && memberships.some(item => item.project_id === id))) throw refusal();
            if (!placed) throw unverified();
        }
    } else {
        const scope = obj(payload.scope_observation);
        const rows = Array.isArray(scope.members) ? scope.members.map(obj) : [];
        if (!matches(scope.selection) || expected.indexes.length !== 1 || rows.length !== 1 || rows[0].index_id !== expected.indexes[0]
            || !Array.isArray(rows[0].source_root_ids) || rows[0].source_root_ids.length === 0) throw refusal();
    }
    if (raw === undefined) return undefined;
    if (!matches(value.scope)) throw refusal();
    if (value.state === 'ordinary') {
        if (typeof value.reason !== 'string' || !/^[a-z_]{1,40}$/.test(value.reason)) throw unverified();
        return value as unknown as WorkbenchSearchScoring;
    }
    const hits = combined ? payload.ranking : payload.hits;
    const rows = Array.isArray(value.scored) ? value.scored.map(obj) : [];
    if (value.state !== 'scored' || !Array.isArray(hits) || value.ordinary_count !== hits.length || rows.length === 0
        // The scored prefix may stop early at the time limit (decision 86).
        || value.eligible_count !== Math.min(10, hits.length) || rows.length > value.eligible_count
        || !scoredTokens(value.scored_query_tokens, 256) || rows.some(row => !scoredTokens(row.scored_passage_tokens, 509))
        || !['verified', 'unverified'].includes(String(value.availability))
        || typeof value.profile_sha256 !== 'string' || !/^[0-9a-f]{64}$/.test(value.profile_sha256)
        || new Set(rows.map(row => row.ordinary_rank)).size !== rows.length
        || rows.some((row, index) => typeof row.ordinary_rank !== 'number' || !Number.isSafeInteger(row.ordinary_rank)
            || row.ordinary_rank < 1 || row.ordinary_rank > rows.length || typeof row.score !== 'number'
            || !(row.score >= 0 && row.score <= 1) || (index > 0 && Number(rows[index - 1].score) < row.score))) throw unverified();
    return value as unknown as WorkbenchSearchScoring;
}

const sameIds = (observed: unknown, expected: readonly string[]) => Array.isArray(observed) && observed.length === expected.length
    && new Set(observed).size === observed.length && observed.every(id => typeof id === 'string' && expected.includes(id));
/**
 * Whether an Open reply was admitted at a catalog revision other than the one the stored default
 * was resolved at before the request. Applies to every Open reply, scored or not.
 */
export function openRevisionChanged(payload: Value, expected: OpenDefaultSelection | undefined): boolean {
    if (!expected) return false;
    const observed = payload.schema === 'airk.combined-read/1' ? obj(payload.selection) : obj(payload.scope_observation);
    const revision = obj(observed.selection).catalog_revision;
    return typeof revision === 'number' && revision !== expected.revision;
}
/** Shown when an unscored Open reply is out of date. */
export const OPEN_RESULTS_STALE = 'The index library or stored workspace default changed during the read. These results may be out of date; search again.';
export type OpenScoringWithheld = 'catalog_changed' | 'default_changed' | 'selection_differs';
/** Why local scoring was not shown for an Open read; the ordinary results still are. */
export function openScoringWithheld(reason: OpenScoringWithheld): string {
    return reason === 'catalog_changed'
        ? 'Local scoring was withheld because the index library changed during the read. These results may be out of date; search again.'
        : reason === 'default_changed'
            ? 'Local scoring was withheld because the stored workspace default changed during the read. These results may be out of date; search again.'
            : 'Local scoring was withheld because the reply could not be matched exactly to the stored workspace default.';
}
/**
 * The project IDs of `index`'s own scope observation in one member body, or undefined when it cannot
 * be read exactly. Every member, ranked or not, must observe the reply's own admitted agent stamp.
 */
function memberGrants(member: Value, stamp: Value): unknown[] | undefined {
    const result = obj(member.result), body = Object.keys(obj(result.structuredContent)).length ? obj(result.structuredContent) : result;
    const observed = obj(obj(body.scope_observation).selection);
    if (observed.owner !== stamp.owner || observed.scope_identity !== stamp.scope_identity
        || observed.catalog_revision !== stamp.catalog_revision) return undefined;
    const rows = Array.isArray(obj(body.scope_observation).members) ? (obj(body.scope_observation).members as unknown[]).map(obj) : [];
    const own = rows.filter(row => row.index_id === member.index_id);
    if (own.length !== 1 || !Array.isArray(own[0].memberships)) return undefined;
    return own[0].memberships.map(item => obj(item).project_id);
}

/**
 * Local scoring is display enrichment on a stored-default (Open) read, so it binds fail-closed.
 * `expected` is the default's selection resolved from the catalog before the request was sent,
 * with the catalog revision it was resolved at; nothing about it comes from the reply. Scoring
 * binds only when the reply was admitted at that same revision and its `agent` selection equals
 * the resolution exactly: the same indexes and set Projects, and for every member exactly the
 * sets that grant it (none for a directly named index). Anything else withholds scoring.
 */
export function bindOpenScoring(payload: Value, expected: OpenDefaultSelection | undefined): { scope: SearchReadScope } | { withheld: OpenScoringWithheld } {
    const differs = { withheld: 'selection_differs' as const };
    if (!expected) return differs;
    const combined = payload.schema === 'airk.combined-read/1';
    const observed = combined ? obj(payload.selection) : obj(payload.scope_observation);
    const selection = obj(observed.selection);
    if (selection.owner !== 'agent' || typeof selection.scope_identity !== 'string' || !/^[0-9a-f]{64}$/.test(selection.scope_identity)
        || typeof selection.catalog_revision !== 'number' || !Number.isSafeInteger(selection.catalog_revision)) return differs;
    if (selection.catalog_revision !== expected.revision) return { withheld: 'catalog_changed' };
    const grants = (index: unknown) => typeof index === 'string' ? expected.via[index] ?? [] : [];
    if (combined) {
        const members = Array.isArray(payload.members) ? payload.members.map(obj) : [];
        if (!sameIds(observed.index_ids, expected.indexes) || !sameIds(observed.project_ids, expected.projects)
            || !sameIds(members.map(member => member.index_id), expected.indexes)
            || members.some(member => !sameIds(memberGrants(member, selection), grants(member.index_id)))) return differs;
    } else {
        const members = Array.isArray(observed.members) ? observed.members.map(obj) : [];
        const memberships = members.length === 1 && Array.isArray(members[0].memberships)
            ? members[0].memberships.map(item => obj(item).project_id) : undefined;
        if (expected.indexes.length !== 1 || members.length !== 1 || members[0].index_id !== expected.indexes[0]
            || !sameIds(memberships, grants(expected.indexes[0]))) return differs;
    }
    return { scope: { owner: 'agent', identity: selection.scope_identity, revision: selection.catalog_revision,
        indexes: [...expected.indexes], projects: combined ? [...expected.projects] : [] } };
}

/** Finds the row of each scored result. The best score of a row counts. A result that is not on view has no row, and the other scores stay. */
export function projectScoredCode(
    payload: Record<string, unknown>,
    ordinary: readonly Pick<SearchLocation, 'id' | 'indexId' | 'resultPointer' | 'mergedPointers'>[],
    scoring: WorkbenchSearchScoring,
): Pick<SearchState, 'scoredCodeIds' | 'codeScoring'> {
    if (scoring.state !== 'scored') return { codeScoring: scoring };
    const ranking = payload.ranking;
    if (!Array.isArray(ranking)) throw new Error('AIRK gave an answer without the order of its results. Search again.');
    const byPointer = new Map(ordinary.flatMap(row => [row.resultPointer, ...row.mergedPointers ?? []].map(pointer => [pointer, row] as const)));
    const taken = new Set<string>();
    const ids = scoring.scored.map(({ ordinary_rank }) => {
        const item = obj(ranking[ordinary_rank - 1]);
        const row = typeof item.result_pointer === 'string' && byPointer.get(item.result_pointer);
        if (!row || row.indexId !== item.index_id || taken.has(row.id)) return null;
        taken.add(row.id);
        return row.id;
    });
    return { codeScoring: scoring, scoredCodeIds: ids };
}
export function scoringMessage(scoring: WorkbenchSearchScoring): string {
    if (scoring.state === 'scored') {
        const label = scoring.availability === 'verified' ? VERIFIED_SCORING_LABEL : scoring.availability;
        const shortened = scoring.scored.filter(row => row.scored_passage_tokens != null)
            .sort((left, right) => left.ordinary_rank - right.ordinary_rank)
            .map(row => ['passage ' + row.ordinary_rank, row.scored_passage_tokens as number] as const);
        return ['Local scoring · ' + label + ' · '
            + scoring.scored.length + ' of ' + scoring.ordinary_count + ' passages scored.',
        ...scoringCoverageNotes('search', scoring.scored.length, scoring.eligible_count, shortened, scoring.scored_query_tokens)].join(' ');
    }
    if (scoring.reason === 'timed_out') return 'Showing ordinary order because local scoring missed its deadline.';
    if (scoring.reason === 'insufficient_host_memory') return 'Showing ordinary order because local scoring needs more system memory.';
    return 'Showing ordinary order because local scoring was unavailable.';
}

export function orderSearchHits<T>(hits: readonly T[], scoring: WorkbenchSearchScoring | undefined, ordinary: boolean): readonly T[] {
    if (ordinary || scoring?.state !== 'scored' || hits.length !== scoring.ordinary_count) return hits;
    return orderSearchHitsByRank(hits, scoring.scored.map(row => row.ordinary_rank), ordinary);
}

export function windowSearchScope(summary: SearchScopeSummary | undefined): SearchReadScope | undefined {
    if (!summary?.active || summary.outOfDate || typeof summary.scopeIdentity !== 'string'
        || !/^[a-f0-9]{64}$/.test(summary.scopeIdentity)
        || typeof summary.catalogRevision !== 'number' || !Number.isSafeInteger(summary.catalogRevision)
        || !summary.indexIds?.length || !summary.projectIds?.length) return undefined;
    return { owner: 'window', identity: summary.scopeIdentity, revision: summary.catalogRevision,
        indexes: [...summary.indexIds], projects: [...summary.projectIds] };
}

export interface QualifiedOrigin {
    readonly index_id: string; readonly source_root_id: string; readonly project_ids: readonly string[];
    readonly source_relative_path: string; readonly publication: Value & { token: string };
}
export function originArgs(origin?: QualifiedOrigin): Value {
    return origin ? { project_ids: [...origin.project_ids], index_ids: [origin.index_id], origin_publication: origin.publication.token } : {};
}
export function combinedRows(payload: Value): { row: Value; origin: QualifiedOrigin; body: Value }[] | undefined {
    if (payload.schema !== 'airk.combined-read/1') { return undefined; }
    if (!Array.isArray(payload.ranking) || payload.ranking.length > 100 || !Array.isArray(payload.members) || payload.members.length > 32) {
        throw new EvidenceFailure(explorerError('TOOL_ERROR', 'The combined response has incomplete member or ranking metadata.'));
    }
    const rows = evidenceRows(payload);
    const members = payload.members.map(obj);
    if (rows.length !== payload.ranking.length) { throw new EvidenceFailure(explorerError('EVIDENCE_MISMATCH', 'A combined citation lost its originating index.')); }
    return rows.map(row => {
        const origin = obj(row.origin);
        if (typeof origin.index_id !== 'string' || !/^idx_[0-9a-f]{32}$/.test(origin.index_id)
            || typeof origin.source_root_id !== 'string' || !/^src_[0-9a-f]{32}$/.test(origin.source_root_id)
            || !Array.isArray(origin.project_ids) || origin.project_ids.length > 32
            || new Set(origin.project_ids).size !== origin.project_ids.length || origin.project_ids.some(id => typeof id !== 'string' || !/^prj_[0-9a-f]{32}$/.test(id))
            || typeof origin.source_relative_path !== 'string' || typeof obj(origin.publication).token !== 'string') {
            throw new EvidenceFailure(explorerError('EVIDENCE_MISMATCH', 'The combined citation has no complete originating member identity.'));
        }
        const address = typeof row.result_pointer === 'string'
            ? /^\/members\/(0|[1-9][0-9]*)\/result(\/structuredContent)?(?:\/|$)/.exec(row.result_pointer) : null;
        const member = address && members[Number(address[1])];
        if (!member || member.index_id !== origin.index_id || member.is_error === true || member.outcome === 'failed' || member.outcome === 'unqueried') {
            throw new EvidenceFailure(explorerError('EVIDENCE_MISMATCH', 'The combined citation does not belong to a usable selected member.'));
        }
        // Find Code may omit the duplicate MCP text and keep only structuredContent.
        // Authenticate the citation against the body selected by its native rank pointer.
        const body = address[2] ? obj(obj(member.result).structuredContent) : obj(member.result);
        const evidence = obj(body.evidence);
        const table = Object.keys(obj(body.minimal)).length ? obj(body.minimal) : Object.keys(evidence).length ? evidence : body;
        if (!row.citation && Array.isArray(table.files)) {
            const file = obj(table.files[typeof row.file === 'number' ? row.file : 0]), lines = Array.isArray(row.lines) ? row.lines : [];
            row = { ...row, citation: { path: file.path, content_hash: file.content_hash, start_line: lines[0], end_line: lines[1], location: file.location } };
        }
        return { row, origin: origin as unknown as QualifiedOrigin, body };
    });
}

/** Follow-ups may unwrap exactly one explicitly originating member. */
export function originatingResult(payload: Value, origin?: QualifiedOrigin): { payload: Value; publication?: string; nativeResult?: Value } {
    if (payload.schema !== 'airk.combined-read/1') { return { payload, ...(typeof obj(payload.publication).token === 'string' ? { publication: obj(payload.publication).token as string } : {}) }; }
    const members = Array.isArray(payload.members) ? payload.members.map(obj) : [];
    const body = readResultBody(members[0]?.result), requiredFailure = obj(body.error).code === 'verification_required_unmet';
    if (!origin || members.length !== 1 || members[0].index_id !== origin.index_id
        || (members[0].is_error === true || members[0].outcome !== 'complete') && !requiredFailure) {
        throw new EvidenceFailure(explorerError('CAPABILITY_DISABLED', 'Choose one originating index from qualified evidence for this read.'));
    }
    const token = obj(body.publication).token ?? obj(obj(body.read).publication).token ?? obj(obj(body.evidence).publication).token;
    if (token !== origin.publication.token) { throw new EvidenceFailure(explorerError('EVIDENCE_MISMATCH', 'The originating member publication changed.', CHANGED_VERSION)); }
    const source = obj(body.source);
    if (source.root !== undefined || source.relative_path !== undefined) {
        const rows = combinedRows(payload), matching = rows?.filter(row => row.origin.index_id === origin.index_id
            && row.origin.source_root_id === origin.source_root_id && row.origin.source_relative_path === origin.source_relative_path);
        if (typeof source.root !== 'string' || source.relative_path !== origin.source_relative_path || matching?.length !== 1) {
            throw new EvidenceFailure(explorerError('EVIDENCE_MISMATCH', 'The native source projection did not confirm the originating source-root identity.'));
        }
    }
    return { payload: body, publication: String(token), nativeResult: payload };
}

/** One cited location the webview may refer to by an opaque handle. Paths never come back from the webview. */
export interface EvidenceRef {
    readonly project: string;
    readonly path: string;
    readonly startLine: number;
    readonly endLine: number;
    readonly contentHash: string;
    readonly publication?: string;
    readonly origin?: QualifiedOrigin;
}

/** Bounded, insertion-ordered handle registry; the oldest handles expire first. */
export class HandleRegistry<T extends { readonly project: string }> {
    private readonly entries = new Map<string, T>();
    private counter = 0;
    constructor(private readonly prefix: string, private readonly limit = 2000) {}
    add(value: T): string {
        const id = `${this.prefix}${(++this.counter).toString(36)}`;
        this.entries.set(id, value);
        while (this.entries.size > this.limit) { this.entries.delete(this.entries.keys().next().value!); }
        return id;
    }
    get(id: string, project: string | undefined): T {
        const value = this.entries.get(id);
        if (!value || value.project !== project) { throw new EvidenceFailure(explorerError('UNKNOWN_REFERENCE')); }
        return value;
    }
    clear(): void { this.entries.clear(); }
}
/** Handles to cited locations ("h…"). */
export class RefRegistry extends HandleRegistry<EvidenceRef> {
    constructor(limit = 2000) { super('h', limit); }
}

/**
 * Human label for an AIRK DocumentLocation. Line locations return undefined (the line
 * numbers are shown); extracted documents cite their original page, slide, row or block.
 */
export function locationLabel(location: unknown): string | undefined {
    const value = obj(location);
    const [kind] = Object.keys(value);
    const fields = obj(value[kind]);
    const number = (key: string) => typeof fields[key] === 'number' ? String(fields[key]) : '?';
    switch (kind) {
        case 'Page': return `page ${number('number')}`;
        case 'Slide': return `slide ${number('number')}`;
        case 'Block': return `block ${number('number')}`;
        case 'TableRow': return `table ${number('table')} row ${number('row')}`;
        case 'WorksheetRow': return `sheet ${typeof fields.sheet === 'string' ? fields.sheet.slice(0, 128) : '?'} row ${number('row')}`;
        case 'Mapped': return 'mapped region';
        default: return undefined;
    }
}

/** A collection-relative path prefix: no absolute roots, drive letters, parent segments or control characters. */
export function relativePrefix(value: string | undefined): string | undefined {
    if (value === undefined || value.trim() === '') { return undefined; }
    const prefix = value.trim().replaceAll('\\', '/');
    if (prefix.startsWith('/') || /^[A-Za-z]:/.test(prefix) || prefix.split('/').some(part => part === '..')
        || /[\u0000-\u001f\u007f]/.test(prefix) || prefix.length > 1024) {
        throw new EvidenceFailure(explorerError('INVALID_MESSAGE', 'Path scope must be relative to the project.'));
    }
    return prefix;
}

export interface SearchInput {
    v: 1; type: 'search.run'; requestId: string; query: string; mode: 'policy' | 'lexical' | 'vector' | 'hybrid';
    limit: number; maxBytes: number; fullChunks: boolean; limitPerIndex?: number; pathPrefix?: string;
}

export function searchArgs(message: SearchInput): Value {
    const prefix = relativePrefix(message.pathPrefix);
    return { query: message.query, limit: message.limit, ...(message.limitPerIndex !== undefined ? { limit_per_index: message.limitPerIndex } : {}),
        max_bytes: message.maxBytes, full_chunks: message.fullChunks,
        ...(message.mode === 'policy' ? {} : { mode: message.mode }), ...(prefix ? { path_prefix: prefix } : {}) };
}

/**
 * Describe what the search actually did. An explicit mode is reported as sent; the
 * collection policy is resolved from the reply's semantic readiness when present,
 * otherwise from the last observed status, and stays "unknown" if neither is known.
 */
export function appliedMode(requested: string, payload: Value, fallback: { semantic?: SemanticState; vectorsEnabled?: boolean }): { mode: string; ordering: SearchResultView['ordering']; semantic?: SemanticState } {
    const readiness = obj(payload.semantic_readiness);
    const semantic = (typeof readiness.state === 'string' ? readiness.state : fallback.semantic) as SemanticState | undefined;
    if (semantic === 'unavailable') { return { mode: requested === 'policy' ? 'collection policy (semantic unavailable)' : requested,
        ordering: requested === 'lexical' ? 'index_identity' : 'unknown', semantic }; }
    if (requested !== 'policy') { return { mode: requested, ordering: requested === 'lexical' ? 'index_identity' : 'fused_rank', ...(semantic ? { semantic } : {}) }; }
    const policy = typeof readiness.default_search_policy === 'string' ? readiness.default_search_policy.replaceAll('_', ' ') : 'collection policy';
    if (fallback.vectorsEnabled === false || semantic === 'disabled') { return { mode: `${policy} → lexical (vectors disabled)`, ordering: 'index_identity', semantic: 'disabled' }; }
    if (semantic === 'pending' || semantic === 'failed') { return { mode: `${policy} → lexical while vectors are ${semantic}`, ordering: 'index_identity', semantic }; }
    if (semantic === 'partial' || semantic === 'ready') { return { mode: `${policy} → hybrid (${semantic} vectors)`, ordering: 'fused_rank', semantic }; }
    return { mode: policy, ordering: 'unknown' };
}

function hitViews(project: string, payload: Value, publication: string | undefined, refs: RefRegistry): HitView[] {
    const qualified = combinedRows(payload);
    const hits = qualified ? qualified.map(({ row, origin }) => ({ ...row, origin })) : Array.isArray(payload.hits) ? payload.hits : [];
    return hits.flatMap(raw => {
        const hit = obj(raw), citation = obj(hit.citation);
        const path = typeof citation.path === 'string' ? citation.path : undefined;
        const start = line(citation.start_line), end = line(citation.end_line);
        const hash = typeof citation.content_hash === 'string' && /^[0-9a-f]{64}$/.test(citation.content_hash) ? citation.content_hash : undefined;
        if (!path || !start || !end || !hash) { return []; }
        const origin = qualified ? hit.origin as QualifiedOrigin : undefined;
        const token = origin?.publication.token ?? publication;
        const ref = refs.add({ project, path, startLine: start, endLine: end, contentHash: hash, ...(token ? { publication: token } : {}), ...(origin ? { origin } : {}) });
        const location = locationLabel(citation.location);
        return [{ ref, path, startLine: start, endLine: end, text: typeof hit.text === 'string' ? hit.text : '',
            truncated: hit.truncated === true, contentHash: hash, evidenceClass: 'E1', ...(location ? { location } : {}), ...(origin ? { indexId: origin.index_id, projectIds: origin.project_ids } : {}) } satisfies HitView];
    });
}

export function searchView(project: string, message: SearchInput, payload: Value, publication: string | undefined,
    refs: RefRegistry, fallback: { semantic?: SemanticState; vectorsEnabled?: boolean }, rawPayload: Value = payload,
    scoring?: WorkbenchSearchScoring, complete = false): SearchResultView {
    const combined = payload.schema === 'airk.combined-read/1';
    const applied: ReturnType<typeof appliedMode> = combined ? { mode: message.mode === 'policy' ? 'independent member policies' : message.mode, ordering: 'fused_rank' } : appliedMode(message.mode, payload, fallback);
    const hits = hitViews(project, payload, publication, refs);
    if (scoring?.state === 'scored' && hits.length !== scoring.ordinary_count) {
        throw new EvidenceFailure(explorerError('EVIDENCE_MISMATCH', 'The scored response omitted an ordinary passage.'));
    }
    const warnings = applied.ordering === 'index_identity'
        ? ['Lexical results are ordered by index identity, not relevance. All query words must appear.']
        : [];
    if (applied.ordering === 'fused_rank' && applied.semantic && applied.semantic !== 'ready') {
        warnings.push(`Semantic coverage is ${applied.semantic}; results may be incomplete or unavailable.`);
    }
    if (hits.some(hit => hit.truncated)) { warnings.push('Some excerpts are truncated; expand a result to read more of the indexed lines.'); }
    if (combined) {
        warnings.push('Combined results use equal-weight reciprocal local ranks. Member publications are independent observations; complete execution policies, errors, retries and saved-source receipts remain in Complete native response.');
        if (payload.partial === true) { warnings.push('Some selected members failed or were not queried within the shared budget. This is a partial result.'); }
    }
    return { query: message.query, appliedMode: applied.mode, ordering: applied.ordering, returned: hits.length, limit: message.limit,
        truncated: payload.truncated === true || payload.partial === true, ...(publication ? { publication } : {}), ...(applied.semantic ? { semantic: applied.semantic } : {}), hits, warnings,
        ...(scoring ? { scoring: { message: scoringMessage(scoring),
            ...(scoring.state === 'scored' ? { scores: scoring.scored.map(row => ({ ordinaryRank: row.ordinary_rank, score: row.score,
                ...(row.scored_passage_tokens != null ? { scoredPassageTokens: row.scored_passage_tokens } : {}) })) } : {}),
        } } : {}),
        ...(combined || scoring || complete || applied.semantic === 'unavailable' || payload.legacy_adoption !== undefined ? { nativeResult: rawPayload } : {}) };
}

export function passageView(project: string, payload: Value, publication: string | undefined, refs: RefRegistry): PassageView {
    const [hit] = hitViews(project, payload, publication, refs);
    if (!hit) { throw new EvidenceFailure(explorerError('TOOL_ERROR', 'AIRK returned no indexed lines for this location.')); }
    return { ref: hit.ref, path: hit.path, startLine: hit.startLine, endLine: hit.endLine, text: hit.text, truncated: hit.truncated || payload.truncated === true,
        ...(refs.get(hit.ref, project).publication ? { publication: refs.get(hit.ref, project).publication } : {}) };
}
