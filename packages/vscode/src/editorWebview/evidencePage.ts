// SPDX-License-Identifier: Apache-2.0
// The Evidence page: one form at a time, the passages that a read found and what can be done with each.
// Presentation only: the browser reads for itself, and the VS Code page asks its extension host.
import { presentationComponents } from '../../../ui/src/presentation';
import { indexedVersion, OPEN_CURRENT_VERSION, partialCoverageLine } from '../../../ui/src/workbench/search';
import { EVIDENCE_READS, EVIDENCE_TASKS, evidenceTaskRequest, type EvidenceAnswer, type EvidenceBatch, type EvidenceFailure, type EvidenceRequest, type EvidenceRow, type EvidenceTask } from '../workbench/evidenceReads';
import { sourceVerificationLabel } from './evidenceDesk';
export type { EvidenceAnswer, EvidenceFailure } from '../workbench/evidenceReads';

type Child<N> = N | string | null;
type View<N> = (tag: string, props: Record<string, unknown> | null, ...children: Child<N>[]) => N;

/** A passage of a read or of the search, as the citation form offers it. */
export type EvidencePassage = { key: string; title: string; path: string; start: number; end: number; index: string; folder: string; revision: string; version: string; hash?: string; text?: string };
/** What the person typed. Each host keeps it for as long as the window has the same folders. */
export type EvidenceDraft = { form: 'find' | 'citation'; task: EvidenceTask; values: Partial<Record<EvidenceTask, Record<string, string>>>; index: string; report: string; passage: string };
export const initialEvidenceDraft: EvidenceDraft = { form: 'find', task: 'airk_search', values: {}, index: '', report: '', passage: '' };

/** One citation that was checked on its own. Without a state, the check is still running or did not answer. */
export type CheckedPassage = { passage: EvidencePassage; busy?: boolean; state?: string; code?: string; problem?: string; technical?: string };
export type EvidenceRowState = {
    readonly opening?: boolean; readonly adding?: boolean; readonly pinning?: boolean; readonly openingFile?: boolean;
    /** `note` says why the text may differ from the index, or that it is of another version than the row. */
    readonly opened?: { readonly text: string; readonly truncated?: boolean; readonly note?: string };
    /** Why this host cannot open the file. */
    readonly away?: string;
    readonly problems?: { readonly [action in 'open' | 'add' | 'file']?: { readonly message: string; readonly refused?: boolean; readonly technical?: string;
        /** The version of the row can no longer be read, and the index has another one. */ readonly newer?: unknown } };
};
export type EvidencePageOptions<N> = {
    draft: EvidenceDraft; change(draft: EvidenceDraft): void;
    indexes: readonly { id: string; name: string }[];
    /** Why nothing can be read now, and the one way on from there. */
    blocked?: { why: string; action?: N };
    busy?: 'read' | 'continue' | 'check' | 'follow';
    answer?: EvidenceAnswer; failure?: EvidenceFailure;
    read(request: EvidenceRequest): void; retry(): void; more(): void;
    /** Indexes that are being built now, and the page that shows how far they are. */
    indexing?: ReadonlySet<string>; progress?: N;
    passages: readonly EvidencePassage[];
    check(passage: EvidencePassage): void; checkReport(report: string, index?: string): void;
    batch?: EvidenceBatch; checked?: CheckedPassage; closeChecked(): void;
    /** The file of the result that the person used last. */
    selected?: { index: string; path: string };
    row(key: string): EvidenceRowState; held(key: string): 'context' | 'pinned' | undefined;
    inspect(row: EvidenceRow): void; inspectNewer(row: EvidenceRow): void; close(row: EvidenceRow): void; open(row: EvidenceRow): void;
    add(row: EvidenceRow): void; remove(row: EvidenceRow): void; pin(row: EvidenceRow): void;
    openChecked(passage: EvidencePassage): void;
    impact(): void;
    /** The folder, source, version and the native reply of one row. */
    details?(row: EvidenceRow): N; checkedDetails?(passage: EvidencePassage): N; answerDetails?: N;
    headingRef?(node: HTMLElement | null): void; rowRef?(key: string, node: HTMLElement | null): void;
};

