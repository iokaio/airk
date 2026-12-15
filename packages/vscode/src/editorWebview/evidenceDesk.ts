// SPDX-License-Identifier: Apache-2.0
import { presentationComponents } from '../../../ui/src/presentation';
import { presentError, type ErrorPresentation } from '../../../ui/src/errorCatalog';
import type { QualifiedOrigin } from '../../../contracts-gen/i3';
import { fields, array, indexedVersion, nativeReadRefusal, publicationNotice, searchMemberCoverage, sourceLabel, string, type SearchCoverage } from '../../../ui/src/workbench/search';
import { evidencePayload, EVIDENCE_READS, EVIDENCE_TASKS, type EvidenceTask, type EvidenceInput, type EvidenceRequest, type checkEvidenceCitations } from '../workbench/evidenceReads';
import { nativeSavedSourceState } from '../sourceVerification';

type Child<N> = N | string | null;
type View<N> = (tag: string, props: Record<string, unknown> | null, ...children: Child<N>[]) => N;
export type EvidenceBatch = Awaited<ReturnType<typeof checkEvidenceCitations>>;
/** `retry`: the service said that the same request is safe to repeat. `again`: a person may ask the same question again. */
type EvidenceProblem = ErrorPresentation & { retry: boolean; again: boolean };
/** The place in the index that a row stands for. Only a row with one can be opened, checked or added. */
export type EvidenceSource = { key: string; origin: QualifiedOrigin; path: string; start?: number; end?: number; hash?: string;
    /** The row holds the text of these lines, and not only a name that AIRK found there. */
    passage: boolean };
export type EvidenceRow = { folder: string; title: string; location: string; text: string; source?: EvidenceSource;
    version?: string; readiness?: readonly string[]; coverage?: string; partial?: boolean; problem?: EvidenceProblem };
type Passage = { key: string; title: string; path: string; start: number; end: number; index: string; revision: string; hash?: string };
export type EvidenceDraft = { task: EvidenceTask; values: Partial<Record<EvidenceTask, Record<string, string>>>; index: string; report: string; passage: string };
export const initialEvidenceDraft: EvidenceDraft = { task: 'airk_search', values: {}, index: '', report: '', passage: '' };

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
    unqueried: 'Not searched', exhausted: 'Search limit reached',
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

function limited(value: EvidenceInput): boolean {
    return value.truncated === true || value.partial === true || !!value.cutoff || !!value.continuation_unavailable
        || fields(value.page).truncated === true;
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

function partialRow(folder: string, shown: number, nativeTotal: unknown): EvidenceRow {
    const progress = typeof nativeTotal === 'number' && Number.isSafeInteger(nativeTotal) && nativeTotal >= shown
        ? 'Showing ' + shown + ' of ' + nativeTotal + ' results.' : 'Some results could not be shown.';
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
        const more = !!string(packet.cursor) || !!string(input.cursor ?? fields(input.page).cursor);
        const state = searchMemberCoverage(member, packet, member.outcome === 'unqueried' ? 'unqueried'
            : member.outcome !== 'complete' || member.is_error === true || notice ? 'unavailable' : 'complete', more);
        return [{ indexId, name: name(indexId), kind: 'Scope', state,
            reasons: [notice ?? '', nativeReadRefusal(error) ?? (string(error.message) || string(error.code)), state === 'unqueried' ? 'member_not_queried' : '',
                string(member.cutoff)].filter(Boolean) }];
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
            || string(result.coverage) || string(fields(result.coverage).state) || string(member.outcome === 'complete' ? '' : member.outcome)];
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
        const isPartial = limited(member) || limited(result) || member.outcome === 'exhausted' || coverage === coverageLabels.partial;
        return isPartial ? [...findings, partialRow(folder, findings.length, result.total)] : findings;
    });
    if (limited(input) && !projected.some(row => row.partial)) {
        return [...projected, partialRow('', projected.filter(row => !row.problem && row.coverage !== coverageLabels.unqueried).length, input.total)];
    }
    return projected;
}

