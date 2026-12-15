// SPDX-License-Identifier: Apache-2.0
import type { CaseSelection, DispositionAction, ProjectDispositionOutcome } from '../../../contracts-gen/i3';
import type { TrailQueryOutcome } from '../../../contracts-gen/workbench_reads';
import { caseReason, missingCaseAcceptInputs, missingCaseCheckInputs, reviewedCase, witnessedFormat,
    witnessedRunPage, type CaseTrailBinding, type ReviewedInputs } from './caseReview';
import type { ContextItem } from './composeDraft';
import { contextAction, removedSource } from './contextList';
import { dispositionMessage, recordId, snapshotNotice } from './disposition';
import { indexedSourceLabel } from './roleReview';
import { checkReviewSave, renderReviewFeedback, reviewMissingInputs, saveProjectReview, useReviewInputFocus, useReviewAdmission, reviewSaveAction, useReviewWork, type ReviewFeedback, type ReviewHost, type SaveAttempt } from './reviewHost';
type Run = Extract<ProjectDispositionOutcome, {
    status: 'case_run_detail';
}>;
type Summary = Extract<ProjectDispositionOutcome, {
    status: 'case_found';
}>;
const emptyInputs: ReviewedInputs = { build: '', fixture: '', present: '', absent: '' };
function outcomeText(result: ProjectDispositionOutcome): ReviewFeedback {
    if (result.status === 'case_unavailable')
        return caseReason[result.reason];
    if (result.status === 'recording_off')
        return { recordingOff: 'Recording is off for Decision records.' };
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
        active?: boolean;
        // A host binds this to an admitted recorded session and trail_query read.
        witnessedRuns?: {
            session: string;
            index?: string;
            admitted?: boolean;
            read(binding: CaseTrailBinding, cursor?: string): Promise<TrailQueryOutcome>;
        };
        search(): void;
        openRecord?(id: string): void;
        report(value: N | undefined): void;
        add(item: ContextItem): boolean;
        update(item: ContextItem): void;
    }): N {
        const { project } = props;
        const members = composerIndexes(project).filter(member => !props.witnessedRuns?.index || member.id === props.witnessedRuns.index);
        const [index, setIndex] = useState(members[0]?.id ?? '');
        const [run, setRun] = useState(''), [record, setRecord] = useState('');
        const listGeneration = useRef(0);
        const [list, setList] = useState<ReturnType<typeof witnessedRunPage>>();
        const [listing, setListing] = useState(false), [listProblem, setListProblem] = useState('');
        const listScope = (() => {
            if (!props.witnessedRuns || props.witnessedRuns.admitted === false || !members.some(member => member.id === index)) return;
            try { return JSON.stringify(projectSelection(project, [index])); }
            catch { return; }
        })();
        const [receipt, setReceipt] = useState<Run>(), [summary, setSummary] = useState<Summary>();
        const [savedNote, setSavedNote] = useState<string>();
        const [inputs, setInputs] = useState<ReviewedInputs>(emptyInputs);
        const [fixtureKey, setFixtureKey] = useState('');
        const [qualified, setQualified] = useState<{
            selection: CaseSelection;
            inputs: ReviewedInputs;
        }>();
        const [author, setAuthor] = useState(''), [note, setNote] = useState('');
        const [busy, setBusy] = useState(false), [message, setMessage] = useState<ReviewFeedback>('');
        const [editing, setEditing] = useState(true), [inspect, setInspect] = useState(false);
        const generation = useRef(0), attempt = useRef<SaveAttempt['current']>();
        const saveAction = reviewSaveAction(host, project, index, attempt);
        const hasDraft = !!(author.trim() || note.trim() || fixtureKey || Object.values(inputs).some(Boolean));
        useReviewWork(host, !!attempt.current?.recovery || busy || (!savedNote && hasDraft));
        const sources = props.items.filter(item => {
            const origin = item.evidence.origin;
            return !item.evidence.removed && 'index_id' in origin && origin.index_id === index && origin.project_ids.includes(project.id);
        });
        const fixture = sources.find(item => item.key === fixtureKey);
        const card = props.items.find(item => item.key === fixtureKey), inContext = contextAction(card?.evidence);
        const origin = fixture?.evidence.origin;
        const fixtureOrigin = origin && 'index_id' in origin ? origin : undefined;
        const focusInput = useReviewInputFocus(host.hooks, 'data-case-field', editing, () => setEditing(true));
        const checkMissing = missingCaseCheckInputs(inputs, receipt?.availability.status === 'qualified', !!fixtureOrigin);
        const acceptMissing = missingCaseAcceptInputs(!!qualified, !!fixtureOrigin, author, note);
        // Before a receipt opens, the run picker is the entry point to the other case fields.
        const acceptGuidance = receipt
            ? acceptMissing.map(input => input.field === 'qualify' ? checkMissing[0] ?? input : input)
                .filter((input, i, all) => all.findIndex(other => other.field === input.field) === i)
            : checkMissing.filter(input => input.field === 'run');
        const focusCaseInput = (button: HTMLButtonElement, field: string) =>
            focusInput(button, field === 'run' && props.witnessedRuns && !listScope ? 'index' : field);

        function closeList() {
            listGeneration.current++;
            setList(undefined);
            setListing(false);
            setListProblem('');
        }

        useLayoutEffect(() => {
            closeList();
            closeDisclosure();
            setRun('');
            return () => { listGeneration.current++; };
        }, [project.id, index, listScope, props.witnessedRuns?.session]);

        useLayoutEffect(() => {
            if (props.active === false) {
                listGeneration.current++;
                setListing(false);
                if (!attempt.current?.recovery) {
                    generation.current++;
                    setBusy(false);
                }
            }
        }, [props.active]);

        async function listRuns(cursor?: string) {
            const source = props.witnessedRuns;
            if (!source || !listScope || listing || props.active === false) return;
            const ticket = ++listGeneration.current;
            setListing(true);
            setListProblem('');
            try {
                const binding = { project: project.id, index, session: source.session };
                const outcome = await source.read(binding, cursor);
                if (ticket !== listGeneration.current) return;
                const page = witnessedRunPage(outcome, binding);
                setList(previous => {
                    if (!cursor || !previous) return page;
                    const runs = new Map(previous.runs.map(run => [run.id, run]));
                    page.runs.forEach(run => runs.set(run.id, run));
                    return { ...page, runs: [...runs.values()], incomplete: previous.incomplete || page.incomplete };
                });
            } catch (error) {
                if (ticket === listGeneration.current) {
                    setListProblem(dispositionMessage(error instanceof Error ? error.message : 'Could not read witnessed runs.'));
                }
            } finally {
                if (ticket === listGeneration.current) setListing(false);
            }
        }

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
                closeList();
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
        useReviewAdmission(host, project, attempt, () => {
            closeList(); closeDisclosure();
            setRun(''); setRecord(''); setEditing(true);
            if (!members.some(member => member.id === index)) setIndex('');
        });
        function call(id: string, request: DispositionAction) {
            return projectDisposition(project.id, { selection: projectSelection(project, [index]), index_id: index, id, request });
        }
        async function perform(work: (live: () => boolean) => Promise<void>, target = index) {
            if (busy || !target)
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
        function showRun(id: string) {
            if (!recordId(id)) return;
            closeDisclosure();
            setRun(id);
            setEditing(true);
            void perform(async (live) => {
                const result = await call(id, { action: 'read_case_run', run_id: id });
                if (!live())
                    return;
                if (result.status === 'case_run_detail' && result.run_id === id)
                    setReceipt(result);
                else
                    setMessage(outcomeText(result));
            });
        }
        function qualify() {
            if (checkMissing.length || !receipt || !fixtureOrigin)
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
            if (saveAction.disabled) return;
            const recovery = attempt.current?.recovery;
            if (saveAction.check && recovery) {
                void perform(async live => {
                    const observed = await checkReviewSave(host, project, attempt);
                    if (!live()) return;
                    if (observed?.status === 'case_found') {
                        setRecord(observed.id);
                        setSummary(observed);
                        setMessage('The decision is saved in Records.');
                    } else setMessage('The decision was not found in Records. You can try saving again.');
                }, recovery.index);
                return;
            }
            if (acceptMissing.length || !qualified || !receipt || !fixtureOrigin)
                return;
            const request = { action: 'accept_case', run_id: run, case: qualified.selection, author: author.trim(), text: note.trim() } as const;
            void perform(async (live) => {
                const result = await saveProjectReview(host, project, index, request, attempt);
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
                    h("strong", null, "Typed receipt \u00B7 Word document (DOCX)"),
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
        const member = members.find(value => value.id === index);
        const field = (key: keyof ReviewedInputs, label: string) => h("label", null,
            label,
            h("input", { "data-case-field": key, value: inputs[key], onInput: e => { invalidate(); setInputs({ ...inputs, [key]: e.currentTarget.value }); } }));
        return fragment(h("section", { class: "wk-card wk-review wk-case", "aria-label": "Witnessed case" },
                h("div", { class: "wk-eyebrow" },
                    summary ? 'Saved Decision' : 'Review note',
                    witness ? ' · Witnessed run' : ''),
                h("h2", null, witness ? witnessedFormat(witness.format) + ' · ' + witness.fixture.source_relative_path.split('/').at(-1) : 'Review a witnessed test case'),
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
                            witnessedFormat(witness.format),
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
                    h("button", { type: "button", class: "wk-primary", "data-case-action": "accept", disabled: busy || saveAction.disabled || (!saveAction.check && acceptMissing.length > 0), onClick: accept },
                        saveAction.check ? "Check Records" : "Accept this case"),
                    qualified && h("span", { class: "wk-badge wk-review-status" }, "Both observations recorded")),
                recordId(record) && props.openRecord && (summary || (typeof message === 'string' && message.startsWith('Case accepted')))
                    && h("button", { type: "button", onClick: () => props.openRecord!(record) }, "Open saved decision"),
                !summary && reviewMissingInputs(h, acceptGuidance, focusCaseInput, busy),
                h("button", { class: "wk-link", "data-case-action": "edit", "aria-expanded": editing, onClick: () => { if (editing) closeList(); setEditing(!editing); } }, editing ? 'Close review details' : 'Review details'),
                editing && h("fieldset", { class: "wk-review-editor", disabled: busy },
                    h("legend", null, "Review details"),
                    h("label", null,
                        "Save under",
                        h("select", { "data-case-field": "index", value: index, onChange: e => {
                                closeDisclosure();
                                setIndex(e.currentTarget.value);
                                setRun('');
                                setRecord('');
                                setFixtureKey('');
                                setInputs(emptyInputs);
                                setAuthor('');
                                setNote('');
                            } }, !index && h("option", { value: "", disabled: true }, "Choose a folder"),
                            members.map(item => h("option", { key: item.id, value: item.id }, item.name)))),
                    props.witnessedRuns ? fragment(
                        h('button', { type: 'button', 'data-case-field': list?.runs.length ? undefined : 'run',
                            disabled: listing || !listScope, onClick: () => void listRuns() }, 'Find witnessed runs'),
                        !listScope && h('p', null, props.witnessedRuns.admitted === false
                            ? 'Choose a current recorded session.' : 'Choose an available folder to read witnessed runs.'),
                        listing && h('p', { role: 'status', tabIndex: -1,
                            'data-case-field': list?.runs.length ? undefined : 'run' }, 'Finding witnessed runs…'),
                        listProblem && h('p', { role: 'alert' }, listProblem),
                        list && h('section', { 'aria-label': 'Witnessed runs' },
                            list.incomplete && h('p', null, 'Some activity is unavailable in the current scope.'),
                            list.runs.length > 0 ? h('ul', null, list.runs.map((choice, position) => {
                                const date = new Date(choice.observedAt);
                                const time = Number.isFinite(date.valueOf()) ? date.toLocaleString() : 'Date unavailable';
                                const availability = run === choice.id && receipt
                                    ? (receipt.availability.status === 'qualified' ? 'Receipt available' : 'Receipt unavailable')
                                    : 'Recorded';
                                return h('li', { key: choice.id }, h('button', { type: 'button',
                                    'data-case-field': position === 0 ? 'run' : undefined,
                                    'aria-pressed': run === choice.id, onClick: () => showRun(choice.id) },
                                time + ' · ' + choice.fixture), h('span', null, ' · ' + choice.format + ' · ' + availability));
                            })) : !listing && !list.next && h('p', null,
                                'No witnessed runs were found in this session. Return to the run that recorded the evidence, or open a saved case decision from Records.'),
                            list.next && h('button', { type: 'button', disabled: listing,
                                onClick: () => void listRuns(list.next ?? undefined) }, 'Show more witnessed runs')),
                        (listing || list || listProblem) && h('button', { type: 'button', onClick: closeList }, 'Close witnessed runs')
                    ) : fragment(
                        h("label", null, "Witnessed run ID",
                            h("input", { "data-case-field": "run", value: run,
                                onInput: e => { closeDisclosure(); setRun(e.currentTarget.value); } })),
                        h("button", { "data-case-action": "open", disabled: !recordId(run),
                            onClick: () => showRun(run) }, "Open witnessed receipt")),
                    (witness || hasDraft) && !summary && fragment(witness && h("p", null,
                            "Check the expected inputs against the run of ",
                            h("code", null, witness.build.relative_path),
                            " for ", witnessedFormat(witness.format), "."),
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
                        h("button", { "data-case-action": "qualify", "data-case-field": "qualify", disabled: checkMissing.length > 0, onClick: qualify }, "Check this case"),
                        reviewMissingInputs(h, checkMissing, focusCaseInput, busy)),
                    !props.openRecord && fragment(
                        h("label", null, "Saved Decision ID",
                            h("input", { "data-case-field": "record", value: record, onInput: e => { closeDisclosure(); setRecord(e.currentTarget.value); } })),
                        h("button", { "data-case-action": "reopen", disabled: !recordId(record), onClick: reopen }, "Reopen saved Decision"))),
                renderReviewFeedback(host, message || saveAction.notice, { 'data-case-status': true })),
            workbench.Source(fixture ? member?.name + ' · ' + indexedSourceLabel(fixture) : 'Indexed case fixture', fixture ? h("p", null, fixture.title) : h("p", null, card?.evidence.removed ? removedSource(card) : "Choose the fixture from indexed search results."), fragment(h("div", { class: "wk-source-actions" },
                    h("button", { disabled: !receipt, onClick: () => setInspect(!inspect) }, inspect ? 'Close receipt' : 'Open receipt'),
                    h("button", { onClick: () => card ? props.add(card) : props.search() }, inContext.label),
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
