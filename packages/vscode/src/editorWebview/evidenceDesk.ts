// SPDX-License-Identifier: Apache-2.0
import { presentError } from '../../../ui/src/errorCatalog';
import type { QualifiedOrigin } from '../../../contracts-gen/i3';
import { fields, array, coverageReason, indexedVersion, listLimit, memberAnswered, mergeCoverage, nativeReadRefusal, packetReasons, publicationNotice, searchMemberCoverage, sourceLabel, string, type SearchCoverage } from '../../../ui/src/workbench/search';
import { continuationOf, evidencePayload, type EvidenceInput, type EvidenceRequest, type EvidenceAnswer, type EvidenceFailure, type EvidenceProblem, type EvidenceRow, type EvidenceSource } from '../workbench/evidenceReads';
export type { EvidenceBatch, EvidenceRow, EvidenceSource } from '../workbench/evidenceReads';
import { nativeSavedSourceState } from '../sourceVerification';


export function sourceVerificationLabel(value: string) {
    switch (value) {
        case 'matches_index': return 'Verified against the original';
        case 'changed_since_index': return 'Original changed since indexing';
        case 'missing': case 'not_found': return 'Original file or indexed citation is missing';
        case 'line_out_of_range': return 'Cited lines are outside the indexed file';
        case 'move_candidate': return 'File may have moved';
        default: return 'Could not verify the original';
    }
}

const coverageLabels: Record<string, string> = {
    complete: 'Fully searched', partial: 'Partly searched', unavailable: 'Search unavailable',
    unqueried: 'Not searched',
};

const readinessLabels: Record<string, string> = {
    ready: 'ready', pending: 'in progress', partial: 'partly ready', failed: 'failed',
    unavailable: 'unavailable', disabled: 'off', paused: 'paused',
};

function readiness(result: EvidenceInput): string[] {
    const details: string[] = [];
    for (const [key, label] of [['semantic_readiness', 'Meaning-based search'], ['discovery_readiness', 'Source discovery']]) {
        const state = readinessLabels[string(fields(result[key]).state)];
        if (state) details.push(label + ' ' + state);
    }
    return details;
}

export function referenceReadResult(value: EvidenceInput): EvidenceInput | undefined {
    const evidence = fields(value.evidence);
    if (typeof value.resolution !== 'string' || !Array.isArray(evidence.hits)) return undefined;
    const page = fields(value.page);
    return { ...evidence, truncated: evidence.truncated === true || page.more === true || !!string(page.incomplete_reason) };
}

function compactFacts(result: EvidenceInput): EvidenceInput[] {
    const compact = fields(result.minimal ?? (result.representation === 'minimal' ? result : undefined));
    const files = array(compact.files);
    return array(compact.items).flatMap((value, at) => {
        const fact = fields(value);
        const position = fact.file ?? (files.length === 1 ? 0 : undefined);
        const [first, last] = array(fact.lines);
        if (typeof position !== 'number' || !Number.isSafeInteger(position) || position < 0 || position >= files.length
            || typeof first !== 'number' || !Number.isSafeInteger(first) || first < 1
            || typeof last !== 'number' || !Number.isSafeInteger(last) || last < first) return [];
        const path = string(fields(files[position]).path);
        return path ? [{ ...fact, at, citation: { path, start_line: first, end_line: last, location: fact.location } }] : [];
    });
}

/** Of a search that answered whole, `truncated` can mean only that a passage was shortened. `listLimit` says whether its list ended early. */
function limited(value: EvidenceInput, search = false): boolean {
    return !search && value.truncated === true || value.partial === true || !!value.cutoff && value.cutoff !== 'continuation_exhausted'
        || !!value.continuation_unavailable || fields(value.page).truncated === true;
}