const TASKS: Record<EvidenceTask, { title: string; busy: string; none: string; field: string }> = {
    airk_search: { title: 'Passages', busy: 'Finding passages', none: 'No passages found', field: 'query' },
    airk_symbols: { title: 'Symbols', busy: 'Finding symbols', none: 'No symbols found', field: 'name' },
    airk_references: { title: 'References', busy: 'Finding references', none: 'No references found', field: 'name' },
    airk_outline: { title: 'Outline', busy: 'Reading the outline', none: 'No outline found', field: 'path' },
    airk_read_file: { title: 'Indexed lines', busy: 'Reading indexed lines', none: 'No lines found', field: 'path' },
    airk_file_info: { title: 'Original file', busy: 'Checking the original file', none: 'No file found', field: 'path' },
};
export const DOCUMENT_FACTS = { title: 'Document facts', busy: 'Finding document facts', none: 'No document facts found', field: 'name' };
const taskOf = (tool: string) => Object.hasOwn(TASKS, tool) ? TASKS[tool as EvidenceTask] : DOCUMENT_FACTS;

const count = (value: number, one: string, many: string) => value.toLocaleString('en-US') + ' ' + (value === 1 ? one : many);
const small = (version: string) => version.charAt(0).toLowerCase() + version.slice(1);
const lineRange = (start?: number, end?: number) => start === undefined ? '' : start === end || end === undefined ? 'line ' + start : `lines ${start}–${end}`;

/** The folder that a read goes to. The only folder of the window needs no choice. */
export const evidenceFolder = (draft: EvidenceDraft, indexes: EvidencePageOptions<never>['indexes']): string =>
    indexes.some(row => row.id === draft.index) ? draft.index : indexes.length === 1 ? indexes[0].id : '';

/** The read that the form stands for, or what it still needs. */
export function evidenceFormRequest(draft: EvidenceDraft, indexes: EvidencePageOptions<never>['indexes']): { request: EvidenceRequest } | { needs: string } {
    try { return { request: evidenceTaskRequest(draft.task, draft.values[draft.task] ?? {}, evidenceFolder(draft, indexes)) }; }
    catch (error) { return { needs: error instanceof Error ? error.message : 'Check the evidence fields.' }; }
}

/** The passages of a read, in the form that the citation check takes. */
export const evidencePassages = (rows: readonly EvidenceRow[]): EvidencePassage[] => rows.flatMap(row => {
    const source = row.source;
    return source?.passage && source.start !== undefined ? [{ key: source.key, title: row.title, path: source.path, start: source.start, end: source.end ?? source.start,
        index: source.origin.index_id, folder: row.folder, revision: source.origin.publication.token, version: row.version ?? 'the indexed version', hash: source.hash, text: row.text }] : [];
});

/** A search result in the form that the citation check takes. */
export const searchPassage = (hit: { key: string; title: string; path: string; start: number; end: number; index: string; folder: string; revision: string; hash?: string; text?: string }): EvidencePassage =>
    ({ ...hit, version: indexedVersion(hit.revision) });
/** Each passage once, also when a read and the search both found it. */
export const distinctPassages = (found: readonly EvidencePassage[]): EvidencePassage[] => {
    const known = new Set<string>();
    return found.filter(row => {
        const place = JSON.stringify([row.index, row.path, row.revision, row.start, row.end]);
        return !known.has(place) && known.add(place);
    });
};

/** Says what the folders gave, once for the whole list. */
export function evidenceSummary(answer: EvidenceAnswer): string {
    const searched = answer.folders.filter(row => row.state === 'complete' || row.state === 'partial').length;
    return [count(answer.rows.filter(row => !row.problem && !row.partial).length, 'match', 'matches'),
        answer.folders.length ? `${searched} of ${count(answer.folders.length, 'selected folder', 'selected folders')}` : '', ...answer.readiness].filter(Boolean).join(' · ');
}

