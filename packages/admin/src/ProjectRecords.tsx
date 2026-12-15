// SPDX-License-Identifier: Apache-2.0
import type { JSX } from 'preact';
import { useLayoutEffect, useRef, useState } from 'preact/hooks';
import type { WorkbenchExportPage } from '../../contracts-gen/i3';
import type { ProjectWorkList, WorkReadClass } from '../../contracts-gen/workbench_reads';
import { browserPath } from './browserRoutes';
import { currentSession } from './session';
import { retainedExportDocument } from './WorkbenchExportControls';
import { workbenchReadProblem, workbenchPresentation as ui } from './WorkbenchPresentation';
import { array, fields, string } from '../../ui/src/workbench/search';
import { readPlanFacts } from '../../ui/src/workbench/recipes';
import { WorkbenchRecordTransfer } from './WorkbenchRecordTransfer';
import { WorkbenchRecipes } from './WorkbenchRecipes';
import { ProjectDispositions, projectDisposition } from './ProjectDispositions';
import { projectSelection } from './projectSpace';
import type { ProjectDispositionOutcome } from '../../contracts-gen/i3';
import type { ContextItem } from '../../ui/src/workbench/composeDraft';
import { caseReason } from '../../ui/src/workbench/caseReview';
import { browseRecords, findBookmarkedRecord, RECORD_CLASSES, readRecordBody, savedDecisions,
  type KnownSpace, type RecordAddress, type RecordBrowsePage, type RecordDisplay } from './recordBrowser';

const keyOf = ({ indexId, ref }: RecordAddress) => [indexId, ref.class, ref.id].join('/');
const className = (record: RecordDisplay) => RECORD_CLASSES.find(([key]) => key === record.ref.class)?.[1] ?? 'Saved record';
const folderName = (project: KnownSpace, record: RecordDisplay) => project.members.find(member => member.id === record.indexId)?.name;
const dateLabel = (value: number) => new Date(value).toLocaleString();

function savedText(saved: Record<string, unknown>, kind: WorkReadClass): string {
  const inputs = fields(fields(saved.recipe).inputs);
  switch (kind) {
    case 'saved_query': return ['Search ' + string(inputs.query), string(inputs.path_prefix) && 'Within ' + string(inputs.path_prefix),
      string(inputs.exclude_path_prefix) && 'Skip ' + string(inputs.exclude_path_prefix)].filter(Boolean).join('\n');
    case 'reusable_read_plan': return readPlanFacts(inputs).steps.map((step, position) => (position + 1) + '. ' + step).join('\n');
    case 'change_report': return [
      ['Requested work', saved.requested], ['Changes', saved.changes], ['Evidence', saved.evidence],
      ['Rationale', saved.rationale], ['Decision owner', saved.decided_by], ['Remaining work', saved.remaining],
    ].flatMap(([label, values]) => {
      const statements = array(values).map(row => string(fields(row).text)).filter(Boolean);
      return statements.length ? [label + '\n' + statements.join('\n')] : [];
    }).join('\n\n');
    case 'activity': return array(saved.witnesses).length + ' recorded references';
    default: return string(saved.excerpt ?? saved.text);
  }
}

