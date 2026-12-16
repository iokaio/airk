// SPDX-License-Identifier: Apache-2.0
import type { JSX } from 'preact';
import { useLayoutEffect, useRef, useState } from 'preact/hooks';
import type { WorkbenchExportPage, WorkbenchExportRequest, ProjectDispositionOutcome } from '../../contracts-gen/i3';
import type { ProjectWorkList, WorkReadClass } from '../../contracts-gen/workbench_reads';
import { searchBody } from '../../ui/src/workbench/search';
import { presentationComponents } from '../../ui/src/presentation';
import { h, type ComponentChildren } from 'preact';
import { presentError } from '../../ui/src/errorCatalog';
import { array, fields, string } from '../../ui/src/workbench/search';
import { readPlanFacts, withheldCitationOrdinals } from '../../ui/src/workbench/recipes';
import { caseReason } from '../../ui/src/workbench/caseReview';
import { dispositionLabels } from '../../ui/src/workbench/disposition';
import { RECORD_CLASSES, recordScope, type KnownSpace, type RecordAddress, type RecordBrowsePage, type RecordDisplay } from './recordReads';

export const recordPresentation = presentationComponents<ComponentChildren>((tag, attributes, ...children) => h(tag, attributes, ...children));

const ui = recordPresentation;

export function workbenchReadProblem(error: unknown, action: string): string {
  const message = error instanceof Error ? error.message : '';
  if (message && !/^[a-z][a-z0-9_]+$/.test(message)) return message;
  const problem = presentError({ code: message }, { action, dispatch: 'read' });
  return problem.message + ' ' + problem.nextStep;
}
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

export const recipeImportClasses = ['saved_query', 'reusable_read_plan'] as const;
export type RecipeImportClass = typeof recipeImportClasses[number];
export const recipeImportLabels: Record<string, string> = {
  class_not_selected: 'Class excluded', removed: 'Previously removed', expired: 'Retention expired',
  recording_off: 'Recording is off for this class', capture_refused: 'Capture policy excludes this item',
  already_imported: 'Already imported', identity_conflict: 'Conflicts with an existing item', imported: 'Imported',
};
type RecipeImportPlan = { items: string[]; omissions: { title: string; citations: number[] }[]; hasNew: boolean };

function importedRecipe(items: readonly Record<string, unknown>[], key: Record<string, unknown>, className: unknown) {
  const item = items.find(item => key.id === item.id && key.origin_scope === item.origin_scope && key.kind === item.kind
    && className === fields(fields(item.payload).body).class);
  return fields(fields(fields(item?.payload).body).recipe);
}

function recipeImportName(recipe: Record<string, unknown>, className: unknown): string {
  return string(recipe.title) || (className === 'saved_query' ? 'Saved search'
    : className === 'reusable_read_plan' ? 'Workflow guide' : 'Saved record');
}

export function recipeImportPlan(bundle: string, plan: unknown): RecipeImportPlan {
  const bundleItems = array(fields(JSON.parse(bundle)).items).map(fields);
  const entries = array(fields(plan).items).map(fields);
  const items = entries.map(item => {
    const title = recipeImportName(importedRecipe(bundleItems, fields(item.key), item.class), item.class);
    const outcome = item.outcome === 'imported' ? 'Ready to import' : recipeImportLabels[string(item.outcome)] ?? 'Import status unavailable';
    return title + ' · ' + outcome;
  });
  const omissions = array(fields(plan).citation_omissions).map(value => {
    const item = fields(value);
    return { title: recipeImportName(importedRecipe(bundleItems, item, item.class), item.class), citations: withheldCitationOrdinals(item) };
  });
  return { items, omissions, hasNew: entries.some(item => item.outcome === 'imported') };
}

export function recipeImportItems(bundle: string, result: unknown) {
  const items = array(fields(JSON.parse(bundle)).items).map(fields);
  return array(fields(result).items).map(fields).map(row => {
    const recipe = importedRecipe(items, fields(row.key), row.class);
    return { title: recipeImportName(recipe, row.class), class: row.class, inputs: fields(recipe.inputs), outcome: string(row.outcome) };
  });
}