export function evidenceDeskComponents<N>(h: View<N>) {
    const ui = presentationComponents(h);
    function Form(props: { draft: EvidenceDraft; change(value: EvidenceDraft): void; indexes: readonly { id: string; name: string }[];
        passages?: readonly Passage[]; disabled: boolean; read(input: EvidenceRequest): void;
        check(source: string, index?: string): void; invalid(message: string): void; request: typeof import('../workbench/evidenceReads').evidenceTaskRequest }): N {
        const { draft, change } = props;
        const active = EVIDENCE_TASKS[draft.task];
        const values = draft.values[draft.task] ?? {};
        const index = props.indexes.some(row => row.id === draft.index) ? draft.index : '';
        const passage = props.passages?.find(row => row.key === draft.passage);
        return h('div', { class: 'wk-evidence-controls' },
            h('label', null, 'Folder', h('select', { value: index, 'aria-label': 'Evidence folder', disabled: !props.indexes.length,
                onChange: (event: Event) => change({ ...draft, index: (event.currentTarget as HTMLSelectElement).value, passage: '' }) },
                h('option', { value: '' }, 'All selected folders'),
                ...props.indexes.map(row => h('option', { key: row.id, value: row.id }, row.name)))),
            h('form', { onSubmit: (event: Event) => {
                event.preventDefault();
                if (props.disabled) return;
                try { props.read(props.request(draft.task, values, index)); }
                catch (error) { props.invalid(error instanceof Error ? error.message : 'Check the evidence fields.'); }
            }},
                h('label', null, 'Evidence task', h('select', { value: draft.task, disabled: props.disabled,
                    onChange: (event: Event) => change({ ...draft, task: (event.currentTarget as HTMLSelectElement).value as EvidenceTask }) },
                    ...Object.entries(EVIDENCE_TASKS).map(([task, entry]) => h('option', { key: task, value: task }, entry.label)))),
                ...active.fields.map(([key, label, required]) => h('label', { key }, label, h('input', {
                    value: values[key] ?? stringOrNumber(fields(EVIDENCE_READS[draft.task][1])[key]), required, disabled: props.disabled,
                    inputMode: key === 'start_line' || key === 'end_line' ? 'numeric' : undefined,
                    onInput: (event: Event) => change({ ...draft, values: { ...draft.values,
                        [draft.task]: { ...values, [key]: (event.currentTarget as HTMLInputElement).value } } }),
                }))),
                h('button', { type: 'submit', disabled: props.disabled }, active.label)),
            h('form', { onSubmit: (event: Event) => {
                event.preventDefault();
                if (props.disabled) return;
                if (passage) {
                    props.check(JSON.stringify([{ path: passage.path, start_line: passage.start, end_line: passage.end,
                        revision: passage.revision, ...(passage.hash && { known_hash: passage.hash }) }]), passage.index);
                } else if (draft.report.trim()) props.check(draft.report, index || undefined);
                else props.invalid('Choose a passage or enter a report with citations.');
            }},
                h('label', null, 'Passage to check', h('select', { value: passage?.key ?? '', disabled: props.disabled,
                    onChange: (event: Event) => change({ ...draft, passage: (event.currentTarget as HTMLSelectElement).value }) },
                    h('option', { value: '' }, 'Use report text'),
                    ...(props.passages ?? []).map(row => h('option', { key: row.key, value: row.key }, row.title + ' · ' + row.path + ':' + row.start)))),
                passage ? null : h('label', null, 'Report text', h('textarea', { rows: 3, maxLength: 65536, value: draft.report,
                    disabled: props.disabled, onInput: (event: Event) => change({ ...draft, report: (event.currentTarget as HTMLTextAreaElement).value }) })),
                h('button', { type: 'submit', disabled: props.disabled }, 'Check citations')));
    }
    function Results(props: { rows: readonly EvidenceRow[]; batch?: EvidenceBatch; name(index: string): string; observed: boolean; retry?(): void }): N {
        if (props.batch) return h('section', { 'aria-label': 'Citation checks' },
            ui.CompactList({ label: 'Checked citations', items: props.batch.checks.map((check, position) => ({
                key: String(position), content: h('div', null, h('strong', null, check.citation.path + ':' + check.citation.startLine),
                    check.status === 'outside_collection' ? h('p', null, 'Outside the selected folders')
                        : check.members.length ? h('ul', null, ...check.members.map((member, index) =>
                            h('li', { key: index }, props.name(string(member.index_id)) + ' · ' + sourceVerificationLabel(member.state))))
                        : h('p', null, 'Could not verify this citation')),
            })) }),
            props.batch.limited ? h('p', null, 'Some citations exceeded the check limit.') : null);
        if (!props.rows.length) return ui.EmptyState({ title: props.observed ? 'No matching evidence returned' : 'Choose an evidence task',
            description: props.observed ? 'Check the folder or try another search.' : 'Search for a passage, inspect an indexed file or check citations.' });
        return ui.CompactList({ label: 'Evidence results', items: props.rows.map((row, position) => ({
            key: String(position), content: h('article', null, h('strong', null, row.title),
                h('p', null, [row.folder, row.location, row.version].filter(Boolean).join(' · ')),
                row.coverage || row.readiness?.length ? h('p', null, [row.coverage, ...row.readiness ?? []].filter(Boolean).join(' · ')) : null,
                row.text ? h('p', null, row.text) : null,
                row.problem ? h('div', null, h('p', null, row.problem.message + ' ' + row.problem.nextStep),
                    row.problem.retryAfterSeconds ? h('p', null, 'Try again in ' + row.problem.retryAfterSeconds
                        + (row.problem.retryAfterSeconds === 1 ? ' second.' : ' seconds.')) : null,
                    row.problem.retry && props.retry ? h('button', { type: 'button', onClick: props.retry }, 'Retry') : null) : null),
        })) });
    }
    return { Form, Results };
}

function stringOrNumber(value: unknown): string {
    return typeof value === 'number' ? String(value) : string(value);
}