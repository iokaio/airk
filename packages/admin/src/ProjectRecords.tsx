// SPDX-License-Identifier: Apache-2.0
import type { JSX } from 'preact';
import { useLayoutEffect, useMemo, useRef, useState } from 'preact/hooks';
import type { WorkbenchExportPage } from '../../contracts-gen/i3';
import { WorkbenchExportControls } from './WorkbenchExportControls';
import { browserPath, recordId } from './browserRoutes';
import { WorkbenchRecordTransfer } from './WorkbenchRecordTransfer';
import { ProjectDispositions } from './ProjectDispositions';
import type { ContextItem } from '../../ui/src/workbench/composeDraft';
import { ProjectRunActivity } from './ProjectRunActivity';
import type { ProjectWorkList, WorkReadClass } from '../../contracts-gen/workbench_reads';
import { browseRecords, RECORD_CLASSES, readRecordDetails, readRecordSummary, recordAddress,
  type KnownSpace, type RecordAddress, type RecordBrowsePage, type RecordDisplay, type RecordSummary } from './recordBrowser';

const HISTORY_LIMIT = 16;
const keyOf = ({ indexId, ref }: RecordAddress) => [indexId, ref.class, ref.id].join('/');
const preference = (project: KnownSpace) => 'airk.browser.records.' + project.id;
function addresses(project: KnownSpace): RecordAddress[] {
  try {
    const value: unknown = JSON.parse(localStorage.getItem(preference(project)) ?? '[]');
    if (!Array.isArray(value)) return [];
    const unique = new Map<string, RecordAddress>();
    for (const row of value.slice(0, HISTORY_LIMIT)) {
      const address = recordAddress(row, project);
      if (address) unique.set(keyOf(address), address);
    }
    return [...unique.values()];
  } catch { return []; }
}

function remember(project: KnownSpace, address: RecordAddress) {
  try {
    const remaining = addresses(project).filter(previous => keyOf(previous) !== keyOf(address));
    localStorage.setItem(preference(project), JSON.stringify([address, ...remaining].slice(0, HISTORY_LIMIT)));
  } catch { /* The visible record still works with storage unavailable. */ }
}

function RecordRow(props: { record: RecordDisplay; project: KnownSpace; bookmarked: boolean }): JSX.Element {
  const { record, project, bookmarked } = props;
  const [expanded, setExpanded] = useState(false);
  const [detail, setDetail] = useState<{ text?: string; message?: string; pending?: boolean; pages?: WorkbenchExportPage[] }>({});
  const generation = useRef(0), open = useRef(false);
  const detailsId = 'record-details-' + record.indexId + '-' + record.ref.class + '-' + record.ref.id;

  function collapse() {
    generation.current++;
    open.current = false;
    setExpanded(false);
    setDetail({});
  }

  useLayoutEffect(() => {
    collapse();
    const hide = () => collapse();
    window.addEventListener('pagehide', hide);
    return () => {
      generation.current++;
      open.current = false;
      window.removeEventListener('pagehide', hide);
    };
  }, [record, project]);

  async function toggle(checked: boolean) {
    if (!checked) { collapse(); return; }
    if (open.current || record.status !== 'found') return;
    open.current = true;
    const ticket = ++generation.current;
    setExpanded(true);
    setDetail({ pending: true });
    try {
      const pages: WorkbenchExportPage[] = [];
      const text = await readRecordDetails(project, record, page => pages.push(page));
      if (ticket === generation.current) setDetail(text === null ? { message: 'The saved text is unavailable.', pages } : { text, pages });
    } catch (error) {
      if (ticket === generation.current) setDetail({ message: error instanceof Error ? error.message : 'Record details are unavailable.' });
    }
  }

  const href = browserPath({ space: project.id, area: 'workbench', view: 'records', record: record.ref.id });
  return <li class="wb-citation">
    <h3>{bookmarked ? record.title : <a data-help-action="open-record" href={href}
      onClick={() => remember(project, record)}>{record.title}</a>}</h3>
    <p>{project.members.find(member => member.id === record.indexId)?.name}</p>
    <p>{record.status === 'expired' ? 'Expired' : record.status === 'not_found' ? 'Record unavailable' : 'Saved record'}</p>
    {record.owner ? <p>Owner {record.owner}</p> : null}
    {record.location ? <p class="wb-locator">{record.location}</p> : null}
    {record.citations.length ? <ul aria-label="Citations">{record.citations.map((citation, index) =>
      <li class="wb-locator" key={index}>{citation}</li>)}</ul> : null}
    {record.status === 'found' ? <label class="wb-disclosure">
      <input data-help-action="record-details" type="checkbox" checked={expanded} aria-controls={detailsId}
        onChange={event => void toggle(event.currentTarget.checked)} /> Show details for {record.title}
    </label> : null}
    <div id={detailsId} hidden={!expanded}>
      {expanded && detail.pending ? <p role="status">Loading this record…</p> : null}
      {expanded && detail.message ? <p role="status">{detail.message}</p> : null}
      {expanded && detail.text !== undefined ? <pre class="wb-record-text">{detail.text}</pre> : null}
      {expanded && detail.pages?.length ? <WorkbenchExportControls project={project.id} kind="records" pages={detail.pages} /> : null}
    </div>
  </li>;
}

