// SPDX-License-Identifier: Apache-2.0
import type { JSX } from 'preact';
import { useEffect, useRef, useState } from 'preact/hooks';
import { callProject } from './api';
import { body } from './operations';
import { browserResult, projectSelection } from './projectSpace';
import { RECORD_CLASSES, type KnownSpace } from './recordBrowser';
import { recordId } from './browserRoutes';
import { searchBody } from './SearchScreen';
import { array, fields, string } from '../../ui/src/workbench/search';
import { withheldCitationOrdinals } from '../../ui/src/workbench/recipes';
import { createNameResolver } from '../../ui/src/nameResolver';
import { workbenchPresentation as ui, workbenchReadProblem } from './WorkbenchPresentation';

const classes = RECORD_CLASSES;
type TransferSelection = ReturnType<typeof projectSelection>;
type TransferRow = { id: string; index_id: string; kind: string; snapshot: string; title: string; withheld: number[] };
type Preview = { selection: TransferSelection; class: string; identity: string; rows: TransferRow[] };
const digest = (value: unknown): value is string => typeof value === 'string' && /^[a-f0-9]{64}$/.test(value);

export function WorkbenchRecordTransfer({ project }: { project: KnownSpace }): JSX.Element {
  const [className, setClass] = useState('review_note');
  const [preview, setPreview] = useState<Preview>();
  const [selected, select] = useState<TransferRow>();
  const [problem, setProblem] = useState('');
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState('');
  const live = useRef(true);
  useEffect(() => { live.current = true; return () => { live.current = false; }; }, []);

  async function run(action: () => Promise<void>) {
    setBusy(true);
    setProblem('');
    setNotice('');
    try { await action(); }
    catch (error) { if (live.current) setProblem(workbenchReadProblem(error, 'transferring a saved record')); }
    finally { if (live.current) setBusy(false); }
  }

  async function read(selection: TransferSelection, tool: string, args: Record<string, unknown>) {
    const method = body.searchCall(tool, args, 'full');
    const response = browserResult(await callProject(project.id, 'search.call', { selection, method }));
    const result = searchBody(response);
    if (typeof fields(result.error).code === 'string') throw Error('Review the record again in the current project scope.');
    if (result.scope_identity !== args.scope_identity) throw Error('The service returned another project scope.');
    return result;
  }

  async function review() {
    setPreview(undefined);
    select(undefined);
    const selection = projectSelection(project, project.members.filter(member => member.roots.length).map(member => member.id));
    const grant = fields(browserResult(await callProject(project.id, 'workbench.scope', selection)));
    const authority = fields(grant.selection);
    const identity = authority.scope_identity;
    if (authority.owner !== 'admin' || authority.catalog_revision !== project.revision
      || !digest(identity)) throw Error('The current project scope could not be reviewed.');
    const result = await read(selection, 'workbench_records_preview', { class: className, scope_identity: identity });
    const rows = array(result.items).map(raw => {
      const row = fields(raw);
      const id = row.id, snapshot = row.snapshot, index_id = string(row.index_id), kind = string(row.kind);
      if (row.class !== className || !recordId(id) || !digest(snapshot) || !selection.index_ids.includes(index_id)
        || (kind !== 'record' && kind !== 'trail_event')) throw Error('The service returned an invalid record selection.');
      const withheld = withheldCitationOrdinals(row.citation_omission);
      return { id, index_id, kind, snapshot, title: string(row.title), withheld };
    });
    if (live.current) setPreview({ selection, class: className, identity, rows });
  }

  async function download(row: TransferRow, reviewed: Preview) {
    const { id, index_id, kind, snapshot } = row;
    const result = await read(reviewed.selection, 'workbench_record_export', {
      id, index_id, kind, snapshot, class: reviewed.class, scope_identity: reviewed.identity,
    });
    if (result.id !== id || result.class !== reviewed.class || result.snapshot !== snapshot || typeof result.bundle !== 'string') {
      throw Error('The service returned another saved record.');
    }
    if (!live.current) return;
    const url = URL.createObjectURL(new Blob([result.bundle], { type: 'application/json' }));
    try {
      const link = document.createElement('a');
      link.href = url;
      link.download = 'airk-record-' + (row.title.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '').slice(0, 60) || 'export') + '.json';
      link.click();
      setNotice(row.withheld.length ? 'Downloaded with citation omissions.' : 'Downloaded the reviewed record.');
    } finally { URL.revokeObjectURL(url); }
  }

  const names = createNameResolver(project.members.map(row => ({
    kind: 'index', id: row.id, name: row.name, folder: row.roots[0]?.path,
  })));
  const label = classes.find(([key]) => key === className)?.[1] ?? 'Saved record';
  const folder = (row: TransferRow) => names.resolve('index', row.index_id).label;
  return <section aria-label="Record transfer">
    <h2>Record transfer</h2>
    <label>Record class <select value={className} disabled={busy} onChange={event => {
      setClass(event.currentTarget.value); setPreview(undefined); select(undefined);
    }}>{classes.map(([code, name]) => <option value={code} key={code}>{name}</option>)}</select></label>
    <button type="button" disabled={busy || !project.members.some(member => member.roots.length)} onClick={() => void run(review)}>Review portable downloads</button>
    {busy ? ui.LoadingState({ message: preview ? 'Preparing the record download…' : 'Finding portable records…' }) : null}
    {problem && <p role="alert">{problem}</p>}
    {notice && <p role="status">{notice}</p>}
    {preview && (preview.rows.length ? <div class="wb-list-detail">
      <section aria-label="Available records">
        <h3>{preview.rows.length === 1 ? '1 record available' : preview.rows.length + ' records available'}</h3>
        {ui.CompactList({ label: 'Records available to download', items: preview.rows.map(row => ({
          key: row.index_id + '/' + row.kind + '/' + row.id,
          content: <button type="button" disabled={busy} aria-pressed={selected === row} onClick={() => select(row)}>
            {row.title || label} · {folder(row)}
          </button>,
        })) })}
      </section>
      {selected ? <section aria-label="Review record download">
        <h3>{selected.title || label}</h3>
        <dl class="wb-transfer-facts"><dt>Class</dt><dd>{label}</dd><dt>Source folder</dt><dd>{folder(selected)}</dd>
          <dt>Destination</dt><dd>Browser downloads</dd><dt>Records</dt><dd>1</dd>
          <dt>Citations omitted</dt><dd>{selected.withheld.length}{selected.withheld.length ? ' outside the selected folders' : ''}</dd></dl>
        {selected.withheld.length > 0 && <ul aria-label="Citations excluded from the download">
          {selected.withheld.map(ordinal => <li key={ordinal}>Citation {ordinal} · Outside the selected folders</li>)}
        </ul>}
        <button type="button" disabled={busy} onClick={() => void run(() => download(selected, preview))}>Download record</button>
      </section> : ui.EmptyState({ title: 'Choose a record to review its download.' })}
    </div> : ui.EmptyState({ title: 'No records in this class are available for transfer.' }))}
  </section>;
}
