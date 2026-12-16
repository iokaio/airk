// SPDX-License-Identifier: Apache-2.0
import type { Disposition, ProjectDispositionOutcome, ProjectDispositionRequest, SourceLocator } from '../../../contracts-gen/i3';
import { dispositionEvidence, type ContextItem } from './composeDraft';
import { dispositionLabels, dispositionMessage, recordId, savedTime, snapshotNotice } from './disposition';
import { checkReviewSave, renderReviewFeedback, reviewMissingInputs, saveProjectReview, useReviewInputFocus, useReviewAdmission, reviewSaveAction, unsettledSaves, useReviewWork, type ReviewFeedback, type ReviewHost, type SaveAttempt } from './reviewHost';
import { indexedVersion } from './search';
import { presentationComponents } from '../presentation';

type DecisionChoice = { id: string; title: string; savedAt?: number };
type ChoicePage = { rows: DecisionChoice[]; next: string | null; omitted?: number; limited?: boolean; technical?: unknown };
type Summary = Extract<ProjectDispositionOutcome, {
    status: 'found';
}>;
function problem(error: unknown): string {
    return dispositionMessage(error instanceof Error ? error.message : 'The request was not confirmed.');
}
type SavedDecision = Extract<ProjectDispositionOutcome, { status: 'saved' }>;

function citationLocation(path: string, lines: SourceLocator['lines']): string {
    if (!lines) return path;
    return path + (lines.first === lines.last ? ' · line ' + lines.first : ' · lines ' + lines.first + '–' + lines.last);
}

/** Every review note has the same title, so the time tells them apart. */
function choiceLabel(row: DecisionChoice): string {
    const at = savedTime(row.savedAt);
    return at ? row.title + ' · ' + new Date(at).toLocaleString() : row.title;
}

export function savedDecisionOutcome<N>(h: ReviewHost<N, { id: string }>['h'], receipt: SavedDecision): N {
    return h("section", { "aria-label": "Saved decision outcome" },
        h("p", { role: "status" }, receipt.evidence.length === 0 ? "Decision saved."
            : "Decision saved with " + receipt.evidence.length + (receipt.evidence.length === 1 ? " citation." : " citations."),
            receipt.evidence_omitted ? " Recording settings omitted the selected citations." : ""),
        receipt.evidence.length > 0 && h("ul", null, receipt.evidence.map(({ id, locator }) => {
            if (!locator) return h("li", { key: id }, "Saved citation · Source location unavailable");
            return h("li", { key: id }, citationLocation(locator.source_relative_path, locator.lines),
                " · ", indexedVersion(locator.publication));
        })));
}