/** What is missing from the answer, or nothing when every folder was read whole. */
export function evidenceGaps(answer: EvidenceAnswer, indexing: ReadonlySet<string> = new Set()): string {
    const { folders } = answer, searched = folders.filter(row => row.state === 'complete' || row.state === 'partial').length;
    const line = partialCoverageLine(folders.map(row => row.state === 'partial' && answer.more ? { ...row, state: 'complete' as const } : row), indexing).replace(/^Partial coverage · /, '');
    if (line) return searched === folders.length ? line : `${searched} of ${count(folders.length, 'selected folder', 'selected folders')} searched. ${line}`;
    return answer.more ? '' : answer.rows.filter(row => row.partial).map(row => row.text).join(' ');
}

/** How the check of one citation ended, and whether the person can open the file, check again or must search again. */
export function citationOutcome({ passage, state, code, problem }: CheckedPassage): { text: string; tone: 'ok' | 'changed' | 'refused'; next: 'open' | 'again' | 'search' } {
    switch (state) {
        case 'matches_index': return { text: `Citation verified against ${small(passage.version)}.`, tone: 'ok', next: 'open' };
        case 'changed_since_index': return { text: 'The current file differs from the indexed version. Read the indexed passage or check again after the index updates.', tone: 'changed', next: 'again' };
        case 'missing': return { text: 'The original file is missing. The indexed passage is still shown here.', tone: 'changed', next: 'again' };
        case 'move_candidate': return { text: 'The file may have moved. Search the folder again to find it.', tone: 'changed', next: 'search' };
        case 'line_out_of_range': case 'not_found':
            return { text: 'These lines are no longer in the index. Search the folder again to obtain a current citation.', tone: 'refused', next: 'search' };
        case 'unchecked': if (!code) return { text: `The passage is in ${small(passage.version)}, but AIRK could not compare the original file.`, tone: 'changed', next: 'again' };
    }
    return code ? { text: 'This version is no longer available. Search the folder again to obtain a current citation.', tone: 'refused', next: 'search' }
        : { text: problem || 'AIRK could not check this citation.', tone: 'refused', next: 'again' };
}

