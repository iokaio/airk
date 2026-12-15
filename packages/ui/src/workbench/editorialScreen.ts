// SPDX-License-Identifier: Apache-2.0
import { contextAction, removedSource } from './contextList';
import { dispositionEvidence, shownExcerpt, type ContextItem } from './composeDraft';
import type { ProjectDispositionOutcome } from '../../../contracts-gen/i3';
import { dispositionMessage } from './disposition';
import { savedDecisionOutcome } from './dispositionScreen';
import { blankReview, missingEditorialInputs, reviewLabels, reviewNote, reviewStatus, type ReviewDraft, type ReviewFlow, type ReviewStep } from './editorialReview';
import { indexedPassageIdentity, indexedSourceLabel } from './roleReview';
import { checkReviewSave, renderReviewFeedback, reviewMissingInputs, saveProjectReview, useReviewInputFocus, useReviewAdmission, reviewSaveAction, useReviewWork, type ReviewFeedback, type ReviewHost, type SaveAttempt } from './reviewHost';

/** A check that hides the excerpts for a moment does not change what was saved. */
const sameEvidence = (one: readonly ContextItem[], other: readonly ContextItem[]): boolean =>
  one.length === other.length && one.every((item, at) => item.evidence === other[at].evidence);

export function createEditorialReview<N, Project extends {
    id: string;
}>(host: ReviewHost<N, Project>) {
    const { h, fragment, workbench, composerIndexes, projectSelection } = host;
    const { useLayoutEffect, useRef, useState } = host.hooks;
    function EditorialReview(props: {
        project: Project;
        flow: ReviewFlow;
        step: ReviewStep;
        items: readonly ContextItem[];
        next(): void;
        search(): void;
        openRecord?(id: string): void;
        add(item: ContextItem): boolean;
        update(item: ContextItem): void;
        ownerChanged(owner: string): void;
    }) {
        const { project, flow, step } = props, labels = reviewLabels(flow, step);
        const [draft, setDraft] = useState<ReviewDraft>(blankReview);
        const [editing, setEditing] = useState(true);
        const [inspection, inspect] = useState<'current' | 'governing'>();
        const [saved, setSaved] = useState<{
            draft: ReviewDraft;
            index: string;
            items: readonly ContextItem[];
            receipt: Extract<ProjectDispositionOutcome, { status: 'saved' }>;
        }>();
        const members = composerIndexes(project);
        const [index, setIndex] = useState(members[0]?.id ?? '');
        const [busy, setBusy] = useState(false), [message, setMessage] = useState<ReviewFeedback>('');
        const version = useRef(0), attempt = useRef<SaveAttempt['current']>();
        useLayoutEffect(() => () => { version.current++; }, []);
        const [recovered, setRecovered] = useState<string>();
        const saveAction = reviewSaveAction(host, project, index, attempt);
        useReviewAdmission(host, project, attempt, () => {
            version.current++;
            setBusy(false); inspect(undefined); setSaved(undefined); setRecovered(undefined);
            if (!members.some(member => member.id === index)) setIndex('');
            setMessage('');
        });
        async function recover() {
            if (busy || saveAction.disabled || !saveAction.check) return;
            const ticket = ++version.current;
            setBusy(true); setMessage('');
            try {
                const result = (await checkReviewSave(host, project, index, attempt))?.result;
                if (ticket !== version.current) return;
                setMessage(result?.status === 'found' ? 'The review is saved in Records.'
                    : 'The review was not found in Records. You can try saving again.');
                if (result?.status === 'found') setRecovered(result.id);
            } catch {
                if (ticket === version.current) setMessage('Could not check Records. Check again before saving.');
            } finally {
                if (ticket === version.current) setBusy(false);
            }
        }
        const items = props.items.filter(item => !item.evidence.removed);
        const governing = items.find(item => item.key === draft.source);
        const redline = flow === 'wording' && step === 'draft';
        const edited = items.find(item => item.key === draft.editedSource);
        const source = redline ? edited : governing;
        const card = props.items.find(item => item.key === (redline ? draft.editedSource : draft.source)), inContext = contextAction(card?.evidence);
        const inspected = inspection === 'governing' ? governing : inspection === 'current' ? source : undefined;
        useLayoutEffect(() => inspect(undefined), [step, source?.key, governing?.key]);
        useLayoutEffect(() => props.ownerChanged(draft.owner), [draft.owner, props.ownerChanged]);
        function rootName(item?: ContextItem) {
            const origin = item?.evidence.origin;
            return origin && 'index_id' in origin && origin.project_ids.includes(project.id) ? members.find(member => member.id === origin.index_id)?.name : undefined;
        }
        const sourceRoot = rootName(source);
        const focusInput = useReviewInputFocus(host.hooks, 'data-review-field', editing, () => setEditing(true));
        const samePassage = indexedPassageIdentity(edited) === indexedPassageIdentity(governing);
        const editedSource = flow !== 'wording' ? undefined : !rootName(edited) ? 'missing' : samePassage ? 'same' : undefined;
        const missing = missingEditorialInputs(step, draft, !!rootName(governing), !!index, editedSource);
        const ready = missing.length === 0;
        function edit<K extends keyof ReviewDraft>(field: K, value: ReviewDraft[K]) {
            setDraft(prior => ({ ...prior, [field]: value }));
            setMessage('');
        }
        async function save() {
            if (!ready || busy || saveAction.disabled || saveAction.check)
                return;
            const ticket = ++version.current;
            setBusy(true);
            setMessage('');
            try {
                const selection = projectSelection(project, members.map(member => member.id));
                const result = await saveProjectReview(host, project, index, { action: 'save', disposition: labels.disposition,
                    author: draft.author.trim(), text: reviewNote(flow, draft), evidence: dispositionEvidence(items, selection) }, attempt);
                if (ticket !== version.current)
                    return;
                if (result.status === 'saved') {
                    setSaved({ draft, index, items: props.items, receipt: result });
                }
                else
                    setMessage(result.status === 'recording_off' ? { recordingOff: 'Recording is off for review notes.' } : 'Save was not confirmed.');
            }
            catch (error) {
                if (ticket === version.current)
                    setMessage(dispositionMessage(error instanceof Error ? error.message : 'Save was not confirmed.'));
            }
            finally {
                if (ticket === version.current)
                    setBusy(false);
            }
        }
        const field = (key: keyof ReviewDraft, label: string, long = false) => h("label", { key: key },
            label,
            long
                ? h("textarea", { "data-review-field": key, value: draft[key], onInput: e => edit(key, e.currentTarget.value), rows: 2 })
                : h("input", { "data-review-field": key, value: draft[key], onInput: e => edit(key, e.currentTarget.value) }));
        const settings = h("button", { type: "button", class: "wk-link", disabled: busy, "aria-expanded": editing, onClick: () => setEditing(!editing) }, "Edit review");
        const sourcePicker = (key: 'source' | 'editedSource', label: string) => h("label", null,
            label,
            h("select", { "data-review-field": key, value: draft[key], onChange: e => edit(key, e.currentTarget.value) },
                h("option", { value: "" }, "Select an indexed passage"),
                items.filter(item => 'index_id' in item.evidence.origin).map(item => h("option", { key: item.key, value: item.key }, indexedSourceLabel(item)))));
        const editor = editing ? h("fieldset", { class: "wk-review-editor", disabled: busy },
            h("legend", null, "Review details"),
            field('subject', 'Question or section'),
            field('firstTitle', labels.first + ' title'),
            field('firstText', labels.first, true),
            flow === 'architecture' && field('firstWork', 'Work required for the recommendation'),
            field('secondTitle', labels.second + ' title'),
            field('secondText', labels.second, true),
            flow === 'architecture' && field('secondWork', 'Work required for the alternative'),
            field('owner', labels.owner),
            field('rationale', flow === 'architecture' ? 'Rationale and approval status' : 'Scope of the evidence', true),
            field('revisions', 'Cited revisions', true),
            field('author', 'Recorded by'),
            sourcePicker('source', 'Governing source'),
            flow === 'wording' && fragment(sourcePicker('editedSource', 'Guide passage being edited'),
                field('openIssue', 'Open follow-up')),
            h("label", null,
                "Save in index",
                h("select", { "data-review-field": "index", value: index, onChange: e => { setIndex(e.currentTarget.value); setMessage(''); } },
                    !index && h("option", { value: "", disabled: true }, "Choose a folder"),
                    members.map(member => h("option", { value: member.id, key: member.id }, member.name)))),
            step === 'decision' && h('p', null, 'This saves the decision and its sources.'),
            h("button", { type: "button", onClick: () => setEditing(false) }, "Done editing")) : null;
        const confirmed = saved && saved.draft === draft && saved.index === index && sameEvidence(saved.items, props.items) ? saved.receipt : undefined;
        useReviewWork(host, attempt, busy || (!confirmed && Object.values(draft).some(Boolean)));
        const status = reviewStatus(flow, step, ready, !!confirmed);
        return fragment(workbench.Review({ flow, step, draft, status, editor: settings, action: fragment(redline &&
                        h("button", { type: "button", disabled: !governing, onClick: () => inspect(inspection === 'governing' ? undefined : 'governing') }, "Inspect cited revision"),
                    h("button", { type: "button", class: "wk-primary", "data-review-action": step, disabled: busy || (step === 'decision' && saveAction.disabled) || (!ready && !(step === 'decision' && saveAction.check)),
                        onClick: () => step === 'draft' ? props.next() : saveAction.check ? void recover() : void save() },
                    step === 'decision' && saveAction.check ? 'Check Records' : labels.action)),
                feedback: fragment(editor,
                    renderReviewFeedback(host, message || saveAction.notice),
                    confirmed && savedDecisionOutcome(h, confirmed),
                    props.openRecord && (confirmed?.id || recovered) && h("button", { type: "button",
                        onClick: () => props.openRecord!(confirmed?.id ?? recovered!) }, "Open saved review"),
                    reviewMissingInputs(h, missing, focusInput, busy)) }),
            workbench.Source(source?.title ?? (redline ? 'Choose the guide passage' : 'Choose a governing source'), source
                ? h("p", null,
                    sourceRoot,
                    " \u00B7 ",
                    indexedSourceLabel(source)) : h("p", null, card ? removedSource(card) : "Select a passage from search and link it in Edit review."), fragment(h("div", { class: "wk-source-actions" },
                    h("button", { type: "button", disabled: !source, onClick: () => inspect(inspection === 'current' ? undefined : 'current') }, flow === 'wording' && step === 'decision' ? 'Open cited passage' : 'Inspect source →'),
                    h("button", { type: "button", onClick: () => card ? props.add(card) : props.search() }, inContext.label),
                    h("button", { type: "button", disabled: !source, onClick: () => {
                            if (source)
                                props.update({ ...source, evidence: { ...source.evidence, pinned: !source.evidence.pinned } });
                        } }, source?.evidence.pinned ? 'Unpin from brief' : 'Pin to brief')),
                inspected && h("section", { class: "wk-inspector" },
                    h("code", null, indexedSourceLabel(inspected)),
                    h("pre", null, shownExcerpt(inspected)))), sourceRoot && sourceRoot + ' · indexed'));
    }
    return EditorialReview;
}