export function createProjectDispositions<N, Project extends {
    id: string;
}>(host: ReviewHost<N, Project>) {
    const { h, fragment, component, composerIndexes, projectSelection, projectDisposition } = host;
    const ui = presentationComponents<N>((tag, attrs, ...children) => h(tag as keyof HTMLElementTagNameMap, attrs, ...children));
    const { useLayoutEffect, useRef, useState } = host.hooks;
    function CitationDetail({ id, label, read }: {
        id: string;
        label: string;
        read: (id: string) => Promise<ProjectDispositionOutcome>;
    }): N {
        const generation = useRef(0);
        const [visible, setVisible] = useState(false);
        const [text, setText] = useState('');
        const [notice, setNotice] = useState<string>();
        function collapse() {
            generation.current++;
            setVisible(false);
            setText('');
            setNotice(undefined);
        }
        useLayoutEffect(() => {
            window.addEventListener('pagehide', collapse);
            return () => {
                generation.current++;
                window.removeEventListener('pagehide', collapse);
            };
        }, []);
        async function toggle(checked: boolean) {
            if (!checked) {
                collapse();
                return;
            }
            const ticket = ++generation.current;
            setVisible(true);
            setText('Reading…');
            try {
                const detail = await read(id);
                if (ticket !== generation.current)
                    return;
                if (detail.status === 'note_detail')
                    setText(detail.text);
                else if (detail.status === 'evidence_detail') {
                    setText(detail.excerpt ?? 'Only the source location was recorded.');
                    setNotice(snapshotNotice(detail.snapshot_status));
                }
                else
                    setText('The saved detail is unavailable.');
            }
            catch (error) {
                if (ticket === generation.current)
                    setText(problem(error));
            }
        }
        return h("div", null,
            h("label", null,
                h("input", { type: "checkbox", checked: visible, onChange: event => void toggle(event.currentTarget.checked) }),
                " ",
                label),
            visible && h("p", null, text),
            visible && notice && h("span", { role: "status" }, notice));
    }
    function ProjectDispositions({ project, items, list, newDecision, onSaved }: {
        project: Project;
        items: readonly ContextItem[];
        list?(index: string, cursor?: string): Promise<ChoicePage>;
        newDecision?: boolean;
        /** A save was sent or checked. Its reply can be lost, so this does not say that the record exists. */
        onSaved?(): void;
    }): N {
        const members = composerIndexes(project), first = members[0]?.id ?? '';
        const [index, setIndex] = useState(first);
        const [kind, setKind] = useState<Disposition>('request_owner_approval');
        const [author, setAuthor] = useState('');
        const [note, setNote] = useState('');
        const [record, setRecord] = useState('');
        const [choiceList, setChoiceList] = useState<DecisionChoice[]>([]);
        const [saved, setSaved] = useState<{ index: string; id: string; title: string }>();
        const [cursor, setCursor] = useState<string>();
        const [listPages, setListPages] = useState<ChoicePage[]>([]);
        const [busy, setBusy] = useState(false);
        const [message, setMessage] = useState<ReviewFeedback>('');
        const [summary, setSummary] = useState<Summary>();
        const [savedEvidence, setSavedEvidence] = useState<SavedDecision>();
        const activeItems = items.filter(item => !item.evidence.removed);
        const attempt = useRef<SaveAttempt['current']>();
        const saveAction = reviewSaveAction(host, project, index, attempt);
        const hasRecovery = unsettledSaves(attempt) > 0;
        // A replacement folder for a pending save has to be chosen explicitly.
        useLayoutEffect(() => { if (!index && !hasRecovery) setIndex(first); }, [index, first, hasRecovery]);
        useReviewWork(host, attempt, busy || (!savedEvidence && !!(author.trim() || note.trim())));
        const focusInput = useReviewInputFocus(host.hooks, 'data-decision-field', true, () => {}, '.wk-decision-records');
        const missing = [...(!index ? [{ field: 'index', message: 'Choose a folder to save this decision.' }] : []),
            ...(!author.trim() ? [{ field: 'author', message: 'Enter the reviewer name.' }] : []),
            ...(!note.trim() ? [{ field: 'note', message: 'Enter the review note.' }] : [])];
        const generation = useRef(0), picked = useRef(0), saving = useRef(false);
        function clear() {
            generation.current++;
            saving.current = false;
            setBusy(false);
            setMessage('');
            setSummary(undefined);
            setSavedEvidence(undefined);
        }
        useReviewAdmission(host, project, attempt, () => {
            clear();
            picked.current++;
            setRecord(''); setChoiceList([]); setSaved(undefined); setCursor(undefined); setListPages([]);
            if (!members.some(member => member.id === index)) setIndex('');
        });
        /** Another choice ends the read of the one before it. A save goes on and still says what came of it. */
        function leave() {
            picked.current++;
            if (saving.current) setSummary(undefined);
            else clear();
        }
        useLayoutEffect(() => {
            window.addEventListener('pagehide', clear);
            return () => {
                generation.current++;
                window.removeEventListener('pagehide', clear);
            };
        }, []);
        function submit(id: string, request: ProjectDispositionRequest['request']) {
            const selection = projectSelection(project, members.map(member => member.id));
            return projectDisposition(project.id, { selection, id, index_id: index, request });
        }
        async function invoke(action: 'save' | 'reopen') {
            if (busy || (action === 'save' ? saveAction.disabled || (!saveAction.check && !index) : !index))
                return;
            clear();
            const ticket = generation.current, choice = picked.current;
            saving.current = action === 'save';
            setBusy(true);
            try {
                let result: ProjectDispositionOutcome;
                if (action === 'save' && saveAction.check) {
                    const observed = await checkReviewSave(host, project, index, attempt);
                    if (ticket !== generation.current) return;
                    if (observed?.result.status === 'found') {
                        const { id } = observed.result;
                        if (choice === picked.current && observed.index === index) {
                            setRecord(id);
                            setSummary(observed.result);
                        }
                        setSaved({ id, index: observed.index, title: 'Saved decision' });
                        setMessage('The decision is saved in Records.');
                    } else setMessage('The decision was not found in Records. You can try saving again.');
                    return;
                }
                if (action === 'save') {
                    if (missing.length) return;
                    const selection = projectSelection(project, members.map(member => member.id));
                    result = await saveProjectReview(host, project, index, { action, disposition: kind, author: author.trim(), text: note.trim(),
                        evidence: dispositionEvidence(items, selection) }, attempt);
                }
                else {
                    if (!recordId(record))
                        throw Error('Choose a saved decision.');
                    result = await submit(record, { action });
                }
                if (ticket !== generation.current)
                    return;
                switch (result.status) {
                    case 'saved':
                        if (choice === picked.current) setRecord(result.id);
                        setSaved({ index, id: result.id, title: note.trim().split('\n')[0].slice(0, 80) });
                        setSavedEvidence(result);
                        break;
                    case 'found':
                        setSummary(result);
                        break;
                    case 'recording_off':
                        setMessage({ recordingOff: 'Recording is off for review notes.' });
                        break;
                    case 'missing':
                    case 'expired':
                        setMessage(`The record is ${result.status}.`);
                        break;
                }
            }
            catch (error) {
                if (ticket === generation.current)
                    setMessage(problem(error));
            }
            finally {
                if (action === 'save') onSaved?.();
                if (ticket === generation.current) {
                    saving.current = false;
                    setBusy(false);
                }
            }
        }
        async function load(next?: string) {
            if (!list || busy || !index) return;
            const ticket = ++generation.current;
            setBusy(true); setMessage('');
            try {
                const page = await list(index, next);
                if (ticket !== generation.current) return;
                setChoiceList(prior => next ? [...prior, ...page.rows] : page.rows);
                setCursor(page.next ?? undefined);
                setListPages(prior => next ? [...prior, page] : [page]);
                // A page can hold only records of other folders, so an empty page is not the end while another one follows.
                if (!page.rows.length) setMessage(page.next ? 'No saved decisions in this folder on this page. Choose “Show more decisions” to look further.'
                    : next && choiceList.length ? 'No more saved decisions in this folder.' : 'No saved decisions in this folder.');
            } catch {
                if (ticket === generation.current) setMessage('Could not list saved decisions. Check the folder and try again.');
            } finally {
                if (ticket === generation.current) setBusy(false);
            }
        }
        const choices = saved?.index === index ? [saved, ...choiceList.filter(row => row.id !== saved.id)] : choiceList;
        const read = (id: string) => submit(record, { action: 'read_detail', record_id: id });
        return h("section", { class: "wk-decision-records", "aria-label": "Review decisions" },
            h("h2", null, newDecision ? "New decision" : "Review decisions"),
            h("label", null,
                newDecision ? "Save under " : "Folder ",
                h("select", { "data-decision-field": "index", value: index, onChange: event => { leave(); setRecord(''); setChoiceList([]); setListPages([]); setCursor(undefined); setIndex(event.currentTarget.value); } },
                    !index && h("option", { value: "", disabled: true }, "Choose a folder"),
                    members.map(member => h("option", { key: member.id, value: member.id }, member.name)))),
            h("form", { onSubmit: event => { event.preventDefault(); void invoke('save'); } },
                h("label", null,
                    "Disposition ",
                    h("select", { value: kind, onChange: event => setKind(event.currentTarget.value as Disposition) }, Object.entries(dispositionLabels).map(([id, label]) => h("option", { key: id, value: id }, label)))),
                h("label", null,
                    "Reviewer ",
                    h("input", { "data-decision-field": "author", required: !saveAction.check, value: author, onInput: event => setAuthor(event.currentTarget.value) })),
                h("label", null,
                    "Review note ",
                    h("textarea", { "data-decision-field": "note", required: !saveAction.check, value: note, onInput: event => setNote(event.currentTarget.value) })),
                activeItems.length ? h("section", { "aria-label": "Citations selected for this decision" },
                    h("p", null, activeItems.length === 1 ? "1 selected citation" : activeItems.length + " selected citations"),
                    h("ul", null, activeItems.map(({ key, title, evidence }) => {
                        const { origin, lines } = evidence;
                        if (!('index_id' in origin)) return h("li", { key }, title + " · Select its indexed source to save this citation.");
                        const folder = members.find(member => member.id === origin.index_id)?.name;
                        if (!folder || !origin.project_ids.includes(project.id)) return h("li", { key }, "Selected citation · Outside the selected folders.");
                        return h("li", { key }, citationLocation(origin.source_relative_path, lines),
                            " · " + folder + " · ", indexedVersion(origin.publication.token));
                    }))) : h("p", null, "0 selected citations from this project"),
                newDecision && h("p", null, "This saves the decision and its sources."),
                newDecision && reviewMissingInputs(h, missing, focusInput, busy),
                h("button", { class: newDecision ? "wk-primary" : undefined,
                    disabled: busy || saveAction.disabled || (!saveAction.check && missing.length > 0) },
                    saveAction.check ? "Check Records" : dispositionLabels[kind])),
            savedEvidence && savedDecisionOutcome(h, savedEvidence),
            list && h("button", { type: "button", disabled: busy || !index, onClick: () => void load() }, "Find saved decisions"),
            cursor && h("button", { type: "button", disabled: busy, onClick: () => void load(cursor) }, "Show more decisions"),
            choices.length > 0 && h("label", null, "Saved decision",
                h("select", { value: record, onChange: event => { leave(); setRecord(event.currentTarget.value); } },
                    h("option", { value: "" }, "Choose a saved decision"),
                    choices.map(row => h("option", { key: row.id, value: row.id }, choiceLabel(row))))),
            choices.length > 0 && h("button", { type: "button", disabled: busy || !recordId(record),
                onClick: () => void invoke('reopen') }, "Open saved decision"),
            listPages.some(page => page.limited) && h("p", null, "AIRK could not list every folder of this project. Decisions with sources in other folders may be missing."),
            listPages.some(page => page.omitted) && h("p", null, "Some records are outside the selected folders or could not be verified."),
            listPages.some(page => page.technical) && ui.TechnicalDetails({
                value: listPages.map(page => page.technical), filename: "airk-saved-decisions.json",
            }),
            summary && h("div", null,
                h("h3", null,
                    dispositionLabels[summary.disposition],
                    " \u00B7 ",
                    summary.author),
                component(CitationDetail, { id: summary.id, label: "Show note text", read: read }),
                h("ul", null, summary.citations.map(citation => h("li", { key: citation.id }, citation.status === 'available'
                    ? fragment(citation.locator.source_relative_path,
                        " \u00B7 ",
                        indexedVersion(citation.locator.publication),
                        snapshotNotice(citation.snapshot_status) && h("span", { role: "status" }, snapshotNotice(citation.snapshot_status)),
                        component(CitationDetail, { id: citation.id, label: "Show citation details", read: read }),
                        host.openCitation && h("button", { type: "button", onClick: () => {
                            const ticket = generation.current;
                            void host.openCitation!(index, summary.id, citation.id).catch(error => {
                                if (ticket === generation.current) setMessage(problem(error));
                            });
                        } }, "Open source"))
                    : fragment("Citation unavailable in the current folder."))))),
            renderReviewFeedback(host, message || saveAction.notice));
    }
    return ProjectDispositions;
}