export function RecipeImportPreview({ plan, filename, folder, disabled, apply, cancel }: {
  plan: RecipeImportPlan; filename: string; folder: string; disabled?: boolean; apply(): void; cancel(): void;
}) {
  return <section aria-label="Review import">
    <h3>Review import</h3>
    <dl class="wb-transfer-facts"><dt>Source file</dt><dd>{filename}</dd><dt>Destination</dt><dd>{folder}</dd>
      <dt>Items reviewed</dt><dd>{plan.items.length}</dd><dt>Records with omitted citations</dt><dd>{plan.omissions.length}</dd></dl>
    <ul>{plan.items.map((item, position) => <li key={position}>{item}</li>)}</ul>
    {plan.omissions.length > 0 && <ul aria-label="Records with omitted citations">
      {plan.omissions.map(({ title, citations }, position) => <li key={position}>{title}
        {citations.length ? <ul>{citations.map(ordinal =>
          <li key={ordinal}>Citation {ordinal} · Outside the selected folders</li>)}</ul> : ' · Citations omitted'}
      </li>)}
    </ul>}
    {plan.hasNew && <button type="button" disabled={disabled} onClick={apply}>Import reviewed items</button>}
    <button type="button" onClick={cancel}>Cancel</button>
  </section>;
}

export interface RecordsHost {
  list(filters: Pick<ProjectWorkList, 'classes' | 'retention'>, cursor?: string): Promise<RecordBrowsePage>;
  detail(record: RecordDisplay, retain: (page: WorkbenchExportPage) => void): Promise<Record<string, unknown> | null>;
  identity?(): unknown;
  find?(id: string, current: () => boolean, firstPage: (page: RecordBrowsePage) => void): Promise<RecordDisplay | undefined>;
  href?(record: RecordDisplay): string;
  exportDocument(request: WorkbenchExportRequest): Promise<string>;
  copy(text: string): Promise<void>;
  receipt(record: RecordDisplay, caseId: string | undefined, current: () => boolean): Promise<ProjectDispositionOutcome>;
  canOpenReceipt?(record: RecordDisplay): boolean;
  openCitation?(record: RecordDisplay, citation: string): Promise<void>;
  problem?(error: unknown, action: string): string;
  transfer(record: RecordDisplay): JSX.Element;
}