function refusal(value: EvidenceInput, retry: EvidenceInput, folder: string, canRetry: boolean): EvidenceProblem {
    const error = fields(value.error ?? value);
    const retryable = error.retryable === true || retry.query_replay_safe === true;
    const delay = error.retry_after_ms ?? retry.retry_after_ms;
    const code = string(error.code) || string(retry.code);
    return {
        ...presentError({ code, class: string(error.class) || 'refused', retryable,
            ...(typeof delay === 'number' && Number.isSafeInteger(delay) && delay >= 0 && { retry_after_ms: delay }),
        }, { action: 'reading evidence', target: folder || 'the selected folders', area: 'evidence', dispatch: 'read' }),
        again: retryable,
        retry: canRetry && retryable && error.query_replay_safe !== false && value.query_replay_safe !== false
            && (retry.query_replay_safe === true || error.action === 'repeat_same_request' || value.action === 'repeat_same_request'),
    };
}

function partialRow(folder: string, shown: number, nativeTotal: unknown, reasons: readonly string[] = []): EvidenceRow {
    const why = reasons.map(coverageReason).filter(Boolean).join(', ');
    const progress = typeof nativeTotal === 'number' && Number.isSafeInteger(nativeTotal) && nativeTotal >= shown
        ? 'Showing ' + shown + ' of ' + nativeTotal + ' results.' : 'Some results could not be shown' + (why ? ': ' + why : '') + '.';
    return { folder, title: 'Partial evidence', location: '', text: progress, partial: true };
}

/** The origins that the service gave for the rows of each member, by the list and the position of the row. */
function memberOrigins(input: EvidenceInput) {
    const vector = array(fields(input.publication_vector).members).map(fields);
    const origins = new Map<string, QualifiedOrigin>();
    for (const entry of array(input.ranking).map(fields)) {
        const origin = fields(entry.origin), index = string(entry.index_id);
        const place = /^\/members\/(\d+)\/result(?:\/structuredContent)?(?:\/(?:content|evidence|minimal))*(?:\/([a-z_]+)\/(\d+))?$/.exec(string(entry.result_pointer));
        const publication = Object.keys(fields(origin.publication)).length ? fields(origin.publication)
            : fields(vector.find(row => row.index_id === index)?.publication);
        if (!place || !index || origin.index_id !== index || !string(origin.source_root_id) || !string(origin.source_relative_path)
            || !array(origin.project_ids).every(id => typeof id === 'string') || !string(publication.token)) continue;
        origins.set([place[1], place[2] ?? '', place[3] ?? ''].join('/'), {
            index_id: index, source_root_id: string(origin.source_root_id), source_relative_path: string(origin.source_relative_path),
            project_ids: array(origin.project_ids) as string[], publication: publication as unknown as QualifiedOrigin['publication'],
        });
    }
    return (member: number, list = '', position: number | '' = '') => origins.get([member, list, position].join('/'));
}

function evidenceSource(origin: QualifiedOrigin | undefined, path: string, lines: { first?: unknown; end?: unknown; hash?: unknown }, passage: boolean): EvidenceSource | undefined {
    if (!origin || !path) return undefined;
    const start = typeof lines.first === 'number' ? lines.first : undefined, end = typeof lines.end === 'number' ? lines.end : start;
    const hash = string(lines.hash) || undefined;
    return { origin, path, start, end, hash, passage: passage && start !== undefined, key: JSON.stringify([origin.index_id, origin.source_root_id,
        origin.source_relative_path, origin.publication.token, start ?? null, end ?? null, hash ?? null]) };
}

/** What a read says about each folder that it was asked for. */
export function evidenceCoverage(input: EvidenceInput, name: (index: string) => string): { folders: SearchCoverage[]; readiness: string[] } {
    const vector = array(fields(input.publication_vector).members).map(fields);
    const ready = new Set<string>();
    const folders = array(input.members).map(fields).flatMap<SearchCoverage>(member => {
        const indexId = string(member.index_id);
        if (!indexId) return [];
        const packet = evidencePayload(member.result) ?? {};
        for (const line of readiness(referenceReadResult(packet) ?? packet)) ready.add(line);
        const notice = publicationNotice(vector.find(row => row.index_id === indexId) ?? {}, indexId), error = fields(packet.error);
        const state = searchMemberCoverage(member, packet, member.outcome === 'unqueried' ? 'unqueried'
            : !memberAnswered(member) || notice ? 'unavailable' : 'complete');
        return [{ indexId, name: name(indexId), kind: 'Scope', state,
            reasons: [notice ?? '', nativeReadRefusal(error) ?? (string(error.message) || string(error.code)), state === 'unqueried' ? 'member_not_queried' : '',
                ...packetReasons(member, packet)].filter(Boolean) }];
    });
    return { folders, readiness: [...ready] };
}

