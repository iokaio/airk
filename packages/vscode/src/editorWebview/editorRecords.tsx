// SPDX-License-Identifier: Apache-2.0
import { useLayoutEffect, useMemo, useRef, useState } from 'preact/hooks';
import { RecipeImportPreview, RecordsPage, recipeImportClasses, recipeImportItems, recipeImportLabels, recipeImportPlan, type RecipeImportClass, type RecordsHost } from '../../../admin/src/RecordsPage';
import { RecordedActivity } from '../../../admin/src/RecordedActivity';
import { admittedReviewItems, findListedRecord, readRecordsPage, readSelectedRecord, recordScope, type KnownSpace, type RecordDisplay, type RecordRead } from '../../../admin/src/recordReads';
import { browserId, type ContextItem } from '../../../ui/src/workbench/composeDraft';
import { caseReason } from '../../../ui/src/workbench/caseReview';
import type { TurnReport } from '../../../ui/src/workbench/runReview';
import type { SearchState } from '../workbench/contracts';
import type { ReviewProject } from '../workbench/reviewIntents';
import { EditorReview, editorReviewHost, reviewKey, reviewTitle, type ReviewView } from './editorReviews';

type Send = (message: Record<string, unknown>) => void;
const reviewChoices = [
  ['Review a change against its evidence', { page: 'run', flow: 'patch' }],
  ['Check expected output', { page: 'run', flow: 'worksheet' }],
  ['Check a recorded run’s result', { page: 'run', flow: 'hold' }],
  ['Review a witnessed test case', { page: 'case' }],
  ['Compare two options and record a decision', { page: 'editorial', flow: 'architecture', step: 'draft' }],
  ['Review documentation wording', { page: 'editorial', flow: 'wording', step: 'draft' }],
] as const satisfies readonly (readonly [string, ReviewView])[];

