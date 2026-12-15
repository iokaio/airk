// SPDX-License-Identifier: Apache-2.0
import { contextAction, removedSource } from './contextList';
import { dispositionEvidence, shownExcerpt, type ContextItem } from './composeDraft';
import type { ProjectDispositionOutcome } from '../../../contracts-gen/i3';
import { dispositionMessage } from './disposition';
import { savedDecisionOutcome } from './dispositionScreen';
import { indexedPassageIdentity, indexedSourceLabel } from './roleReview';
import { emptyRunDraft, missingRunInputs, runLabels, worksheetPassages, type RunDraft, type RunFlow, type TurnReport } from './runReview';
import { checkReviewSave, renderReviewFeedback, reviewMissingInputs, saveProjectReview, useReviewInputFocus, useReviewAdmission, reviewSaveAction, useReviewWork, type ReviewFeedback, type ReviewHost, type SaveAttempt } from './reviewHost';
export function createRunEvidenceReview<N, Project extends {
    id: string;
}>(host: ReviewHost<N, Project>) {
    const { h, fragment, workbench, composerIndexes, projectSelection } = host;
    const { useLayoutEffect, useRef, useState } = host.hooks;
    function RunEvidenceReview(props: {
        flow: RunFlow;
        project: Project;
        items: readonly ContextItem[];
        report?: TurnReport;
        add(item: ContextItem): boolean;
        update(item: ContextItem): void;
        search(): void;
        openRecord?(id: string): void;
    }) {
        const { flow, project, report } = props, labels = runLabels[flow];
        const [draft, setDraft] = useState<RunDraft>(emptyRunDraft);
        const [editing, setEditing] = useState(true), [inspecting, setInspecting] = useState<'source' | 'log' | 'candidate'>();
        const [busy, setBusy] = useState(false), [message, setMessage] = useState<ReviewFeedback>('');
        const [saved, setSaved] = useState<{ content: string; receipt: Extract<ProjectDispositionOutcome, { status: 'saved' }> }>();
        const members = composerIndexes(project);
        const [index, setIndex] = useState(members[0]?.id ?? '');
        const items = props.items.filter(item => !item.evidence.removed && 'index_id' in item.evidence.origin);
        const item = (key: string) => items.find(value => value.key === key);
        const source = item(draft.source), log = item(draft.log), candidate = item(draft.candidate);
        const card = props.items.find(value => value.key === draft.source), inContext = contextAction(card?.evidence);
        const inspected = inspecting === 'log' ? log : inspecting === 'candidate' ? candidate : inspecting === 'source' ? source : undefined;
        const output = flow === 'worksheet' ? worksheetPassages(log, items) : [];
        const retained = [...new Set([source, log, flow === 'patch' ? candidate : undefined].filter((v): v is ContextItem => !!v))];
        const root = (value: ContextItem) => {
            const origin = value.evidence.origin;
            return 'index_id' in origin ? members.find(member => member.id === origin.index_id)?.name : undefined;
        };
        const focusInput = useReviewInputFocus(host.hooks, 'data-run-field', editing, () => setEditing(true));
        const missing = missingRunInputs(flow, draft, {
            saveIndex: !!index, source: indexedPassageIdentity(source), log: indexedPassageIdentity(log), candidate: indexedPassageIdentity(candidate),
        });
        const ready = missing.length === 0;
        const content = JSON.stringify([draft, index, retained.map(value => value.key)]);
        const sequence = useRef(0), attempt = useRef<SaveAttempt['current']>();
        const saveAction = reviewSaveAction(host, project, index, attempt);
        useLayoutEffect(() => () => { sequence.current++; }, []);
        async function recover() {
            if (busy || saveAction.disabled || !saveAction.check) return;
            const ticket = ++sequence.current;
            setBusy(true); setMessage('');
            try {
                const result = await checkReviewSave(host, project, attempt);
                if (ticket !== sequence.current) return;
                setMessage(result?.status === 'found' ? 'The review is saved in Records.'
                    : 'The review was not found in Records. You can try saving again.');
                if (result?.status === 'found') setRecovered(result.id);
            } catch {
                if (ticket === sequence.current) setMessage('Could not check Records. Check again before saving.');
            } finally {
                if (ticket === sequence.current) setBusy(false);
            }
        }
        const [recovered, setRecovered] = useState<string>();
        useReviewAdmission(host, project, attempt, () => {
            sequence.current++;
            setBusy(false); setInspecting(undefined); setSaved(undefined); setRecovered(undefined);
            if (!members.some(member => member.id === index)) setIndex('');
            setMessage('');
        });
        function set(field: keyof RunDraft, value: string) { setDraft(old => ({ ...old, [field]: value })); setMessage(''); }
        async function save() {
            if (!ready || busy || saveAction.disabled || saveAction.check || flow === 'worksheet')
                return;
            const ticket = ++sequence.current;
            setBusy(true);
            setMessage('');
            try {
                const selection = projectSelection(project, members.map(member => member.id));
                const text = [draft.title, labels.disposition, draft.scope, 'Open follow-up · ' + draft.followup,
                    ...retained.map(value => (value === source ? labels.source : value === candidate ? 'Candidate' : labels.log) + ' · ' + indexedSourceLabel(value))].join('\n\n');
                const receipt = await saveProjectReview(host, project, index, { action: 'save', disposition: flow === 'patch' ? 'offer_patch' : 'hold_sign_off',
                    author: draft.author.trim(), text, evidence: dispositionEvidence(retained, selection) }, attempt);
                if (ticket !== sequence.current)
                    return;
                if (receipt.status === 'saved') {
                    setSaved({ content, receipt });
                }
                else
                    setMessage(receipt.status === 'recording_off' ? { recordingOff: 'Recording is off for review notes.' } : 'Save was not confirmed.');
            }
            catch (error) {
                if (ticket === sequence.current)
                    setMessage(dispositionMessage(error instanceof Error ? error.message : 'Save was not confirmed.'));
            }
            finally {
                if (ticket === sequence.current)
                    setBusy(false);
            }
        }
        const field = (key: keyof RunDraft, label: string) => h("label", null,
            label,
            h("input", { "data-run-field": key, value: draft[key], onInput: e => set(key, e.currentTarget.value) }));
        const pick = (key: 'source' | 'candidate' | 'log', label: string) => h("label", null,
            label,
            h("select", { "data-run-field": key, value: draft[key], onChange: e => set(key, e.currentTarget.value) },
                h("option", { value: "" }, "Choose an indexed source"),
                items.map(value => h("option", { key: value.key, value: value.key },
                    root(value),
                    " \u00B7 ",
                    indexedSourceLabel(value)))));
        const editor = editing && h("fieldset", { class: "wk-review-editor", disabled: busy },
            h("legend", null, "Review details"),
            field('title', 'Review title'),
            pick('source', labels.source),
            pick('log', labels.log),
            flow === 'patch' && pick('candidate', 'Candidate file'),
            field('scope', 'Build, fixture and review scope'),
            field('followup', 'Open follow-up'),
            flow === 'worksheet' ? fragment(field('presentLabel', 'Inclusion check name'),
                field('present', 'Text expected in the output'),
                field('absentLabel', 'Exclusion check name'),
                field('absent', 'Text expected to be absent'),
                field('followupLabel', 'Open check name')) : fragment(field('author', 'Recorded by'),
                h("label", null,
                    "Save in index",
                    h("select", { "data-run-field": "index", "data-run-index": true, value: index, onChange: e => { setIndex(e.currentTarget.value); setMessage(''); } },
                        !index && h("option", { value: "", disabled: true }, "Choose a folder"),
                        members.map(member => h("option", { key: member.id, value: member.id }, member.name)))),
                h("p", null, "This saves the decision and its sources.")),
            h("button", { type: "button", onClick: () => setEditing(false) }, "Done editing"));
        const confirmed = saved?.content === content ? saved.receipt : undefined;
        useReviewWork(host, !!attempt.current?.recovery || busy || (!confirmed && Object.values(draft).some(Boolean)));
        return fragment(workbench.RunReview({ flow, draft, report, log, output, candidate: candidate && indexedSourceLabel(candidate), ready, saved: !!confirmed,
                action: h("button", { type: "button", class: "wk-primary", "data-run-action": flow, disabled: busy || saveAction.disabled || (!ready && !saveAction.check),
                    onClick: () => flow === 'worksheet' ? setInspecting(inspecting === 'log' ? undefined : 'log')
                        : saveAction.check ? void recover() : void save() }, saveAction.check ? 'Check Records' : labels.action),
                settings: h("button", { type: "button", class: "wk-link", disabled: busy, onClick: () => setEditing(!editing), "aria-expanded": editing }, "Edit review"),
                feedback: fragment(reviewMissingInputs(h, missing, focusInput, busy), editor,
                    renderReviewFeedback(host, message || saveAction.notice),
                    confirmed && savedDecisionOutcome(h, confirmed),
                    props.openRecord && (confirmed?.id || recovered) && h("button", { type: "button",
                        onClick: () => props.openRecord!(confirmed?.id ?? recovered!) }, "Open saved review")) }),
            workbench.Source(source?.title ?? labels.source, source ? h("p", null,
                root(source),
                " \u00B7 ",
                indexedSourceLabel(source)) : h("p", null, card ? removedSource(card) : "Choose a source from the current project in Edit review."), fragment(h("div", { class: "wk-source-actions" },
                    h("button", { type: "button", disabled: !source, onClick: () => setInspecting(inspecting === 'source' ? undefined : 'source') }, flow === 'patch' ? 'Open governing passage' : 'Open earlier worksheet'),
                    h("button", { type: "button", onClick: () => card ? props.add(card) : props.search() }, inContext.label),
                    h("button", { type: "button", disabled: !source, onClick: () => source && props.update({ ...source, evidence: { ...source.evidence, pinned: !source.evidence.pinned } }) }, source?.evidence.pinned ? 'Unpin from brief' : 'Pin to brief'),
                    candidate && h("button", { type: "button", onClick: () => setInspecting('candidate') }, "Inspect candidate")),
                inspected && h("section", { class: "wk-inspector" },
                    h("code", null,
                        root(inspected),
                        " \u00B7 ",
                        indexedSourceLabel(inspected)),
                    inspecting === 'log' && flow === 'worksheet' ? output.map(value => h("div", { key: value.key },
                        h("small", null, indexedSourceLabel(value)),
                        h("pre", null, shownExcerpt(value, value.evidence.original_text)))) : h("pre", null, shownExcerpt(inspected, inspected.evidence.original_text)))), source && root(source), flow === 'worksheet' ? 'Current source' : labels.source));
    }
    return RunEvidenceReview;
}