/** The transport verifies scope and decodes the native envelope before this view. */
export function projectEvidenceRows(input: EvidenceInput, name: (index: string) => string, origin?: string): EvidenceRow[] {
    const members = array(input.members).map(fields);
    const vector = array(fields(input.publication_vector).members).map(fields);
    const coverageMembers = array(fields(input.agent_evidence).members).map(fields);
    const rows = members.length ? members : [{ result: input, ...(origin && { index_id: origin }) }];
    const origins = memberOrigins(input);
    const projected = rows.flatMap<EvidenceRow>((member, position) => {
        const index = string(member.index_id);
        const folder = index ? name(index) : '';
        const native = evidencePayload(member.result) ?? {};
        const content = fields(native.content);
        const decoded = Object.keys(content).length ? { ...native, ...content } : native;
        const result = referenceReadResult(decoded) ?? decoded;
        const source = fields(result.source);
        const path = string(source.relative_path);
        const publication = vector.find(entry => entry.index_id === index);
        const token = string(fields(result.publication).token) || string(fields(fields(result.read).publication).token)
            || string(fields(publication?.publication).token);
        const coverage = coverageLabels[string(coverageMembers.find(entry => entry.index_id === index)?.coverage)
            || string(result.coverage) || string(fields(result.coverage).state) || string(memberAnswered(member) ? '' : member.outcome)];
        const facts = { folder, version: token ? indexedVersion(token) : undefined, readiness: readiness(result), coverage };
        if (member.is_error === true || member.outcome === 'failed' || result.error || result.retryable === true) {
            const retry = fields(input.read_retry);
            const hint = retry.index_id === index && members.length === 1 ? retry : {};
            return [{ ...facts, title: 'Evidence unavailable', location: '', text: '',
                problem: refusal(result, hint, folder, rows.length === 1) }];
        }
        if (member.outcome === 'unqueried') {
            return [{ ...facts, title: 'Folder not searched', location: '', text: 'This read did not reach this folder.' }];
        }
        if (path && typeof result.content_hash === 'string') {
            return [{ ...facts, title: sourceVerificationLabel(nativeSavedSourceState(result, result.content_hash, token)),
                location: path, text: string(source.root), source: evidenceSource(origins(position), path, {}, false) }];
        }
        const compact = compactFacts(result);
        const keys = ['hits', 'results', 'symbols', 'references', 'headings', 'sections', 'outline', 'items', 'facts'];
        const listed = compact.length ? compact.map(value => ({ value, list: 'items', at: Number(value.at) }))
            : keys.flatMap(list => array(result[list]).map((value, at) => ({ value, list, at })));
        const reference = result !== decoded;
        const findings = listed.flatMap(({ value, list, at }) => {
            const row = fields(value), citation = fields(row.citation);
            const first = citation.start_line ?? row.start_line ?? row.line;
            const end = citation.end_line ?? row.end_line;
            const document = fields(citation.location);
            let label = '';
            if (typeof first === 'number') {
                const last = typeof end === 'number' ? end : first;
                const original = Object.keys(document).length > 0 && !Object.hasOwn(document, 'Lines');
                label = first === last ? 'line ' + first : 'lines ' + first + '–' + last;
                if (original) label = sourceLabel(row, { start: first, end: last });
            }
            const locator = string(citation.path) || string(row.path) || path;
            const text = string(row.text) || string(row.signature);
            const title = string(row.title) || string(row.name) || string(row.heading) || locator;
            return title || text ? [{ ...facts, title: title || 'Indexed passage', location: [locator, label].filter(Boolean).join(' · '), text,
                source: evidenceSource(origins(position, list, at), locator, { first, end, hash: citation.content_hash ?? row.content_hash }, list === 'hits' && !reference) }] : [];
        });
        const passages = Array.isArray(result.hits) && !reference && !result.read, limit = passages ? listLimit(member, result) : undefined;
        const isPartial = limited(member, true) || !!limit || limited(result, passages) || coverage === coverageLabels.partial
            || passages && Number(result.total) > findings.length;
        const reasons = [limit ?? '', ...array(coverageMembers.find(entry => entry.index_id === index)?.reasons).map(string), ...packetReasons(member, result)].filter(Boolean);
        return isPartial ? [...findings, partialRow(folder, findings.length, result.total, [...new Set(reasons)])] : findings;
    });
    // What AIRK says of the whole answer only repeats what it says of one of its indexes.
    if (limited(input, members.length > 0) && !projected.some(row => row.partial)) {
        return [...projected, partialRow('', projected.filter(row => !row.problem && row.coverage !== coverageLabels.unqueried).length, input.total)];
    }
    return projected;
}

