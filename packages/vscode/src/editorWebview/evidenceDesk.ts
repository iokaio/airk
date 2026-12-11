// SPDX-License-Identifier: Apache-2.0
import { presentationComponents } from '../../../ui/src/presentation';
import { fields, array, string } from '../../../ui/src/workbench/search';
import { evidencePayload, EVIDENCE_READS, EVIDENCE_TASKS, type EvidenceTask, type EvidenceInput, type EvidenceRequest, type checkEvidenceCitations } from '../workbench/evidenceReads';
import { nativeSavedSourceState } from '../sourceVerification';

type Child<N> = N | string | null;
type View<N> = (tag: string, props: Record<string, unknown> | null, ...children: Child<N>[]) => N;
export type EvidenceBatch = Awaited<ReturnType<typeof checkEvidenceCitations>>;
export type EvidenceRow = { folder: string; title: string; location: string; text: string };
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

/** The transport verifies scope and decodes the native envelope before this view. */
export function projectEvidenceRows(input: EvidenceInput, name: (index: string) => string): EvidenceRow[] {
    const members = array(input.members).map(fields);
    const rows: EvidenceInput[] = members.length ? members : [{ result: input }];
    return rows.flatMap(member => {
        const folder = typeof member.index_id === 'string' ? name(member.index_id) : '';
        const nested = fields(fields(member.result).structuredContent);
        const result = Object.keys(nested).length ? nested : evidencePayload(member.result);
        if (!result || member.is_error === true || result.error) {
            return [{ folder, title: 'Evidence unavailable', location: '', text: 'Check the selected folder and try again.' }];
        }
        const source = fields(result.source);
        const path = string(source.relative_path);
        if (path && typeof result.content_hash === 'string') {
            const version = string(fields(result.publication).token) || string(fields(fields(result.read).publication).token);
            return [{ folder, title: sourceVerificationLabel(nativeSavedSourceState(result, result.content_hash, version)),
                location: path, text: string(source.root) }];
        }
        return ['hits', 'results', 'symbols', 'references', 'headings', 'sections', 'items', 'facts'].flatMap(key =>
            array(result[key]).flatMap(value => {
                const row = fields(value), citation = fields(row.citation);
                const first = citation.start_line ?? row.start_line ?? row.line;
                const end = citation.end_line ?? row.end_line;
                const line = typeof first === 'number' ? ' · ' + (typeof end === 'number' && first !== end
                    ? 'lines ' + first + '–' + end : 'line ' + first) : '';
                const locator = string(citation.path) || string(row.path) || path;
                const text = string(row.text) || string(row.signature);
                const title = string(row.title) || string(row.name) || string(row.heading) || locator;
                return title || text ? [{ folder, title: title || 'Indexed passage', location: locator + line, text }] : [];
            }));
    });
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
    function Results(props: { rows: readonly EvidenceRow[]; batch?: EvidenceBatch; name(index: string): string; observed: boolean }): N {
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
                h('p', null, [row.folder, row.location].filter(Boolean).join(' · ')),
                row.text ? h('p', null, row.text) : null),
        })) });
    }
    return { Form, Results };
}

function stringOrNumber(value: unknown): string {
    return typeof value === 'number' ? String(value) : string(value);
}