type Detail = { saved?: Record<string, unknown>; retained?: WorkbenchExportPage; savedAt?: number; problem?: string };
function SelectedRecord({ project, record, detail, close, retry }: {
  project: KnownSpace; record: RecordDisplay; detail?: Detail; close: () => void; retry: () => void;
}): JSX.Element {
  const [receipt, setReceipt] = useState<Extract<ProjectDispositionOutcome, { status: 'case_run_detail' }>>();
  const [receiptOpen, setReceiptOpen] = useState(false);
  const [receiptProblem, setReceiptProblem] = useState('');
  const receiptTicket = useRef(0);
  useLayoutEffect(() => () => { receiptTicket.current++; }, [project, record]);
  const [exporting, setExporting] = useState(false);
  const [note, setNote] = useState(false);
  const heading = useRef<HTMLHeadingElement>(null);
  useLayoutEffect(() => {
    if (document.activeElement?.matches('main')) heading.current?.focus();
  }, []);
  const isDecision = record.ref.class === 'decision' || record.ref.class === 'review_note';
  const prose = detail?.saved && savedText(detail.saved, record.ref.class);
  const caseId = record.ref.class === 'decision' ? /^case:([a-f0-9]{64})$/.exec(string(detail?.saved?.scope))?.[1] : undefined;
  async function openReceipt() {
    const ticket = ++receiptTicket.current, session = currentSession();
    const current = () => receiptTicket.current === ticket && currentSession() === session;
    setReceiptOpen(!receiptOpen); setReceipt(undefined); setReceiptProblem('');
    if (receiptOpen) return;
    try {
      const address = { selection: projectSelection(project, project.members.filter(member => member.roots.length).map(member => member.id)),
        index_id: record.indexId, id: record.ref.id };
      const decision = await projectDisposition(project.id, { ...address, request: { action: 'reopen_case' } });
      if (!current()) return;
      if (decision.status === 'case_unavailable') throw Error(caseReason[decision.reason]);
      if (decision.status !== 'case_found') throw Error(decision.status === 'expired'
        ? 'This saved case has expired.' : 'The original case receipt is unavailable.');
      const observed = await projectDisposition(project.id, { ...address, request: { action: 'read_case_detail', record_id: decision.evidence_id } });
      if (!current()) return;
      if (observed.status === 'case_unavailable') throw Error(caseReason[observed.reason]);
      if (observed.status !== 'case_run_detail') throw Error(observed.status === 'expired'
        ? 'The original case receipt has expired.' : 'The original case receipt is unavailable.');
      if (observed.receipt.case_id !== caseId) throw Error('The returned receipt does not match this decision.');
      setReceipt(observed);
    } catch (error) {
      if (current()) setReceiptProblem(workbenchReadProblem(error, 'opening the original receipt'));
    }
  }
  return <section class="wk-card" aria-label="Selected record">
    <h2 ref={heading} tabIndex={-1}>{record.title}</h2>
    <p>{className(record)} · {folderName(project, record)}{detail?.savedAt ? ' · Saved ' + dateLabel(detail.savedAt) : ''}</p>
    {record.owner && <p>Recorded by {record.owner}</p>}
    {!detail && <p role="status">Opening saved record…</p>}
    {detail?.problem && <p role="alert">{detail.problem} <button type="button" onClick={retry}>Try again</button></p>}
    {detail?.saved && <>
      {(!isDecision || note) && (prose ? <pre class="wb-record-text">{prose}</pre> : <p>This record has no saved passage or note.</p>)}
      {record.citations.length > 0 && <ul aria-label="Citations">{record.citations.map((citation, position) =>
        <li class="wb-locator" key={position}>{citation.replace(/ · [0-9a-f]{32}(?= · |$)/, '').replace(/ · airk-r1:[0-9a-f:]+$/, '')}</li>)}</ul>}
    </>}
    <div class="wb-actions">
      {detail?.saved && isDecision && <button type="button" data-help-action="record-details" onClick={() => setNote(!note)}>
        {note ? 'Hide saved decision' : 'Open saved decision'}</button>}
      {caseId && <button type="button" aria-expanded={receiptOpen} onClick={() => void openReceipt()}>
        {receiptOpen ? 'Hide receipt' : 'Open receipt'}</button>}
      {detail?.saved && <button type="button" aria-expanded={exporting} onClick={() => setExporting(!exporting)}>
        {exporting ? 'Close export' : 'Export record…'}</button>}
      <button type="button" onClick={close}>Close record</button>
    </div>
    {detail?.retained && ui.TechnicalDetails({ value: detail.retained, filename: 'airk-saved-record.json' })}
    {receiptOpen && <section aria-label="Original case receipt">
      {receiptProblem ? <p role="alert">{receiptProblem}</p> : receipt ? <>
        <p>Recorded run {receipt.run_id}</p>
        <p>{receipt.availability.status === 'qualified' ? 'Receipt available' : caseReason[receipt.availability.reason]}</p>
        {ui.TechnicalDetails({ value: receipt, filename: 'airk-case-receipt.json' })}
      </> : <p role="status">Opening the original receipt…</p>}
    </section>}
    {exporting && detail?.saved && <WorkbenchRecordTransfer project={project} record={record} />}
  </section>;
}