/** The folder that a request goes to, as a sentence about it names it. */
export function evidenceFolderLabel(request: EvidenceRequest, indexes: readonly { id: string; name: string }[]): string {
    const chosen = request.arguments.index_ids, only = Array.isArray(chosen) && chosen.length === 1 ? indexes.find(row => row.id === chosen[0]) : undefined;
    return only?.name ?? (indexes.length === 1 ? indexes[0].name : 'the selected folders');
}

/** What a reply gives to the page: an answer, or a failure that leaves the earlier answer on view. With `shown`, the reply is its next page. */
export function evidenceAnswer(request: EvidenceRequest, payload: EvidenceInput, name: (index: string) => string, folder: string,
    shown?: EvidenceAnswer): { answer: EvidenceAnswer; next?: EvidenceRequest } | { failure: EvidenceFailure } {
    const only = request.arguments.index_ids;
    // A folder that the read did not reach has no card of its own. The line about the folders names it.
    const rows = projectEvidenceRows(payload, name, Array.isArray(only) && only.length === 1 ? String(only[0]) : undefined)
        .filter(row => row.source || row.problem || row.partial || row.coverage !== coverageLabels.unqueried);
    const refused = rows.find(row => row.problem)?.problem;
    // Nothing could be read. What was shown before is still what AIRK knows.
    if (refused && rows.every(row => row.problem || row.partial)) {
        return { failure: { message: `AIRK could not read ${folder}. ${refused.message} ${refused.nextStep}`, retry: refused.again, request } };
    }
    const { folders, readiness } = evidenceCoverage(payload, name), cursor = continuationOf(payload);
    return { answer: shown ? { ...shown, rows: [...shown.rows.filter(row => !row.partial), ...rows], more: !!cursor,
            folders: mergeCoverage(shown.folders, folders), readiness: [...new Set([...shown.readiness, ...readiness])] }
        : { request, rows, folders, readiness, more: !!cursor },
    ...(cursor && { next: { ...request, arguments: { ...request.arguments, cursor } } }) };
}

/** Why a read did not answer, for the page. */
export function evidenceReadFailure(request: EvidenceRequest, folder: string, cause: { code?: string; message?: string; transport?: boolean }): EvidenceFailure {
    const shown = cause.code && !cause.transport ? presentError({ code: cause.code }, { action: 'reading evidence', target: folder, area: 'evidence', dispatch: 'read' }) : undefined;
    const why = cause.transport ? 'AIRK could not reach its local service.' : shown ? shown.message + ' ' + shown.nextStep : cause.message || 'Try again.';
    return { message: why.startsWith('AIRK could not read') ? why : `AIRK could not read ${folder}. ${why}`, retry: true, request };
}