export function EditorRecords({ project, destination, items, send, search, showItem, records, navigation, offline,
  transferNotice, importRecovery, report }: {
  project: ReviewProject; destination: string; items: ContextItem[]; send: Send; search(): void; records(): void;
  /** Opens Context at this item. */
  showItem(key: string): void;
  navigation?: SearchState['navigation'];
  offline: boolean; transferNotice?: string; importRecovery?: string; report?: TurnReport;
}) {
  const [selected, select] = useState<string>();
  const [review, setReview] = useState<ReviewView>();
  const [visitedReviews, visitReview] = useState<Record<string, ReviewView>>({});
  const work = useRef(new Set<object>());
  const reviewWork = useMemo(() => (form: object, pending: boolean) => {
    if (pending) work.current.add(form);
    else work.current.delete(form);
    send({ type: 'review.work-state', project: project.id, dirty: work.current.size > 0 });
  }, [project.id]);
  const [reviewOpen, showReview] = useState(false);
  const [changes, setChanges] = useState(0);
  const changed = () => setChanges(value => value + 1);
  const [owner, setOwner] = useState('');
  const [recordType, setRecordType] = useState<{ type: 'change_report' | 'decision'; sequence: number }>();
  const helpReview = navigation?.review;
  useLayoutEffect(() => {
    if (helpReview === 'review-architecture') openReview(reviewChoices[4][1]);
    if (helpReview === 'review-change') openReview(reviewChoices[0][1]);
    if (helpReview === 'review-case') openReview(reviewChoices[3][1]);
    if (helpReview === 'review-wording') openReview(reviewChoices[5][1]);
  }, [navigation?.sequence]);
  const active = destination === 'records' || destination === 'activity';
  const current = useRef(active);
  current.current = active && !offline;
  const draftItems = admittedReviewItems(project, items);
  const draft = useRef(draftItems);
  draft.current = draftItems;
  const views = useMemo(() => editorReviewHost(project, () => draft.current, message => send({ ...message })), [project.binding, project.id]);
  useLayoutEffect(views.listen, [views]);

  const request = useMemo(() => {
    const pending = new Map<string, (message: { result?: unknown; error?: string }) => void>();
    const listen = ({ data }: MessageEvent) => {
      if (data?.type === 'records.result') pending.get(data.ticket)?.(data);
    };
    return {
      listen() {
        window.addEventListener('message', listen);
        return () => {
          window.removeEventListener('message', listen);
          for (const resolve of pending.values()) resolve({ error: 'Records closed. Open the page again.' });
          pending.clear();
        };
      },
      call<T>(message: Record<string, unknown>): Promise<T> {
        if (!current.current) return Promise.reject(Error('Open Records or Activity and try again.'));
        return new Promise((resolve, reject) => {
          const ticket = browserId();
          // A person answers these in VS Code's own dialogs. The extension limits the rest of the work and always replies.
          const waitsForPerson = message.type === 'records.save' || message.type === 'records.recipes';
          const timer = waitsForPerson ? undefined
            : window.setTimeout(() => pending.get(ticket)?.({ error: 'AIRK did not reply. Try again.' }), 35000);
          pending.set(ticket, reply => {
            pending.delete(ticket);
            window.clearTimeout(timer);
            if (reply.error) reject(Error(reply.error));
            else resolve(reply.result as T);
          });
          send({ ...message, scope: project.binding, project: project.id, ticket });
        });
      },
    };
  }, [project.binding, project.id]);
  useLayoutEffect(request.listen, [request]);
  const space = useMemo<KnownSpace>(() => ({
    ...project, state: 'catalogued', truncated: false,
    members: project.members.map(member => ({ ...member, state: 'catalogued' })),
  }), [JSON.stringify(project)]);
  const read: RecordRead = (_project, indexes, tool, args) => request.call({ type: 'records.read', indexes, tool, args });

  function openReview(view: ReviewView) {
    setOwner('');
    const key = reviewKey(view), prior = visitedReviews[key];
    const next = view.page === 'editorial' && prior?.page === 'editorial' && prior.step === 'decision' ? prior : view;
    setReview(next);
    visitReview(previous => ({ ...previous, [key]: next }));
    showReview(true);
  }

  function renderReview(view: ReviewView, visible = true) {
    return <EditorReview key={reviewKey(view)} reviewWork={reviewWork}
      view={view} project={project} items={draftItems} send={message => send({ ...message })} search={search}
      visible={visible} offline={offline} report={report} witness={{ project: space, read }} owner={setOwner}
      onSaved={changed} openRecord={id => { showReview(false); select(id); records(); }} activity={() => {}}
      findDecisions={() => {
        setRecordType(previous => ({ type: 'decision', sequence: (previous?.sequence ?? 0) + 1 }));
        showReview(false);
        select(undefined);
        records();
      }}
      next={() => { if (view.page === 'editorial') openReview({ ...view, step: 'decision' }); }}
      add={item => {
        const retained = items.find(row => row.key === item.key);
        if (!retained) return false;
        if (retained.evidence.removed) send({ type: 'composer.item', id: item.key, action: 'restore' });
        showItem(item.key);
        return true;
      }}
      update={item => send({ type: 'composer.item', id: item.key, action: item.evidence.removed ? 'remove' : 'pin' })} />;
  }

  const admission = recordScope(space);
  const [recipeNotice, setRecipeNotice] = useState('');
  const [importOpen, showImport] = useState(false);
  useLayoutEffect(() => { setRecipeNotice(''); }, [admission]);
  useLayoutEffect(() => { if (importRecovery) showImport(true); }, [importRecovery]);
  async function recipe() {
    setRecipeNotice('');
    try { await request.call({ type: 'records.recipes' }).finally(changed); }
    catch (error) {
      if (current.current) setRecipeNotice(error instanceof Error ? error.message : 'AIRK could not open the recipe action.');
    }
  }
  const host: RecordsHost = {
    list: (filters, cursor) => readRecordsPage(space, filters, cursor, read, 'full_text'),
    find: (id, current, firstPage) => findListedRecord(cursor => readRecordsPage(space, {}, cursor, read, 'full_text'), id, current, firstPage),
    detail: (address, retain) => readSelectedRecord(address, retain, ({ indexId, ref }) =>
      read(space, [indexId], 'read_work', { view: 'detail', ref })),
    exportDocument: exportRequest => request.call({ type: 'records.copy', exportRequest }),
    copy: text => navigator.clipboard.writeText(text),
    canOpenReceipt: record => record.ref.class === 'review_note',
    async openCitation(record, citation) {
      await views.call(record.indexId, record.ref.id, { action: 'open_source', record: citation });
    },
    async receipt(record, caseId, current) {
      const { indexId, ref } = record;
      if (!caseId) {
        const summary = await views.call(indexId, ref.id, { action: 'reopen' });
        if (summary.status === 'found') return summary;
        throw Error(summary.status === 'expired' ? 'This saved decision has expired.' : 'The saved decision receipt is unavailable.');
      }
      const summary = await views.call(indexId, ref.id, { action: 'reopen_case' });
      if (summary.status === 'case_unavailable') throw Error(caseReason[summary.reason]);
      if (summary.status !== 'case_found') throw Error('The original case receipt is unavailable.');
      if (!current()) throw Error('Open the saved decision again to read its receipt.');
      const receipt = await views.call(indexId, ref.id, { action: 'read_case_detail', record: summary.evidence_id });
      if (receipt.status === 'case_unavailable') throw Error(caseReason[receipt.reason]);
      if (receipt.status !== 'case_run_detail' || receipt.receipt.case_id !== caseId) throw Error('The original case receipt does not match this decision.');
      return receipt;
    },
    transfer: record => <RecordExport record={record} call={request.call} notice={transferNotice}/>,
  };
  return <div class="wk-record-work" hidden={!active}>
    <fieldset class="wk-record-controls" disabled={offline}>
    <div hidden={destination !== 'records' || reviewOpen}>
      {recipeNotice && <p role="alert">{recipeNotice}</p>}
      <RecordsPage project={space} changes={changes} visible={destination === 'records' && !reviewOpen} paused={offline} bookmark={selected} open={select} host={host} statusNotice={transferNotice}
        dismissNotice={() => void request.call({ type: 'records.dismiss-transfer' }).catch(() => {})}
        decision={opened => renderReview({ page: 'records' }, opened)}
        actions={<>
          <button type="button" onClick={() => showImport(true)}>Import records…</button>
          <button type="button" onClick={() => void recipe()}>Saved searches and workflow guides…</button>
        </>}
        typeRequest={recordType} reviewLauncher={<details><summary>New review</summary><div class="wb-actions">
          {reviewChoices.map(([label, view]) => <button key={label} type="button" onClick={() => openReview(view)}>{label}</button>)}
        </div></details>}>
        {(importOpen || importRecovery) && <RecordImport project={space} recovery={importRecovery}
          call={request.call} onWritten={changed} close={() => showImport(false)}/>}
      </RecordsPage>
    </div>
    <div hidden={destination !== 'activity' || reviewOpen}>
      <div class="wb-actions">
        <button type="button" onClick={() => {
          setRecordType(previous => ({ type: 'change_report', sequence: (previous?.sequence ?? 0) + 1 }));
          select(undefined);
          records();
        }}>Saved change reviews</button>
        <button type="button" onClick={() => openReview({ page: 'run', flow: 'patch' })}>New change review</button>
        <button type="button" class="wk-link" onClick={() => send({ type: 'management.open', screen: 'records' })}>Record settings</button>
      </div>
      <RecordedActivity project={space} visible={destination === 'activity' && !reviewOpen} paused={offline} readTool={read}/>
    </div>
    {Object.entries(visitedReviews).map(([key, view]) => {
      const showing = active && reviewOpen && review === view;
      return <section key={key} class="wk-review-work" aria-label={reviewTitle(view).page} hidden={!showing}>
        <button type="button" onClick={() => showReview(false)}>Back to {destination === 'activity' ? 'Activity' : 'Records'}</button>
        {showing && owner && <p>{owner}</p>}
        {renderReview(view, showing)}
      </section>;
    })}
    </fieldset>
  </div>;
}