export function evidencePageComponents<N>(h: View<N>) {
    const { FailureDetails } = presentationComponents<N>(h);
    const button = (label: string, run: () => void, options: { link?: boolean; primary?: boolean; disabled?: boolean; busy?: boolean; name?: string; help?: string; ref?(node: HTMLElement | null): void } = {}) =>
        h('button', { type: 'button', class: options.primary ? 'wk-primary' : options.link ? 'wk-link' : undefined, disabled: options.disabled,
            'aria-busy': options.busy ? 'true' : undefined, 'aria-label': options.name, 'data-help-action': options.help, ref: options.ref, onClick: run }, label);
    const actions = (...children: Child<N>[]) => h('div', { class: 'row-actions' }, ...children);
    const notice = (kind: 'coverage' | 'alert' | 'wk-said', text: string, ...more: Child<N>[]) =>
        h('div', { class: kind, role: kind === 'alert' ? 'alert' : 'status' }, kind === 'alert' ? h('p', null, text) : h('span', null, text), ...more);

    const openFile = (state: EvidenceRowState, run: () => void, link = false) => button(state.openingFile ? 'Opening file…' : 'Open file', run,
        { link, disabled: state.openingFile || !!state.away, busy: state.openingFile, help: 'open-evidence-file' });

    function Folder(options: EvidencePageOptions<N>): N {
        const { draft, change, indexes } = options, index = evidenceFolder(draft, indexes);
        return h('label', null, 'Folder', h('select', { value: index, disabled: !indexes.length, 'data-help-action': 'evidence-folder',
            onChange: (event: Event) => change({ ...draft, index: (event.currentTarget as HTMLSelectElement).value, passage: '' }) },
            indexes.length === 1 ? null : h('option', { value: '' }, indexes.length || !options.blocked ? 'All selected folders' : 'No folders selected'),
            ...indexes.map(row => h('option', { key: row.id, value: row.id }, row.name))));
    }

    function Find(options: EvidencePageOptions<N>): N {
        const { draft, change, busy, blocked, failure } = options;
        const task = EVIDENCE_TASKS[draft.task], values = draft.values[draft.task] ?? {}, form = evidenceFormRequest(draft, options.indexes);
        const needs = 'needs' in form ? form.needs : '', defaults: Record<string, unknown> = EVIDENCE_READS[draft.task][1];
        // The same read again is what Retry does.
        const retried = !!failure?.retry && 'request' in form && JSON.stringify(form.request) === JSON.stringify(failure.request);
        const choose = (next: EvidenceTask) => {
            const wantsPath = EVIDENCE_TASKS[next].fields.some(([key]) => key === 'path'), known = draft.values[next] ?? {}, { selected } = options;
            change({ ...draft, task: next, ...(wantsPath && selected && !known.path && { index: selected.index,
                values: { ...draft.values, [next]: { ...known, path: selected.path } } }) });
        };
        const empty = /^Enter (a|an) /.test(needs);
        return h('section', { class: 'wk-card', 'aria-label': 'Find evidence' }, h('h2', { tabIndex: -1, ref: options.headingRef }, 'Find evidence'),
            h('form', { class: 'wk-evidence-form', onSubmit: (event: Event) => {
                event.preventDefault();
                if (!busy && !blocked && !retried && 'request' in form) options.read(form.request);
            } },
            h('label', null, 'Task', h('select', { value: draft.task, 'data-help-action': 'evidence-task',
                onChange: (event: Event) => choose((event.currentTarget as HTMLSelectElement).value as EvidenceTask) },
                ...Object.entries(EVIDENCE_TASKS).map(([id, entry]) => h('option', { key: id, value: id }, entry.label)))),
            Folder(options),
            ...task.fields.map(([key, label, required]) => h('label', { key }, label, h('input', {
                value: values[key] ?? String(defaults[key] ?? ''), required, inputMode: key === 'start_line' || key === 'end_line' ? 'numeric' : undefined,
                onInput: (event: Event) => change({ ...draft, values: { ...draft.values, [draft.task]: { ...values, [key]: (event.currentTarget as HTMLInputElement).value } } }) }))),
            h('button', { type: 'submit', class: failure?.retry ? undefined : 'wk-primary', 'data-help-action': 'read-evidence',
                disabled: !!busy || !!blocked || !!needs || retried }, busy === 'read' ? taskOf(draft.task).busy + '…' : task.label)),
            blocked ? notice('coverage', blocked.why, blocked.action ?? null)
                : needs ? empty ? h('p', { class: 'muted', role: 'status' }, needs) : notice('coverage', needs) : null);
    }

    function Citation(options: EvidencePageOptions<N>): N {
        const { draft, change, passages, busy, blocked } = options, disabled = !!busy || !!blocked;
        const passage = passages.find(row => row.key === draft.passage);
        // The folder tells two copies of one file apart.
        const several = new Set(passages.map(row => row.folder)).size > 1;
        const choice = ({ title, path, folder, start, end }: EvidencePassage) => {
            const file = path.split('/').at(-1)!;
            return [title, title.endsWith(file) ? '' : file, several ? folder : '', lineRange(start, end)].filter(Boolean).join(' · ');
        };
        const needs = passage || draft.report.trim() ? '' : passages.length ? 'Choose a passage or enter a report with citations.' : 'Enter a report with citations such as src/example.rs:10–12.';
        return h('section', { class: 'wk-card', 'aria-label': 'Check citation' }, h('h2', { tabIndex: -1, ref: options.headingRef }, 'Check citation'),
            h('form', { class: 'wk-evidence-form', onSubmit: (event: Event) => {
                event.preventDefault();
                if (disabled || needs) return;
                if (passage) options.check(passage);
                else options.checkReport(draft.report, evidenceFolder(draft, options.indexes) || undefined);
            } },
            h('label', null, 'Passage to check', h('select', { value: passage?.key ?? '', 'data-help-action': 'evidence-passage',
                onChange: (event: Event) => change({ ...draft, passage: (event.currentTarget as HTMLSelectElement).value }) },
                ...passages.map(row => h('option', { key: row.key, value: row.key }, choice(row))),
                h('option', { value: '' }, 'Use report text'))),
            passage ? null : Folder(options),
            passage ? null : h('label', { class: 'wide' }, 'Report text', h('textarea', { rows: 3, maxLength: 65536, value: draft.report,
                onInput: (event: Event) => change({ ...draft, report: (event.currentTarget as HTMLTextAreaElement).value }) })),
            h('button', { type: 'submit', class: 'wk-primary', disabled: disabled || !!needs, 'data-help-action': 'check-citation' }, busy === 'check' ? 'Checking…' : 'Check citation'),
            button('Back to Find evidence', () => change({ ...draft, form: 'find' }), { help: 'find-evidence-form' })),
            blocked ? notice('coverage', blocked.why, blocked.action ?? null) : needs ? h('p', { class: 'muted', role: 'status' }, needs) : null);
    }

    function Passage(row: EvidenceRow, options: EvidencePageOptions<N>): N {
        const source = row.source!, state = options.row(source.key), held = options.held(source.key);
        const { note } = state.opened!, title = note ? 'Indexed passage' : 'Verified passage';
        return h('div', { class: 'passage', role: 'region', 'aria-label': title },
            h('div', { class: 'passage-head' }, h('h3', null, title), button('Close passage', () => options.close(row), { link: true, help: 'close-passage' })),
            h('p', { class: 'wb-locator' }, [note ? '' : `Verified against ${small(row.version ?? 'the indexed version')}`, lineRange(source.start, source.end)].filter(Boolean).join(' · ')),
            note ? h('p', { class: 'muted' }, note) : null,
            h('pre', null, state.opened!.text),
            state.opened!.truncated ? h('p', { class: 'muted' }, 'This passage is longer than one read. Open the file to see all of it.') : null,
            actions(openFile(state, () => options.open(row)),
                source.passage ? button(held === 'pinned' ? 'Unpin from brief' : 'Pin to brief', () => options.pin(row), { disabled: state.adding && state.pinning, help: 'pin-to-brief' }) : null,
                source.passage ? button('Check citation', () => options.change({ ...options.draft, form: 'citation', passage: source.key }), { help: 'choose-citation' }) : null),
            options.details?.(row) ?? null);
    }

    function Row(row: EvidenceRow, position: number, options: EvidencePageOptions<N>): N {
        const { source } = row, state = source ? options.row(source.key) : {}, held = source && options.held(source.key);
        const problem = (action: 'open' | 'add' | 'file', again: string, run: () => void) => {
            const found = state.problems?.[action];
            return found ? h('div', { class: 'alert', role: 'alert' }, h('p', null, found.message), found.refused ? null : found.newer ? button(OPEN_CURRENT_VERSION, () => options.inspectNewer(row), { help: 'retry-evidence' })
                : button(again, run, { primary: action === 'add', help: 'retry-evidence' }), FailureDetails(found.technical)) : null;
        };
        const lines = source?.start !== undefined;
        return h('article', { class: state.opened ? 'wk-evidence-row open' : 'wk-evidence-row', key: String(position), 'aria-label': row.title },
            h('h3', null, source && lines ? button(row.title, () => state.opened ? options.close(row) : options.inspect(row),
                { link: true, disabled: state.opening, ref: node => options.rowRef?.(source.key, node) }) : row.title),
            h('p', { class: 'wb-locator' }, [row.folder, row.location, row.version].filter(Boolean).join(' · ')),
            row.text ? h('pre', null, row.text) : null,
            row.problem ? notice('alert', row.problem.message + ' ' + row.problem.nextStep, row.problem.retryAfterSeconds
                ? h('p', null, 'Try again in ' + count(row.problem.retryAfterSeconds, 'second', 'seconds') + '.') : null) : null,
            source ? actions(
                lines ? button(state.opening ? 'Reading…' : state.opened ? 'Close passage' : 'Inspect passage', () => state.opened ? options.close(row) : options.inspect(row),
                    { link: true, disabled: state.opening, busy: state.opening, help: 'inspect-passage' }) : null,
                openFile(state, () => options.open(row), true),
                source.passage ? held ? button('✓ In context · Remove', () => options.remove(row), { link: true, help: 'add-evidence' })
                    : button(state.adding ? 'Adding…' : '+ Add to context', () => options.add(row), { link: true, disabled: state.adding, busy: state.adding, help: 'add-evidence' }) : null,
                source.passage ? button('Check citation', () => options.change({ ...options.draft, form: 'citation', passage: source.key }), { link: true, help: 'choose-citation' }) : null,
                held === 'pinned' ? h('span', { class: 'wk-badge' }, 'Pinned') : null,
                state.away ? h('span', { class: 'why' }, state.away) : null) : null,
            state.adding ? h('div', { class: 'wk-evidence-adding' }, notice('wk-said', 'Adding passage to context…'),
                actions(button(state.pinning ? 'Pinned when added' : 'Pin to brief', () => options.pin(row), { disabled: state.pinning, help: 'pin-to-brief' })),
                h('p', { class: 'muted' }, 'If you pin while the passage loads, it is kept once and pinned.')) : null,
            problem('open', 'Try again', () => options.inspect(row)), problem('file', 'Try again', () => options.open(row)), problem('add', 'Retry add', () => options.add(row)),
            source && state.opened ? Passage(row, options) : null);
    }

    function Answer(answer: EvidenceAnswer, options: EvidencePageOptions<N>): N {
        const { rows, request, folders } = answer, task = taskOf(request.tool), found = rows.filter(row => !row.partial);
        const names = folders.length === 1 ? folders[0].name : `${folders.length} folders`, asked = String(request.arguments[task.field] ?? '');
        if (!found.length) {
            const unread = !folders.some(row => row.state === 'complete' || row.state === 'partial') && folders.length;
            return h('section', { class: 'wk-card', 'aria-label': task.title }, h('h2', null, task.none),
                h('p', null, unread ? `No folder could be read for “${asked}”.` : task.field === 'path' ? `${names} has nothing to show for ${asked}. Check the path or select a different folder.`
                    : `${names} ${folders.length === 1 ? 'was' : 'were'} searched for “${asked}”. Change the query or select a different folder.`), options.answerDetails ?? null);
        }
        return h('section', { class: 'wk-card', 'aria-label': task.title }, h('h2', null, options.failure ? 'Previous result' : task.title),
            h('p', { class: 'muted' }, evidenceSummary(answer)), ...found.map((row, at) => Row(row, at, options)),
            answer.more ? actions(button(options.busy === 'continue' ? 'Reading more…' : 'Continue results', options.more, { disabled: !!options.busy || !!options.blocked, busy: options.busy === 'continue', help: 'continue-evidence' })) : null,
            options.answerDetails ?? null);
    }

    function Checked(checked: CheckedPassage, options: EvidencePageOptions<N>): N {
        const { passage } = checked, outcome = checked.busy ? undefined : citationOutcome(checked), state = options.row(passage.key);
        const searchAgain = () => {
            options.closeChecked();
            const draft: EvidenceDraft = { ...options.draft, form: 'find', task: 'airk_search', index: passage.index }, form = evidenceFormRequest(draft, options.indexes);
            options.change(draft);
            if ('request' in form) options.read(form.request);
        };
        return h('section', { class: 'wk-card', 'aria-label': 'Checked citation' }, h('h2', { tabIndex: -1, ref: options.headingRef }, passage.title),
            h('p', { class: 'wb-locator' }, [passage.folder, passage.path, lineRange(passage.start, passage.end)].filter(Boolean).join(' · ')),
            outcome ? notice(outcome.tone === 'ok' ? 'wk-said' : outcome.tone === 'changed' ? 'coverage' : 'alert', outcome.text) : notice('wk-said', 'Checking this citation…'),
            passage.text ? h('pre', null, passage.text) : null,
            checked.problem ? FailureDetails(checked.technical) : null,
            outcome?.next === 'open' && state.problems?.file ? notice('alert', state.problems.file.message, FailureDetails(state.problems.file.technical)) : null,
            actions(outcome?.next === 'open' ? openFile(state, () => options.openChecked(passage))
                : outcome?.next === 'again' ? button('Check citation again', () => options.check(passage), { disabled: !!options.blocked, help: 'check-citation' })
                : outcome ? button('Search the folder', searchAgain, { disabled: !!options.blocked, help: 'search-cited-folder' }) : null,
            button('Back to Evidence', options.closeChecked, { help: 'back-to-evidence' }),
            outcome?.next === 'open' && state.away ? h('span', { class: 'why' }, state.away) : null),
            options.checkedDetails?.(passage) ?? null);
    }

    function Batch(batch: EvidenceBatch, name: (index: string) => string): N {
        return h('section', { class: 'wk-card', 'aria-label': 'Citation checks' }, h('h2', null, 'Checked citations'),
            h('ul', { class: 'detail-list' }, ...batch.checks.map((check, at) => h('li', { key: String(at) }, h('strong', null, check.citation.path + ':' + check.citation.startLine), ' · ',
                check.status === 'outside_collection' ? 'Outside the selected folders' : check.members.length
                    ? check.members.map(member => name(String(member.index_id ?? '')) + ' · ' + sourceVerificationLabel(member.state)).join('; ') : 'Could not verify this citation'))),
            batch.limited ? h('p', null, 'Some citations exceeded the check limit.') : null);
    }

    function EvidencePage(options: EvidencePageOptions<N>): N {
        const { draft, busy, failure, answer, checked } = options;
        if (checked) return h('div', { class: 'wk-evidence-page' }, Checked(checked, options));
        const name = (index: string) => options.indexes.find(row => row.id === index)?.name ?? 'Unavailable folder';
        const folder = evidenceFolder(draft, options.indexes), gaps = answer ? evidenceGaps(answer, options.indexing) : '';
        return h('div', { class: 'wk-evidence-page' }, draft.form === 'citation' ? Citation(options) : Find(options),
            draft.form === 'citation' ? null : actions(button('Check citation', () => options.change({ ...draft, form: 'citation', passage: options.passages.some(row => row.key === draft.passage) ? draft.passage : options.passages[0]?.key ?? '' }), { help: 'choose-citation' }),
                button('Impact and agent facts', options.impact, { help: 'evidence-impact' })),
            busy === 'read' ? notice('wk-said', `${taskOf(draft.task).busy} in ${folder ? name(folder) : 'the selected folders'}…`) : null,
            failure && !busy ? h('div', { key: 'failure' }, notice('alert', failure.message + (answer?.rows.length ? ' The previous result is still shown.' : '')),
                failure.retry ? actions(button('Retry', options.retry, { primary: true, disabled: !!options.blocked, help: 'retry-evidence' })) : null) : null,
            gaps && !busy && !failure ? notice('coverage', gaps, options.progress && answer!.folders.some(row => row.state !== 'complete' && row.reasons.includes('unpublished')) ? options.progress : null) : null,
            options.batch && draft.form === 'citation' ? Batch(options.batch, name) : null,
            answer ? Answer(answer, options) : null);
    }

    /** Where a passage is, and what its read covered. */
    function PlaceFacts(place: Pick<EvidencePassage, 'folder' | 'path' | 'version'> & { start?: number; end?: number; original?: string }, answer?: EvidenceAnswer): N {
        return h('dl', { class: 'reviewed' }, h('dt', null, 'Folder'), h('dd', null, place.folder),
            h('dt', null, 'Source'), h('dd', null, [place.path, lineRange(place.start, place.end)].filter(Boolean).join(' · ')),
            h('dt', null, 'Indexed version'), h('dd', null, place.version), h('dt', null, 'Original location'), h('dd', null, place.original || 'Unavailable'),
            ...(answer ? [h('dt', null, 'Coverage'), h('dd', null, evidenceSummary({ ...answer, rows: [], readiness: [] }).replace(/^0 matches( · )?/, '') || 'Unavailable'),
                h('dt', null, 'Continuation'), h('dd', null, answer.more ? 'Another page is available' : 'No further page')] : []));
    }
    /** What the whole read returned, folder by folder. */
    function AnswerFacts(answer: EvidenceAnswer): N {
        return h('dl', { class: 'reviewed' }, h('dt', null, 'Returned'), h('dd', null, evidenceSummary({ ...answer, folders: [], readiness: [] })),
            ...answer.folders.flatMap(row => [h('dt', { key: row.indexId }, row.name),
                h('dd', { key: row.indexId + '/state' }, row.state === 'complete' ? 'Searched' : row.state === 'partial' ? 'Partly searched' : 'Not searched')]),
            h('dt', null, 'Continuation'), h('dd', null, answer.more ? 'Another page is available' : 'No further page'));
    }

    return { EvidencePage, PlaceFacts, AnswerFacts };
}