function RecordBrowse({ project }: { project: KnownSpace }): JSX.Element {
  const [kind, setKind] = useState<WorkReadClass | ''>('');
  const [retention, setRetention] = useState<NonNullable<ProjectWorkList['retention']> | ''>('');
  const [page, setPage] = useState<RecordBrowsePage>();
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState('');
  const generation = useRef(0);
  const pages = useMemo(() => page ? [page.retained] : [], [page]);
  const hasIndexes = project.members.some(member => member.roots.length);

  async function load(cursor?: string) {
    const ticket = ++generation.current;
    setBusy(true);
    setProblem('');
    try {
      const next = await browseRecords(project, { classes: kind ? [kind] : undefined, retention: retention || undefined }, cursor);
      if (ticket === generation.current) setPage(next);
    } catch (error) {
      if (ticket === generation.current) setProblem(error instanceof Error ? error.message : 'Saved records are unavailable.');
    } finally {
      if (ticket === generation.current) setBusy(false);
    }
  }

  useLayoutEffect(() => {
    setPage(undefined);
    setProblem('');
    setBusy(false);
    if (hasIndexes) void load();
    return () => { generation.current++; };
  }, [project, kind, retention, hasIndexes]);

  return <section aria-labelledby="browse-project-records">
    <h2 id="browse-project-records">Browse project records</h2>
    <div class="wb-lookup">
      <label>Filter by record class<select value={kind} onChange={event =>
        setKind(RECORD_CLASSES.find(([key]) => key === event.currentTarget.value)?.[0] ?? '')}>
        <option value="">All classes</option>
        {RECORD_CLASSES.map(([value, label]) => <option value={value} key={value}>{label}</option>)}
      </select></label>
      <label>Filter by retention<select value={retention} onChange={event => {
        const selected = event.currentTarget.value;
        setRetention(selected === 'days_90' || selected === 'until_removed' ? selected : '');
      }}>
        <option value="">All retention modes</option>
        <option value="days_90">90 days</option>
        <option value="until_removed">Until removed</option>
      </select></label>
    </div>
    {!hasIndexes ? <p>No project indexes are available.</p> : null}
    {busy ? <p role="status">Loading project records…</p> : null}
    {problem ? <p role="alert">{problem}</p> : null}
    {page?.rows.length ? <ul class="wb-citations" aria-label="Project record results">
      {page.rows.map((row, position) => row.kind === 'record'
        ? <RecordRow key={keyOf(row.record)} record={row.record} project={project} bookmarked={false} />
        : <li class="wb-citation" key={'omission-' + position} data-reason={row.reason}>
          {row.reason === 'outside_scope' ? 'A record is outside the current scope.'
            : 'A record has no location that verifies its scope.'}
        </li>)}
    </ul> : !busy && page ? <p>No saved records on this page.</p> : null}
    {page?.next ? <button type="button" disabled={busy} onClick={() => void load(page.next ?? undefined)}>Next page</button> : null}
    {page || problem ? <button type="button" disabled={busy || !hasIndexes} onClick={() => void load()}>Reload first page</button> : null}
    {pages.length ? <WorkbenchExportControls project={project.id} kind="records" pages={pages} /> : null}
  </section>;
}