type RecordCall = <T>(payload: Record<string, unknown>) => Promise<T>;

function RecordImport({ project, recovery, call, onWritten, close }: { project: KnownSpace; recovery?: string; call: RecordCall; onWritten(): void; close(): void }) {
  const folders = project.members.filter(member => member.roots.length && member.roots.every(root => !root.missing));
  const [index, select] = useState(recovery ?? '');
  const [classes, setClasses] = useState<readonly RecipeImportClass[]>(recipeImportClasses);
  const [preview, setPreview] = useState<ReturnType<typeof recipeImportPlan>>();
  const [file, setFile] = useState<{ name: string; bundle: string }>();
  const [outcomes, setOutcomes] = useState<ReturnType<typeof recipeImportItems>>([]);
  const [phase, setPhase] = useState<'preview' | 'apply' | 'check' | 'unconfirmed' | undefined>(recovery ? 'unconfirmed' : undefined);
  const [problem, setProblem] = useState('');
  const generation = useRef(0);
  useLayoutEffect(() => () => { generation.current++; }, []);
  const folder = folders.find(folder => folder.id === index);
  const folderScope = folder && JSON.stringify([project.namespace, folder.roots.map(root => JSON.stringify([root.id, root.path])).sort()]);
  const [selectedScope, retainScope] = useState(recovery ? folderScope : undefined);
  useLayoutEffect(() => {
    if (!index || (folder && (!selectedScope || selectedScope === folderScope))) return;
    generation.current++;
    setPreview(undefined);
    setFile(undefined);
    setOutcomes([]);
    setPhase(undefined);
    setProblem('Check Records in the original folder before importing that file again.');
    select('');
    retainScope(undefined);
  }, [index, folderScope, selectedScope]);
  const locked = phase !== undefined;
  async function review(file: File) {
    const ticket = ++generation.current;
    setPhase('preview');
    retainScope(folderScope);
    setFile(undefined);
    setPreview(undefined);
    setOutcomes([]);
    setProblem('');
    try {
      if (file.size > 60 * 1024) throw Error('Choose a recipe bundle of at most 60 KiB.');
      const bytes = await file.arrayBuffer();
      if (ticket !== generation.current) return;
      const bundle = new TextDecoder('utf-8', { fatal: true }).decode(bytes);
      const reply = await call<{ plan: unknown }>({ type: 'records.import.preview', index, bundle, classes });
      if (ticket !== generation.current) return;
      setFile({ name: file.name, bundle });
      setPreview(recipeImportPlan(bundle, reply.plan));
    } catch (error) {
      if (ticket === generation.current) setProblem(error instanceof Error ? error.message : 'AIRK could not review this file.');
    } finally {
      if (ticket === generation.current) setPhase(undefined);
    }
  }
  async function apply() {
    if (!file || locked) return;
    const ticket = ++generation.current;
    setPhase('apply');
    setPreview(undefined);
    setProblem('');
    try {
      const reply = await call<{ result: unknown }>({ type: 'records.import.apply', index }).finally(onWritten);
      if (ticket !== generation.current) return;
      setOutcomes(recipeImportItems(file.bundle, reply.result));
      setPhase(undefined);
    } catch {
      if (ticket !== generation.current) return;
      setProblem('AIRK could not confirm the import. Check saved records before importing again.');
      setPhase('unconfirmed');
    }
  }
  async function check() {
    if (!index || phase !== 'unconfirmed') return;
    const ticket = ++generation.current;
    setPhase('check');
    setProblem('');
    try {
      const reply = await call<{ plan: unknown; bundle?: string }>({ type: 'records.import.check', index });
      if (ticket !== generation.current) return;
      const bundle = reply.bundle ?? file?.bundle;
      if (!bundle) throw Error('AIRK could not read the original bundle.');
      setFile({ name: file?.name ?? 'Originally reviewed bundle', bundle });
      setPreview(recipeImportPlan(bundle, reply.plan));
      setPhase(undefined);
    } catch (error) {
      if (ticket !== generation.current) return;
      setProblem(error instanceof Error ? error.message : 'AIRK could not check which records were imported.');
      setPhase('unconfirmed');
    }
  }
  function reset() {
    setProblem('');
    setPreview(undefined);
    setFile(undefined);
    setOutcomes([]);
    retainScope(undefined);
    if (index) void call({ type: 'records.import.cancel', index }).catch(() => {});
  }
  function cancel() {
    generation.current++;
    reset();
    close();
  }
  return <section class="wb-search" aria-label="Import records">
    <h3>Import records</h3>
    <div class="wb-lookup">
      <label>Destination folder
        <select value={index} disabled={locked} onChange={event => { reset(); select(event.currentTarget.value); }}>
          <option value="">Choose a folder</option>
          {folders.map(folder => <option key={folder.id} value={folder.id}>{folder.name}</option>)}
        </select>
      </label>
    </div>
    <fieldset disabled={locked}>
      <legend>Record type</legend>
      {recipeImportClasses.map(kind => <label key={kind}><input type="checkbox" checked={classes.includes(kind)}
        onChange={event => {
          reset();
          setClasses(event.currentTarget.checked ? [...classes, kind] : classes.filter(value => value !== kind));
        }}/>{kind === 'saved_query' ? 'Saved searches' : 'Workflow guides'}</label>)}
    </fieldset>
    <input type="file" aria-label="Choose file" accept=".json,application/json" disabled={!folder || !classes.length || locked}
      onChange={event => {
        const file = event.currentTarget.files?.[0];
        event.currentTarget.value = '';
        if (file) void review(file);
      }}/>
    {phase === 'preview' && <p role="status">Reviewing the selected file…</p>}
    {phase === 'apply' && <p role="status">Importing reviewed items…</p>}
    {phase === 'check' && <p role="status">Checking saved records…</p>}
    {problem && <p role="alert">{problem}</p>}
    {phase === 'unconfirmed' && <button type="button" onClick={() => void check()}>Check saved records</button>}
    {preview && file && folder && <RecipeImportPreview plan={preview} filename={file.name} folder={folder.name}
      disabled={locked} apply={() => void apply()} cancel={cancel}/>}
    {outcomes.length > 0 && <ul aria-label="Import outcomes">{outcomes.map((item, position) => <li key={position}>
      {item.title} · {recipeImportLabels[item.outcome] ?? 'Import status unavailable'}
    </li>)}</ul>}
    {!preview && (phase === undefined || phase === 'preview') && <button type="button" onClick={cancel}>Cancel</button>}
  </section>;
}

