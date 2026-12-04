// SPDX-License-Identifier: Apache-2.0
import type { CaseSelection, DispositionAction, ProjectDispositionOutcome } from '../../../contracts-gen/i3';
import { caseReason, reviewedCase, validSha, type ReviewedInputs } from './caseReview';
import { browserId, type ContextItem } from './composeDraft';
import { dispositionMessage, recordId, snapshotNotice } from './disposition';
import { indexedSourceLabel } from './roleReview';
import type { ReviewHost, SaveAttempt } from './reviewHost';
type Run = Extract<ProjectDispositionOutcome, {
    status: 'case_run_detail';
}>;
type Summary = Extract<ProjectDispositionOutcome, {
    status: 'case_found';
}>;
const emptyInputs: ReviewedInputs = { build: '', fixture: '', present: '', absent: '' };
function outcomeText(result: ProjectDispositionOutcome): string {
    if (result.status === 'case_unavailable')
        return caseReason[result.reason];
    if (result.status === 'recording_off')
        return 'Recording is off for Decision records.';
    if (result.status === 'expired' || result.status === 'missing')
        return 'The record is ' + result.status + '.';
    return 'The service did not confirm this case.';
}
export function createCaseReview<N, Project extends {
    id: string;
}>(host: ReviewHost<N, Project>) {
    const { h, fragment, workbench, composerIndexes, projectSelection, projectDisposition, onSessionChange } = host;
    const { useLayoutEffect, useRef, useState } = host.hooks;
    function CaseReview(props: {
        project: Project;
        items: readonly ContextItem[];
        search(): void;
        report(value: N | undefined): void;
        add(item: ContextItem): boolean;
        update(item: ContextItem): void;
    }): N {
        const { project } = props, members = composerIndexes(project);
        const [index, setIndex] = useState(members[0]?.id ?? '');
        const [run, setRun] = useState(''), [record, setRecord] = useState('');
        const [receipt, setReceipt] = useState<Run>(), [summary, setSummary] = useState<Summary>();
        const [savedNote, setSavedNote] = useState<string>();
        const [inputs, setInputs] = useState<ReviewedInputs>(emptyInputs);
        const [fixtureKey, setFixtureKey] = useState('');
        const [qualified, setQualified] = useState<{
            selection: CaseSelection;
            inputs: ReviewedInputs;
        }>();
        const [author, setAuthor] = useState(''), [note, setNote] = useState('');
        const [busy, setBusy] = useState(false), [message, setMessage] = useState('');
        const [editing, setEditing] = useState(true), [inspect, setInspect] = useState(false);
        const generation = useRef(0), attempt = useRef<SaveAttempt['current']>();
        const sources = props.items.filter(item => {
            const origin = item.evidence.origin;
            return !item.evidence.removed && 'index_id' in origin && origin.index_id === index && origin.project_ids.includes(project.id);
        });
        const fixture = sources.find(item => item.key === fixtureKey);
        const origin = fixture?.evidence.origin;
        const fixtureOrigin = origin && 'index_id' in origin ? origin : undefined;
        function invalidate() {
            generation.current++;
            setBusy(false);
            setQualified(undefined);
            setMessage('');
        }
        function closeDisclosure() {
            invalidate();
            setReceipt(undefined);
            setSummary(undefined);
            setSavedNote(undefined);
            setInspect(false);
        }
        useLayoutEffect(() => {
            function clear() {
                closeDisclosure();
                setRun('');
                setRecord('');
                setInputs(emptyInputs);
                setFixtureKey('');
                setNote('');
                setAuthor('');
                setEditing(true);
                attempt.current = undefined;
            }
            const stop = onSessionChange(clear);
            window.addEventListener('pagehide', clear);
            return () => { generation.current++; stop(); window.removeEventListener('pagehide', clear); };
        }, []);
        useLayoutEffect(() => { invalidate(); }, [fixture?.key, fixtureOrigin?.publication.token]);
        function call(id: string, request: DispositionAction) {
            return projectDisposition(project.id, { selection: projectSelection(project, [index]), index_id: index, id, request });
        }
        async function perform(work: (live: () => boolean) => Promise<void>) {
            if (busy || !index)
                return;
            const ticket = ++generation.current, live = () => ticket === generation.current;
            setMessage('');
            setBusy(true);
            try {
                await work(live);
            }
            catch (error) {
                if (live()) {
                    setQualified(undefined);
                    setMessage(dispositionMessage(error instanceof Error ? error.message : 'The request failed.'));
                }
            }
            finally {
                if (live())
                    setBusy(false);
            }
        }
        function showRun() {
            closeDisclosure();
            setEditing(true);
            void perform(async (live) => {
                const result = await call(run, { action: 'read_case_run', run_id: run });
                if (!live())
                    return;
                if (result.status === 'case_run_detail')
                    setReceipt(result);
                else
                    setMessage(outcomeText(result));
            });
        }
        function qualify() {
            if (!receipt || !fixtureOrigin)
                return;
            setQualified(undefined);
            void perform(async (live) => {
                const selection = await reviewedCase(project.id, receipt.receipt, { index_id: index, source_root_id: fixtureOrigin.source_root_id,
                    source_relative_path: fixtureOrigin.source_relative_path, publication: fixtureOrigin.publication.token, content_sha256: null, lines: null }, inputs);
                if (!live())
                    return;
                const result = await call(run, { action: 'qualify_case', run_id: run, case: selection });
                if (!live())
                    return;
                if (result.status === 'case_qualified' && result.case_id === receipt.receipt.case_id) {
                    setQualified({ selection, inputs });
                    setMessage(snapshotNotice(result.fixture_status) ?? '');
                    setEditing(false);
                }
                else
                    setMessage(outcomeText(result));
            });
        }
        function accept() {
            if (!qualified || !receipt || !fixtureOrigin || !author.trim() || !note.trim())
                return;
            const request = { action: 'accept_case', run_id: run, case: qualified.selection, author: author.trim(), text: note.trim() } as const;
            const content = JSON.stringify([projectSelection(project, [index]), request]);
            if (attempt.current?.content !== content)
                attempt.current = { content, id: browserId() };
            const id = attempt.current.id;
            void perform(async (live) => {
                const result = await call(id, request);
                if (!live())
                    return;
                if (result.status === 'case_accepted' && result.case_id === receipt.receipt.case_id) {
                    setRecord(result.id);
                    setMessage(['Case accepted · Decision ' + result.id, snapshotNotice(result.fixture_status)].filter(Boolean).join(' · '));
                }
                else {
                    setQualified(undefined);
                    setMessage(outcomeText(result));
                }
            });
        }
        function reopen() {
            closeDisclosure();
            void perform(async (live) => {
                const result = await call(record, { action: 'reopen_case' });
                if (!live())
                    return;
                if (result.status === 'case_found') {
                    setSummary(result);
                    setEditing(false);
                }
                else
                    setMessage(outcomeText(result));
            });
        }
        function showDetail(id: string) {
            if (!summary)
                return;
            setReceipt(undefined);
            setSavedNote(undefined);
            void perform(async (live) => {
                const result = await call(summary.id, { action: 'read_case_detail', record_id: id });
                if (!live())
                    return;
                if (result.status === 'note_detail')
                    setSavedNote(result.text);
                else if (result.status === 'case_run_detail')
                    setReceipt(result);
                else
                    setMessage(outcomeText(result));
            });
        }
        const witness = receipt?.receipt;
        useLayoutEffect(() => {
            if (!witness) {
                props.report(undefined);
                return;
            }
            props.report(h("section", { class: "wk-case-activity", "aria-label": "Opened case receipt" },
                h("article", null,
                    h("strong", null, "Workbench \u00B7 Opened case receipt"),
                    h("p", null, witness.fixture.source_relative_path)),
                h("article", null,
                    h("strong", null, "Typed receipt \u00B7 Manuscript DOCX"),
                    h("p", null,
                        witness.assertions.filter(row => row.outcome === 'passed').length,
                        " of ",
                        witness.assertions.length,
                        " checks passed on this output.",
                        ' ',
                        "Build ",
                        h("code", { title: witness.build.artifact_sha256 },
                            witness.build.artifact_sha256.slice(0, 12),
                            "\u2026"),
                        ".")),
                !summary && !!note && h("article", null,
                    h("strong", null, "Review note \u00B7 Draft"),
                    h("p", null, note))));
            return () => props.report(undefined);
        }, [witness, note, summary, props.report]);
        const available = receipt?.availability.status === 'qualified';
        const member = members.find(value => value.id === index);
        const field = (key: keyof ReviewedInputs, label: string) => h("label", null,
            label,
            h("input", { "data-case-field": key, value: inputs[key], onInput: e => { invalidate(); setInputs({ ...inputs, [key]: e.currentTarget.value }); } }));
        return fragment(h("section", { class: "wk-card wk-review wk-case", "aria-label": "Witnessed case" },
                h("div", { class: "wk-eyebrow" },
                    summary ? 'Saved Decision' : 'Review note',
                    witness ? ' · Witnessed run' : ''),
                h("h2", null, witness ? (witness.format === 'manuscript_docx' ? 'Manuscript DOCX' : witness.format) + ' · ' + witness.fixture.source_relative_path.split('/').at(-1) : 'Review a witnessed case'),
                summary && h("div", { class: "wk-case-summary" },
                    h("strong", null,
                        "Recorded by ",
                        summary.recorded_by),
                    h("p", null, summary.availability.status === 'qualified' ? 'Qualified receipt' : caseReason[summary.availability.reason]),
                    snapshotNotice(summary.fixture_status) && h("p", { role: "status" }, snapshotNotice(summary.fixture_status)),
                    h("button", { disabled: busy, onClick: () => showDetail(summary.id) }, "Show saved note"),
                    h("button", { disabled: busy, onClick: () => showDetail(summary.evidence_id) }, "Open linked receipt"),
                    (savedNote !== undefined || receipt) && h("button", { onClick: () => { invalidate(); setSavedNote(undefined); setReceipt(undefined); } }, "Hide detail"),
                    savedNote !== undefined && h("p", { class: "wk-case-note" }, savedNote)),
                witness && fragment(workbench.Observations(witness, qualified),
                    h("div", { class: "wk-case-coverage" },
                        h("strong", null, "Coverage"),
                        h("p", null,
                            witness.format === 'manuscript_docx' ? 'Manuscript DOCX' : witness.format,
                            " \u00B7 ",
                            witness.fixture.source_relative_path,
                            " \u00B7",
                            ' ',
                            "build ",
                            h("code", { title: witness.build.artifact_sha256 },
                                witness.build.artifact_sha256.slice(0, 12),
                                "\u2026"),
                            witness.build.declared_revision && fragment(" \u00B7 Declared revision ",
                                witness.build.declared_revision)),
                        !summary && !!note && h("p", null, note)),
                    receipt?.availability.status === 'unavailable' && h("p", { role: "status" }, caseReason[receipt.availability.reason]),
                    snapshotNotice(receipt?.fixture_status) && h("p", { role: "status" }, snapshotNotice(receipt?.fixture_status))),
                !summary && h("div", { class: "wk-review-controls" },
                    h("button", { type: "button", class: "wk-primary", "data-case-action": "accept", disabled: busy || !qualified || !fixture || !author.trim() || !note.trim(), onClick: accept }, "Accept this case"),
                    qualified && h("span", { class: "wk-badge wk-review-status" }, "Both observations recorded")),
                h("button", { class: "wk-link", "data-case-action": "edit", "aria-expanded": editing, onClick: () => setEditing(!editing) }, editing ? 'Close review details' : 'Review details'),
                editing && h("fieldset", { class: "wk-review-editor", disabled: busy },
                    h("legend", null, "Review details"),
                    h("label", null,
                        "Record index",
                        h("select", { "data-case-field": "index", value: index, onChange: e => {
                                closeDisclosure();
                                setIndex(e.currentTarget.value);
                                setRun('');
                                setRecord('');
                                setFixtureKey('');
                                setInputs(emptyInputs);
                                setAuthor('');
                                setNote('');
                            } }, members.map(item => h("option", { key: item.id, value: item.id }, item.name)))),
                    h("label", null,
                        "Witnessed run ID",
                        h("input", { "data-case-field": "run", value: run, onInput: e => { closeDisclosure(); setRun(e.currentTarget.value); } })),
                    h("button", { "data-case-action": "open", disabled: !recordId(run), onClick: showRun }, "Open witnessed receipt"),
                    witness && !summary && fragment(h("p", null,
                            "Check the expected inputs against the run of ",
                            h("code", null, witness.build.relative_path),
                            " for Manuscript DOCX."),
                        h("label", null,
                            "Indexed fixture",
                            h("select", { "data-case-field": "source", value: fixtureKey, onChange: e => { invalidate(); setFixtureKey(e.currentTarget.value); } },
                                h("option", { value: "" }, "Select a passage from context"),
                                sources.map(item => h("option", { value: item.key, key: item.key }, indexedSourceLabel(item))))),
                        field('build', 'Expected executable SHA-256'),
                        field('fixture', 'Expected fixture SHA-256'),
                        field('present', 'Expected present'),
                        field('absent', 'Expected absent'),
                        h("label", null,
                            "Recorded by",
                            h("input", { "data-case-field": "author", value: author, onInput: e => setAuthor(e.currentTarget.value) })),
                        h("label", null,
                            "Coverage note",
                            h("textarea", { "data-case-field": "note", value: note, onInput: e => setNote(e.currentTarget.value) })),
                        h("button", { "data-case-action": "qualify", disabled: !available || !fixture || !validSha(inputs.build) || !validSha(inputs.fixture) || !inputs.present || !inputs.absent, onClick: qualify }, "Check this case")),
                    h("label", null,
                        "Saved Decision ID",
                        h("input", { "data-case-field": "record", value: record, onInput: e => { closeDisclosure(); setRecord(e.currentTarget.value); } })),
                    h("button", { "data-case-action": "reopen", disabled: !recordId(record), onClick: reopen }, "Reopen saved Decision")),
                message && h("p", { role: "status", "data-case-status": true }, message)),
            workbench.Source(fixture ? member?.name + ' · ' + indexedSourceLabel(fixture) : 'Indexed case fixture', fixture ? h("p", null, fixture.title) : h("p", null, "Choose the fixture from indexed search results."), fragment(h("div", { class: "wk-source-actions" },
                    h("button", { disabled: !receipt, onClick: () => setInspect(!inspect) }, inspect ? 'Close receipt' : 'Open receipt'),
                    h("button", { onClick: () => fixture ? props.add(fixture) : props.search() }, "+ Add to context"),
                    h("button", { disabled: !fixture, onClick: () => fixture && props.update({ ...fixture, evidence: { ...fixture.evidence, pinned: !fixture.evidence.pinned } }) }, fixture?.evidence.pinned ? 'Unpin from brief' : 'Pin to brief')),
                inspect && witness && h("dl", { class: "wk-case-hashes" },
                    h("dt", null, "Tested build"),
                    h("dd", null,
                        witness.build.relative_path,
                        " \u00B7 ",
                        witness.build.artifact_sha256),
                    h("dt", null, "Fixture"),
                    h("dd", null,
                        witness.fixture.source_relative_path,
                        " \u00B7 ",
                        witness.fixture.content_sha256),
                    h("dt", null, "Output"),
                    h("dd", null,
                        witness.output.locator,
                        " \u00B7 ",
                        witness.output.content_sha256)))));
    }
    return CaseReview;
}