export function ProjectRecords({ project, bookmark, items = [], visible, open, add, searchQuery = '', typeRequest, reviewLauncher }: {
  project: KnownSpace; bookmark?: string; items?: readonly ContextItem[]; visible: boolean;
  open: (id?: string) => void;
  add?: (item: ContextItem, asked: number) => string | undefined;
  searchQuery?: string;
  typeRequest?: { type: WorkReadClass; sequence: number };
  reviewLauncher?: JSX.Element;
}): JSX.Element {
  const [kind, setKind] = useState<WorkReadClass | ''>(typeRequest?.type ?? '');
  useLayoutEffect(() => { if (typeRequest) setKind(typeRequest.type); }, [typeRequest]);
  const [retention, setRetention] = useState<NonNullable<ProjectWorkList['retention']> | ''>('');
  const [folder, setFolder] = useState('');
  const [title, setTitle] = useState('');
  const [page, setPage] = useState<RecordBrowsePage>();
  const [listing, setListing] = useState(false);
  const [listProblem, setListProblem] = useState('');
  const [record, setRecord] = useState<RecordDisplay>();
  const [opening, setOpening] = useState(false);
  const [openProblem, setOpenProblem] = useState('');
  const [detail, setDetail] = useState<Detail>();
  const [retry, setRetry] = useState(0);
  const [decisionOpen, setDecisionOpen] = useState(false);
  const [importing, setImporting] = useState(false);
  const [visitedRecipes, visitRecipes] = useState(false);
  const [importRequest, setImportRequest] = useState(0);
  const [copying, setCopying] = useState(false);
  const [copyNotice, setCopyNotice] = useState('');
  const [manualCopy, setManualCopy] = useState('');
  const listTicket = useRef(0), detailTicket = useRef(0), copyTicket = useRef(0), listBusy = useRef(false);
  const chosen = useRef<RecordDisplay>();
  const readable = project.members.filter(member => member.roots.length);
  const canRead = readable.length > 0;
  const listIdentity = JSON.stringify([project.namespace, project.id, project.revision, project.members, kind, retention]);
  const loaded = useRef('');
  const displayedList = useRef(listIdentity);
  displayedList.current = listIdentity;

  async function load(cursor?: string) {
    if (listBusy.current || !canRead || !visible) return;
    listBusy.current = true;
    const ticket = ++listTicket.current, session = currentSession();
    const current = () => listTicket.current === ticket && currentSession() === session;
    setListing(true);
    setListProblem('');
    try {
      const next = await browseRecords(project, { classes: kind ? [kind] : undefined, retention: retention || undefined }, cursor);
      if (current()) {
        setPage(next);
        loaded.current = listIdentity;
      }
    } catch (error) {
      if (current()) setListProblem(workbenchReadProblem(error, 'listing saved records'));
    } finally {
      if (current()) { listBusy.current = false; setListing(false); }
    }
  }

  useLayoutEffect(() => {
    setListing(false);
    if (loaded.current !== listIdentity) {
      setPage(undefined);
      setListProblem('');
      if (visible && (!bookmark || !!kind || !!retention)) void load();
    }
    return () => { listTicket.current++; listBusy.current = false; };
  }, [listIdentity, visible, bookmark]);

  useLayoutEffect(() => {
    const ticket = ++detailTicket.current, session = currentSession();
    const current = () => detailTicket.current === ticket && currentSession() === session;
    setRecord(undefined); setDetail(undefined); setOpenProblem('');
    setOpening(!!bookmark && visible);
    if (visible && bookmark) void (async () => {
      try {
        const hint = chosen.current;
        chosen.current = undefined;
        const target = hint?.ref.id === bookmark ? hint : canRead
          ? await findBookmarkedRecord(project, bookmark, current, first => {
            if (!kind && !retention && displayedList.current === listIdentity && loaded.current !== listIdentity) {
              loaded.current = listIdentity;
              setPage(first);
            }
          }) : undefined;
        if (!current()) return;
        if (!target) { setOpenProblem('This record is unavailable in this project. It may have expired, been removed, or be outside its folders.'); return; }
        setRecord(target);
        let retained: WorkbenchExportPage | undefined;
        const saved = await readRecordBody(project, target, value => { retained = value; });
        if (!current()) return;
        if (!saved) { setDetail({ problem: 'This record is no longer available. It may have expired or been removed.' }); return; }
        const timestamp = fields(fields(fields(fields(retained?.response).result).record).full_text).saved_at_ms;
        const savedAt = typeof timestamp === 'number' && Number.isSafeInteger(timestamp) && timestamp > 0 && timestamp <= 8.64e15
          ? timestamp : undefined;
        setDetail({ saved, retained, savedAt });
      } catch (error) {
        if (current()) {
          const message = workbenchReadProblem(error, 'opening a saved record');
          setOpenProblem(message);
          setDetail({ problem: message });
        }
      } finally {
        if (current()) setOpening(false);
      }
    })();
    return () => { detailTicket.current++; };
  }, [project, visible, bookmark, retry]);

  useLayoutEffect(() => {
    setCopying(false); setCopyNotice(''); setManualCopy('');
    return () => { copyTicket.current++; };
  }, [project, visible, page, folder, title]);

  const shown = page?.rows.flatMap((row, offset) =>
    row.kind === 'record' && (!folder || row.record.indexId === folder)
      && row.record.title.toLowerCase().includes(title.trim().toLowerCase()) ? [{ record: row.record, offset }] : []) ?? [];
  const outside = page?.rows.filter(row => row.kind === 'omission' && row.reason === 'outside_scope').length ?? 0;
  const unverified = page?.rows.filter(row => row.kind === 'omission' && row.reason === 'scope_unverifiable').length ?? 0;

  async function copyShown() {
    if (!page || !shown.length) return;
    const ticket = ++copyTicket.current, session = currentSession();
    const current = () => copyTicket.current === ticket && currentSession() === session;
    setCopying(true); setCopyNotice(''); setManualCopy('');
    try {
      const text = await retainedExportDocument(project.id, { schema: 'airk.workbench.export-request/1', format: 'json', kind: 'records',
        pages: [page.retained], selection: { mode: 'subset', filter: '', rows: shown.map(row => '0:/result/records/' + row.offset) } });
      if (!current()) return;
      try {
        await navigator.clipboard.writeText(text);
        if (current()) setCopyNotice('Copied ' + shown.length + (shown.length === 1 ? ' shown record.' : ' shown records.'));
      } catch {
        if (current()) { setManualCopy(text); setCopyNotice('Could not copy automatically. Copy the shown results below.'); }
      }
    } catch (error) {
      if (current()) setCopyNotice(workbenchReadProblem(error, 'copying the shown records'));
    } finally {
      if (current()) setCopying(false);
    }
  }

  return <section id="project-records" class="wb-search wb-records" aria-label="Records">
    {!bookmark && <div class="wb-actions" role="group" aria-label="Record actions">
      <button type="button" class={decisionOpen ? undefined : 'wk-primary'} aria-expanded={decisionOpen}
        onClick={() => setDecisionOpen(!decisionOpen)}>{decisionOpen ? 'Close decision form' : 'New decision'}</button>
      {reviewLauncher}
      <button type="button" onClick={() => { visitRecipes(true); setImporting(true); setImportRequest(value => value + 1); }}>
        Import records…</button>
      <button type="button" aria-expanded={importing} onClick={() => { visitRecipes(true); setImporting(!importing); }}>
        {importing ? 'Close saved searches and workflow guides' : 'Saved searches and workflow guides…'}</button>
    </div>}
    <div class="wb-lookup">
      <label>Filter titles on this page<input type="search" data-help-action="find-record" value={title}
        onInput={event => setTitle(event.currentTarget.value)} /></label>
      <label>Record type<select value={kind} onChange={event =>
        setKind(RECORD_CLASSES.find(([key]) => key === event.currentTarget.value)?.[0] ?? '')}>
        <option value="">All types</option>{RECORD_CLASSES.map(([value, label]) => <option value={value} key={value}>{label}</option>)}
      </select></label>
      <label>Saved under<select value={folder} onChange={event => setFolder(event.currentTarget.value)}>
        <option value="">All folders</option>{readable.map(member => <option value={member.id} key={member.id}>{member.name}</option>)}
      </select></label>
      <label>Retention<select data-help-action="filter-records" value={retention} onChange={event => {
        const value = event.currentTarget.value;
        setRetention(value === 'days_90' || value === 'until_removed' ? value : '');
      }}><option value="">All records</option><option value="days_90">90 days</option><option value="until_removed">Until removed</option></select></label>
    </div>
    {!canRead && <p>No project folders are available to read.</p>}
    {listing && <p role="status">Loading project records…</p>}
    {listProblem && <p role="alert">{listProblem} <button type="button" disabled={listing} onClick={() => void load()}>Reload first page</button></p>}
    {outside > 0 && <p role="status">{outside} {outside === 1 ? 'record was' : 'records were'} withheld because a source is outside this project.</p>}
    {unverified > 0 && <p role="status">{unverified} {unverified === 1 ? 'record was' : 'records were'} withheld because AIRK could not verify a source location.</p>}
    {shown.length > 0 ? ui.CompactTable({ label: 'Saved records', rows: shown, key: row => keyOf(row.record), columns: [
      { label: 'Title', cell: ({ record: item }) => <a data-help-action="open-record"
        aria-current={record && keyOf(item) === keyOf(record) ? 'true' : undefined}
        href={browserPath({ space: project.id, area: 'workbench', view: 'records', record: item.ref.id })}
        onClick={event => {
          if (event.button !== 0 || event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
          event.preventDefault();
          chosen.current = item;
          if (item.ref.id === bookmark) setRetry(n => n + 1);
          else open(item.ref.id);
        }}>{item.title}</a> },
      { label: 'Type', cell: ({ record: item }) => className(item) },
      { label: 'Folder', cell: ({ record: item }) => folderName(project, item) ?? '' },
      { label: 'Saved', cell: ({ record: item }) => record && keyOf(record) === keyOf(item) && detail?.savedAt
        ? dateLabel(detail.savedAt) : <span title="Date is available when the record opens">—</span> },
    ] }) : !listing && page && <p>{title || folder ? 'No records match these filters on this page.' : 'No saved records on this page.'}</p>}
    {page && <div class="wb-actions">
      {page.next && <button type="button" disabled={listing} onClick={() => void load(page.next ?? undefined)}>Load more records</button>}
      <button type="button" disabled={copying || !shown.length} onClick={() => void copyShown()}>Copy shown results</button>
      <button type="button" disabled={listing} onClick={() => void load()}>Back to first page</button>
    </div>}
    {copyNotice && <p role="status">{copyNotice}</p>}
    {manualCopy && <details open><summary>Copy shown results manually</summary>
      <label>Shown results<textarea aria-label="Shown results" readOnly value={manualCopy} onFocus={event => event.currentTarget.select()} /></label>
    </details>}
    {page && ui.TechnicalDetails({ value: page.retained, filename: 'airk-record-list.json' })}
    {opening && !record && <p role="status">Checking this record address…</p>}
    {openProblem && !record && <p role="alert">{openProblem} <button type="button" onClick={() => open()}>Back to Records</button>
      {' '}<button type="button" onClick={() => setRetry(n => n + 1)}>Try again</button></p>}
    {record && bookmark && <SelectedRecord key={keyOf(record)} project={project} record={record} detail={detail}
      close={() => open()} retry={() => { chosen.current = record; setRetry(n => n + 1); }}/>}
    <div hidden={!visible || !!bookmark}>
      <div hidden={!decisionOpen}><ProjectDispositions project={project} items={items} newDecision
        list={(index, cursor) => savedDecisions(project, index, cursor)}/></div>
      {visitedRecipes && <div hidden={!importing}><WorkbenchRecipes project={project} query={searchQuery}
        active={visible && !bookmark && importing} importRequest={importRequest} add={add}/></div>}
    </div>
  </section>;
}