type Detail = { saved?: Record<string, unknown>; retained?: WorkbenchExportPage; savedAt?: number; problem?: string };
function SelectedRecord({ project, record, detail, close, retry, host }: {
  project: KnownSpace; record: RecordDisplay; detail?: Detail; close: () => void; retry: () => void; host: RecordsHost;
}): JSX.Element {
  const [receipt, setReceipt] = useState<ProjectDispositionOutcome>();
  const [receiptOpen, setReceiptOpen] = useState(false);
  const [receiptProblem, setReceiptProblem] = useState('');
  const [citationProblem, setCitationProblem] = useState('');
  const [openingCitation, setOpeningCitation] = useState(false);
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
    const ticket = ++receiptTicket.current, session = host.identity?.();
    const current = () => receiptTicket.current === ticket && host.identity?.() === session;
    setReceiptOpen(!receiptOpen); setReceipt(undefined); setReceiptProblem(''); setCitationProblem(''); setOpeningCitation(false);
    if (receiptOpen) return;
    try {
      const saved = await host.receipt(record, caseId, current);
      if (current()) setReceipt(saved);
    } catch (error) {
      if (current()) setReceiptProblem((host.problem ?? workbenchReadProblem)(error, 'opening the original receipt'));
    }
  }
  async function openCitation(id: string) {
    const ticket = ++receiptTicket.current;
    setOpeningCitation(true); setCitationProblem('');
    try { await host.openCitation?.(record, id); }
    catch (error) {
      if (receiptTicket.current === ticket) setCitationProblem((host.problem ?? workbenchReadProblem)(error, 'opening the cited source'));
    } finally {
      if (receiptTicket.current === ticket) setOpeningCitation(false);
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
      {(caseId || (detail?.saved && host.canOpenReceipt?.(record))) && <button type="button" aria-expanded={receiptOpen} onClick={() => void openReceipt()}>
        {receiptOpen ? 'Hide receipt' : 'Open receipt'}</button>}
      {detail?.saved && <button type="button" aria-expanded={exporting} onClick={() => setExporting(!exporting)}>
        {exporting ? 'Close export' : 'Export record…'}</button>}
      <button type="button" onClick={close}>Close record</button>
    </div>
    {detail?.retained && ui.TechnicalDetails({ value: detail.retained, filename: 'airk-saved-record.json' })}
    {receiptOpen && <section aria-label="Original case receipt">
      {receiptProblem ? <p role="alert">{receiptProblem}</p> : receipt ? <>
        {receipt.status === 'case_run_detail' ? <>
          <p>Recorded run {receipt.run_id}</p>
          <p>{receipt.availability.status === 'qualified' ? 'Receipt available' : caseReason[receipt.availability.reason]}</p>
        </> : receipt.status === 'found' ? <>
          <p>Saved decision receipt</p>
          <p>{dispositionLabels[receipt.disposition]} · {receipt.author}</p>
          <ul aria-label="Receipt citations">{receipt.citations.map(citation =>
            <li key={citation.id}>{citation.status === 'available' ? <>
              {citation.locator.source_relative_path}
              {host.openCitation && <>{' '}<button type="button" class="wk-link" disabled={openingCitation}
                onClick={() => void openCitation(citation.id)}>Open source</button></>}
            </> : 'Citation unavailable in the current folders'}</li>)}</ul>
          {openingCitation && <p role="status">Checking cited source…</p>}
          {citationProblem && <p role="alert">{citationProblem}</p>}
        </> : <p>Saved decision receipt</p>}
        {ui.TechnicalDetails({ value: receipt, filename: 'airk-record-receipt.json' })}
      </> : <p role="status">Opening the original receipt…</p>}
    </section>}
    {exporting && detail?.saved && host.transfer(record)}
  </section>;
}

export function RecordsPage({ project, bookmark, visible, changes = 0, paused = false, open, typeRequest, reviewLauncher, host, actions, decision, statusNotice, dismissNotice, children }: {
  project: KnownSpace; bookmark?: string; visible: boolean; paused?: boolean;
  /** Rises each time a form beside this list may have written a record. */
  changes?: number;
  open: (id?: string) => void;
  typeRequest?: { type: WorkReadClass; sequence: number };
  reviewLauncher?: JSX.Element;
  statusNotice?: string;
  dismissNotice?: () => void;
  host: RecordsHost;
  actions?: JSX.Element;
  decision?: (opened: boolean) => JSX.Element;
  children?: ComponentChildren;
}): JSX.Element {
  const [kind, setKind] = useState<WorkReadClass | ''>(typeRequest?.type ?? '');
  useLayoutEffect(() => { if (typeRequest) setKind(typeRequest.type); }, [typeRequest]);
  const [retention, setRetention] = useState<NonNullable<ProjectWorkList['retention']> | ''>('');
  const [folder, setFolder] = useState('');
  const [title, setTitle] = useState('');
  const [retainedPage, setPage] = useState<RecordBrowsePage>();
  const [listing, setListing] = useState(false);
  const [listProblem, setListProblem] = useState<{ message: string; cursor?: string }>();
  const [retainedRecord, setRecord] = useState<RecordDisplay>();
  const [opening, setOpening] = useState(false);
  const [openProblem, setOpenProblem] = useState('');
  const [detail, setDetail] = useState<Detail>();
  const [retry, setRetry] = useState(0);
  const [decisionOpen, setDecisionOpen] = useState(false);
  const [copying, setCopying] = useState(false);
  const [copyNotice, setCopyNotice] = useState('');
  const [manualCopy, setManualCopy] = useState('');
  const listTicket = useRef(0), detailTicket = useRef(0), copyTicket = useRef(0), listBusy = useRef(false);
  const chosen = useRef<RecordDisplay>();
  const readable = project.members.filter(member => member.roots.length);
  const canRead = readable.length > 0;
  const admission = recordScope(project);
  const activeAdmission = useRef(admission);
  const admitted = activeAdmission.current === admission;
  const page = admitted ? retainedPage : undefined;
  const record = admitted ? retainedRecord : undefined;
  const listIdentity = JSON.stringify([admission, kind, retention]);
  useLayoutEffect(() => {
    if (activeAdmission.current === admission) return;
    activeAdmission.current = admission;
    chosen.current = undefined;
    setRecord(undefined); setDetail(undefined); setOpenProblem('');
    if (folder && !readable.some(member => member.id === folder)) setFolder('');
  }, [admission]);
  const loaded = useRef('');
  const displayedList = useRef(listIdentity);
  displayedList.current = listIdentity;
  // Records are also saved from other pages, so the list is old once the person has been away from it.
  const stale = useRef(false), firstPage = useRef(false), seenChanges = useRef(changes);

  async function load(cursor?: string) {
    if (listBusy.current || !canRead || !visible || paused) return;
    listBusy.current = true;
    const ticket = ++listTicket.current, session = host.identity?.();
    const current = () => listTicket.current === ticket && host.identity?.() === session;
    setListing(true);
    setListProblem(undefined);
    try {
      const next = await host.list({ classes: kind ? [kind] : undefined, retention: retention || undefined }, cursor);
      if (current()) {
        setPage(next);
        loaded.current = listIdentity;
        firstPage.current = cursor === undefined;
        stale.current = false;
      }
    } catch (error) {
      if (current()) setListProblem({ message: (host.problem ?? workbenchReadProblem)(error, 'listing saved records'), cursor });
    } finally {
      if (current()) { listBusy.current = false; setListing(false); }
    }
  }

  useLayoutEffect(() => {
    setListing(false);
    if (!visible || seenChanges.current !== changes) stale.current = true;
    seenChanges.current = changes;
    if (loaded.current !== listIdentity) {
      setPage(undefined);
      setListProblem(undefined);
      if (visible && (!bookmark || !!kind || !!retention)) void load();
    } else if (stale.current && firstPage.current && visible && !bookmark) void load(); // The rows stay on view. A later page keeps its place.
    return () => { listTicket.current++; listBusy.current = false; };
  }, [listIdentity, visible, bookmark, paused, changes]);

  useLayoutEffect(() => {
    const ticket = ++detailTicket.current, session = host.identity?.();
    const current = () => detailTicket.current === ticket && host.identity?.() === session;
    if (paused) { setOpening(false); return; }
    setRecord(undefined); setDetail(undefined); setOpenProblem('');
    setOpening(!!bookmark && visible);
    if (visible && bookmark) void (async () => {
      try {
        const hint = chosen.current;
        if (host.href) chosen.current = undefined;
        const target = hint?.ref.id === bookmark ? hint : canRead
          ? await host.find?.(bookmark, current, first => {
            if (!kind && !retention && displayedList.current === listIdentity && loaded.current !== listIdentity) {
              loaded.current = listIdentity;
              firstPage.current = true;
              setPage(first);
            }
          }) : undefined;
        if (!current()) return;
        if (!target) { setOpenProblem('This record is unavailable in this project. It may have expired, been removed, or be outside its folders.'); return; }
        setRecord(target);
        let retained: WorkbenchExportPage | undefined;
        const saved = await host.detail(target, value => { retained = value; });
        if (!current()) return;
        if (!saved) { setDetail({ problem: 'This record is no longer available. It may have expired or been removed.' }); return; }
        const timestamp = fields(fields(fields(searchBody(retained?.response).result).record).full_text).saved_at_ms;
        const savedAt = typeof timestamp === 'number' && Number.isSafeInteger(timestamp) && timestamp > 0 && timestamp <= 8.64e15
          ? timestamp : undefined;
        setDetail({ saved, retained, savedAt });
      } catch (error) {
        if (current()) {
          const message = (host.problem ?? workbenchReadProblem)(error, 'opening a saved record');
          setRecord(undefined);
          chosen.current = undefined;
          setOpenProblem(message);
        }
      } finally {
        if (current()) setOpening(false);
      }
    })();
    return () => { detailTicket.current++; };
  }, [project, visible, bookmark, retry, paused]);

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
    const ticket = ++copyTicket.current, session = host.identity?.();
    const current = () => copyTicket.current === ticket && host.identity?.() === session;
    setCopying(true); setCopyNotice(''); setManualCopy('');
    try {
      const request: WorkbenchExportRequest = { schema: 'airk.workbench.export-request/1', format: 'json', kind: 'records',
        pages: [page.retained], selection: { mode: 'subset', filter: '', rows: shown.map(row => '0:/result/records/' + row.offset) } };
      const text = await host.exportDocument(request);
      if (!current()) return;
      try {
        await host.copy(text);
        if (current()) setCopyNotice('Copied ' + shown.length + (shown.length === 1 ? ' shown record.' : ' shown records.'));
      } catch {
        if (current()) { setManualCopy(text); setCopyNotice('Could not copy automatically. Copy the shown results below.'); }
      }
    } catch (error) {
      if (current()) setCopyNotice((host.problem ?? workbenchReadProblem)(error, 'copying the shown records'));
    } finally {
      if (current()) setCopying(false);
    }
  }

  return <section id="project-records" class="wb-search wb-records" aria-label="Records">
    {statusNotice && <div class="wb-actions"><p role="status">{statusNotice}</p>
      {dismissNotice && <button type="button" onClick={dismissNotice}>Dismiss</button>}
    </div>}
    {!bookmark && <div class="wb-actions" role="group" aria-label="Record actions">
      <button type="button" class={decisionOpen ? undefined : 'wk-primary'} aria-expanded={decisionOpen}
        onClick={() => setDecisionOpen(!decisionOpen)}>{decisionOpen ? 'Close decision form' : 'New decision'}</button>
      {reviewLauncher}
      {actions}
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
    {listProblem && <p role="alert">{listProblem.message} <button type="button" disabled={listing}
      onClick={() => void load(listProblem.message.includes('continuation expired') ? undefined : listProblem.cursor)}>Try again</button></p>}
    {outside > 0 && <p role="status">{outside} {outside === 1 ? 'record was' : 'records were'} withheld because a source is outside this project.</p>}
    {unverified > 0 && <p role="status">{unverified} {unverified === 1 ? 'record was' : 'records were'} withheld because AIRK could not verify a source location.</p>}
    {shown.length > 0 ? ui.CompactTable({ label: 'Saved records', rows: shown, key: row => keyOf(row.record), columns: [
      { label: 'Title', cell: ({ record: item }) => <a data-help-action="open-record"
        aria-current={record && keyOf(item) === keyOf(record) ? 'true' : undefined}
        href={host.href?.(item) ?? '#record'}
        onClick={event => {
          if (paused) { event.preventDefault(); return; }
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
    {admitted && copyNotice && <p role="status">{copyNotice}</p>}
    {admitted && manualCopy && <details open><summary>Copy shown results manually</summary>
      <label>Shown results<textarea aria-label="Shown results" readOnly value={manualCopy} onFocus={event => event.currentTarget.select()} /></label>
    </details>}
    {page && ui.TechnicalDetails({ value: page.retained, filename: 'airk-record-list.json' })}
    {opening && !record && <p role="status">Checking this record address…</p>}
    {openProblem && !record && <p role="alert">{openProblem} <button type="button" onClick={() => open()}>Back to Records</button>
      {' '}<button type="button" onClick={() => setRetry(n => n + 1)}>Try again</button></p>}
    {record && bookmark && <SelectedRecord key={keyOf(record)} project={project} record={record} detail={detail} host={host}
      close={() => open()} retry={() => { chosen.current = record; setRetry(n => n + 1); }}/>}
    <div hidden={!visible || !!bookmark}>
      <div hidden={!decisionOpen}>{decision?.(decisionOpen)}</div>
      {children}
    </div>
  </section>;
}