type ExportReview = { title: string; omitted: number[] };
function RecordExport({ record, call, notice }: { record: RecordDisplay; call<T>(payload: Record<string, unknown>): Promise<T>; notice?: string }) {
  const [review, setReview] = useState<ExportReview>();
  const [message, setMessage] = useState('');
  const [error, setError] = useState(false);
  const [busy, setBusy] = useState(false);
  useLayoutEffect(() => () => { void call({ type: 'records.cancel-transfer' }).catch(() => {}); }, [record.indexId, record.ref.id]);
  // Records already shows this result above the list, with its own Dismiss.
  useLayoutEffect(() => { if (notice && notice === message) setMessage(''); }, [notice, message]);
  async function perform(save: boolean) {
    setBusy(true);
    setError(false);
    setMessage('');
    setReview(undefined);
    const recordAddress = { index: record.indexId, id: record.ref.id, class: record.ref.class };
    try {
      if (save) {
        const file = await call<string | null>({ type: 'records.save', record: recordAddress });
        if (file) setMessage('Export saved to ' + file + '.');
      } else setReview(await call<ExportReview>({ type: 'records.preview', record: recordAddress }));
    } catch (problem) {
      setError(true);
      setMessage(problem instanceof Error ? problem.message : 'AIRK could not export this record.');
    } finally { setBusy(false); }
  }
  return <section aria-label="Export record">
    <h3>Export record</h3>
    {busy && <p role="status">Checking the record export…</p>}
    {message && <div class="wb-actions"><p role={error ? 'alert' : 'status'}>{message}</p>
      <button type="button" onClick={() => {
        setMessage('');
        void call({ type: 'records.dismiss-transfer' }).catch(() => {});
      }}>Dismiss</button>
    </div>}
    {review ? <>
      <p>{review.title || record.title}</p>
      <p>Citations omitted {review.omitted.length}</p>
      {review.omitted.length > 0 && <ul aria-label="Citations excluded from the export">
        {review.omitted.map(ordinal => <li key={ordinal}>Citation {ordinal} · Outside the selected folders</li>)}
      </ul>}
      <button type="button" disabled={busy} onClick={() => void perform(true)}>Save record</button>
    </> : <button type="button" disabled={busy} onClick={() => void perform(false)}>{error ? 'Review record again' : 'Review record export'}</button>}
  </section>;
}