export function ProjectRecords(props: { project: KnownSpace; bookmark?: string; items?: readonly ContextItem[] }): JSX.Element {
  const { project, bookmark } = props;
  const [id, setId] = useState('');
  const [indexId, setIndexId] = useState(project.members.find(member => member.roots.length)?.id ?? '');
  const [kind, setKind] = useState<string>('decision');
  const [filter, setFilter] = useState('');
  const [rows, setRows] = useState<RecordSummary[]>([]);
  const exportPages = useMemo(() => rows.map(row => row.retained), [rows]);
  const [problem, setProblem] = useState('');
  const [busy, setBusy] = useState(false);
  const epoch = useRef(0);
  const members = project.members.filter(member => member.roots.length);
  useLayoutEffect(() => {
    setRows([]);
    setProblem('');
    setBusy(false);
    const stored = addresses(project);
    const matches = bookmark ? stored.filter(entry => entry.ref.id === bookmark) : stored;
    const targets = bookmark && matches.length !== 1 ? [] : matches;
    const ticket = ++epoch.current;
    if (targets.length) {
      setBusy(true);
      void (async () => {
        for (const address of targets) {
          if (ticket !== epoch.current) return;
          try {
            const row = await readRecordSummary(project, address);
            if (ticket === epoch.current) setRows(current => [...current, row]);
          } catch (error) {
            if (ticket === epoch.current) setProblem(error instanceof Error ? error.message : 'A saved record is unavailable.');
          }
        }
        if (ticket === epoch.current) setBusy(false);
      })();
    }
    return () => { epoch.current++; };
  }, [project, bookmark]);

  async function lookup() {
    if (bookmark || busy) return;
    const address = recordAddress({ indexId, ref: { id: id.trim(), class: kind } }, project);
    if (!address) { setProblem('Choose an admitted index and class and enter a valid record ID.'); return; }
    const ticket = ++epoch.current;
    setBusy(true);
    setProblem('');
    try {
      const row = await readRecordSummary(project, address);
      if (ticket !== epoch.current) return;
      if (row.status === 'found') remember(project, address);
      setRows(current => [row, ...current.filter(prior => keyOf(prior) !== keyOf(row))].slice(0, HISTORY_LIMIT));
    } catch (error) {
      if (ticket === epoch.current) setProblem(error instanceof Error ? error.message : 'The record is unavailable.');
    } finally {
      if (ticket === epoch.current) setBusy(false);
    }
  }

  const visible = rows.filter(row => (!bookmark || row.ref.id === bookmark) && row.title.toLowerCase().includes(filter.trim().toLowerCase()));
  return <section class="wb-search wb-records" aria-labelledby="project-records">
    <h1 id="project-records">Saved records</h1>
    {!bookmark ? <>
      <ProjectRunActivity key={project.namespace + '/' + project.id + '/' + project.revision} project={project} />
      <ProjectDispositions key={JSON.stringify([project.id,project.namespace,project.revision,project.members])} project={project} items={props.items ?? []} />
      <WorkbenchRecordTransfer key={project.namespace + '/' + project.id + '/' + project.revision} project={project} />
      <RecordBrowse project={project} />
      <details>
        <summary>Look up a known record ID</summary>
        <form class="wb-lookup" onSubmit={event => { event.preventDefault(); void lookup(); }}>
          <label>Index<select value={indexId} onChange={event => setIndexId(event.currentTarget.value)}>
            {members.map(member => <option value={member.id} key={member.id}>{member.name}</option>)}
          </select></label>
          <label>Record class<select value={kind} onChange={event => setKind(event.currentTarget.value)}>
            {RECORD_CLASSES.map(([value, label]) => <option value={value} key={value}>{label}</option>)}
          </select></label>
          <label>Record ID<input value={id} onInput={event => setId(event.currentTarget.value)} autocomplete="off" /></label>
          <button data-help-action="find-record" type="submit" disabled={busy || !members.length || !recordId(id.trim())}>Find record</button>
        </form>
      </details>
      <h2>Recently opened</h2>
      <p>Up to {HISTORY_LIMIT} records opened in this browser.</p>
      <label>Filter recently opened records <input data-help-action="filter-records" type="search" value={filter}
        onInput={event => setFilter(event.currentTarget.value)} /></label>
    </> : !busy && !problem && visible.length === 0 ? <p>This bookmark has no record address in this browser. Open Saved records to find it.</p> : null}
    {busy ? <p role="status">Loading record summaries…</p> : null}
    {problem ? <p role="alert">{problem}</p> : null}
    {visible.length ? <ul class="wb-citations">
      {visible.map(row => <RecordRow key={keyOf(row)} project={project} record={row} bookmarked={!!bookmark} />)}
    </ul> : null}
    {exportPages.length ? <WorkbenchExportControls project={project.id} kind="records" pages={exportPages} filter={filter} /> : null}
  </section>;
}
