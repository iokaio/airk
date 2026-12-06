// SPDX-License-Identifier: Apache-2.0
import type { Disposition, ProjectDispositionOutcome, ProjectDispositionRequest } from '../../../contracts-gen/i3';
import { dispositionEvidence, type ContextItem } from './composeDraft';
import { dispositionLabels, dispositionMessage, recordId, snapshotNotice } from './disposition';
import { saveProjectReview, type ReviewHost } from './reviewHost';
type Summary = Extract<ProjectDispositionOutcome, {
    status: 'found';
}>;
function problem(error: unknown): string {
    return dispositionMessage(error instanceof Error ? error.message : 'The request was not confirmed.');
}
export function createProjectDispositions<N, Project extends {
    id: string;
}>(host: ReviewHost<N, Project>) {
    const { h, fragment, component, composerIndexes, projectSelection, projectDisposition } = host;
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
    function ProjectDispositions({ project, items }: {
        project: Project;
        items: readonly ContextItem[];
    }): N {
        const members = composerIndexes(project);
        const [index, setIndex] = useState(members[0]?.id ?? '');
        const [kind, setKind] = useState<Disposition>('request_owner_approval');
        const [author, setAuthor] = useState('');
        const [note, setNote] = useState('');
        const [record, setRecord] = useState('');
        const [busy, setBusy] = useState(false);
        const [message, setMessage] = useState('');
        const [summary, setSummary] = useState<Summary>();
        const attempt = useRef<{
            content: string;
            id: string;
        }>();
        const generation = useRef(0);
        function clear() {
            generation.current++;
            setBusy(false);
            setMessage('');
            setSummary(undefined);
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
            if (busy || !index)
                return;
            clear();
            const ticket = generation.current;
            setBusy(true);
            try {
                let result: ProjectDispositionOutcome;
                if (action === 'save') {
                    const selection = projectSelection(project, members.map(member => member.id));
                    result = await saveProjectReview(host, project, index, { action, disposition: kind, author: author.trim(), text: note.trim(),
                        evidence: dispositionEvidence(items, selection) }, attempt);
                }
                else {
                    if (!recordId(record))
                        throw Error('Enter the saved record ID.');
                    result = await submit(record, { action });
                }
                if (ticket !== generation.current)
                    return;
                switch (result.status) {
                    case 'saved':
                        setRecord(result.id);
                        setMessage(`Saved ${result.id} with ${result.evidence.length} citations.${result.evidence_omitted ? ' Recording policy omitted selected evidence.' : ''}`);
                        break;
                    case 'found':
                        setSummary(result);
                        break;
                    case 'recording_off':
                        setMessage('Recording is off for review notes.');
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
                if (ticket === generation.current)
                    setBusy(false);
            }
        }
        const read = (id: string) => submit(record, { action: 'read_detail', record_id: id });
        return h("section", { "aria-label": "Project dispositions" },
            h("h2", null, "Project dispositions"),
            h("label", null,
                "Record index ",
                h("select", { value: index, onChange: event => { clear(); setIndex(event.currentTarget.value); } }, members.map(member => h("option", { key: member.id, value: member.id }, member.name)))),
            h("form", { onSubmit: event => { event.preventDefault(); void invoke('save'); } },
                h("label", null,
                    "Disposition ",
                    h("select", { value: kind, onChange: event => setKind(event.currentTarget.value as Disposition) }, Object.entries(dispositionLabels).map(([id, label]) => h("option", { key: id, value: id }, label)))),
                h("label", null,
                    "Reviewer ",
                    h("input", { required: true, value: author, onInput: event => setAuthor(event.currentTarget.value) })),
                h("label", null,
                    "Review note ",
                    h("textarea", { required: true, value: note, onInput: event => setNote(event.currentTarget.value) })),
                h("p", null,
                    items.filter(item => !item.evidence.removed).length,
                    " selected citations from this project"),
                h("button", { disabled: busy || !index || !note.trim() || !author.trim() }, dispositionLabels[kind])),
            h("label", null,
                "Saved record ID ",
                h("input", { value: record, onInput: event => { clear(); setRecord(event.currentTarget.value); } })),
            h("button", { type: "button", disabled: busy || !index || !recordId(record), onClick: () => void invoke('reopen') }, "Reopen disposition"),
            summary && h("div", null,
                h("h3", null,
                    dispositionLabels[summary.disposition],
                    " \u00B7 ",
                    summary.author),
                component(CitationDetail, { id: summary.id, label: "Show note text", read: read }),
                h("ul", null, summary.citations.map(citation => h("li", { key: citation.id }, citation.status === 'available'
                    ? fragment(citation.locator.source_relative_path,
                        " \u00B7 ",
                        citation.locator.publication,
                        snapshotNotice(citation.snapshot_status) && h("span", { role: "status" }, snapshotNotice(citation.snapshot_status)),
                        component(CitationDetail, { id: citation.id, label: "Show citation details", read: read }),
                        host.openCitation && h("button", { type: "button", onClick: () => {
                            const ticket = generation.current;
                            void host.openCitation!(index, summary.id, citation.id).catch(error => {
                                if (ticket === generation.current) setMessage(problem(error));
                            });
                        } }, "Open source"))
                    : fragment("Unavailable citation \u00B7 ",
                        citation.reason.replaceAll('_', ' ')))))),
            message && h("p", { role: "status" }, message));
    }
    return ProjectDispositions;
}
