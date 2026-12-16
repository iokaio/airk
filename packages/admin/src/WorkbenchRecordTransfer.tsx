// SPDX-License-Identifier: Apache-2.0
import type { JSX } from 'preact';
import { useLayoutEffect, useRef, useState } from 'preact/hooks';
import { callProject } from './api';
import { body } from './operations';
import { onCurrentSelection } from './projectScope';
import { browserResult, projectSelection } from './projectSpace';
import { RECORD_CLASSES, type KnownSpace, type RecordDisplay } from './recordBrowser';
import { currentSession } from './session';
import { PROJECTS, recordId } from './browserRoutes';
import { searchBody } from './searchScope';
import { array, fields, string } from '../../ui/src/workbench/search';
import { withheldCitationOrdinals } from '../../ui/src/workbench/recipes';
import { createNameResolver } from '../../ui/src/nameResolver';
import { workbenchPresentation as ui, workbenchReadProblem } from './WorkbenchPresentation';

const classes = RECORD_CLASSES;
type TransferSelection = ReturnType<typeof projectSelection>;
type TransferRow = { id: string; index_id: string; kind: string; snapshot: string; title: string; withheld: number[] };
type Preview = { selection: TransferSelection; class: string; identity: string; row: TransferRow };
const digest = (value: unknown): value is string => typeof value === 'string' && /^[a-f0-9]{64}$/.test(value);

class ExportPreviewLimit extends Error {}

export function WorkbenchRecordTransfer({ project, record }: { project: KnownSpace; record: RecordDisplay }): JSX.Element {
  const className = record.ref.class;
  const [preview, setPreview] = useState<Preview>();
  const [problem, setProblem] = useState<{message: string; previewLimit: boolean}>();
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState('');
  const running = useRef(false), generation = useRef(0);
  useLayoutEffect(() => () => { generation.current++; }, [project, record]);

  async function run(action: (current: () => boolean) => Promise<void>) {
    if (running.current) return;
    running.current = true;
    const ticket = ++generation.current, session = currentSession();
    const current = () => generation.current === ticket && currentSession() === session;
    setBusy(true);
    setProblem(undefined);
    setNotice('');
    try { await action(current); }
    catch (error) {
      if (current()) setProblem({ message: workbenchReadProblem(error, 'exporting this record'),
        previewLimit: error instanceof ExportPreviewLimit });
    }
    finally {
      running.current = false;
      if (current()) setBusy(false);
    }
  }

  async function read(selection: TransferSelection, tool: string, args: Record<string, unknown>) {
    const method = body.searchCall(tool, args, 'full');
    const response = browserResult(await callProject(project.id, 'search.call', { selection, method }));
    const result = searchBody(response);
    const code = fields(result.error).code;
    if (code === 'bundle_limit' && tool === 'workbench_records_preview') {
      throw new ExportPreviewLimit('This project has too many records or too much record data of this type to review the export. '
        + 'Open the record in a smaller project that includes the folder it was saved under, or view it here without downloading.');
    }
    if (typeof code === 'string') throw Error('Review the record again in the current project scope.', { cause: { code } });
    if (result.scope_identity !== args.scope_identity) throw Error('The service returned another project scope.');
    return result;
  }

  async function identityOf(selection: TransferSelection) {
    const grant = fields(browserResult(await callProject(project.id, 'workbench.scope', selection)));
    const authority = fields(grant.selection), identity = authority.scope_identity;
    if (authority.owner !== 'admin' || authority.catalog_revision !== selection.expected_catalog_revision
      || !digest(identity)) throw Error('The current project scope could not be reviewed.');
    return identity;
  }

  async function review(current: () => boolean) {
    setPreview(undefined);
    const reviewed = await onCurrentSelection(projectSelection(project, project.members.filter(member => member.roots.length).map(member => member.id)),
      async selection => {
        const identity = await identityOf(selection);
        return { selection, identity, result: await read(selection, 'workbench_records_preview', { class: className, scope_identity: identity }) };
      });
    if (!current()) return;
    const { selection, identity, result } = reviewed;
    const rows = array(result.items).map(raw => {
      const row = fields(raw);
      const id = row.id, snapshot = row.snapshot, index_id = string(row.index_id), kind = string(row.kind);
      if (row.class !== className || !recordId(id) || !digest(snapshot) || !selection.index_ids.includes(index_id)
        || (kind !== 'record' && kind !== 'trail_event')) throw Error('The service returned an invalid record selection.');
      const withheld = withheldCitationOrdinals(row.citation_omission);
      return { id, index_id, kind, snapshot, title: string(row.title), withheld };
    });
    if (!current()) return;
    const matching = rows.filter(row => row.index_id === record.indexId && row.id === record.ref.id && row.kind === 'record');
    if (matching.length !== 1) throw Error('This record was not available in the export preview. Review it again before downloading.');
    setPreview({ selection, class: className, identity, row: matching[0] });
  }

  async function download(row: TransferRow, reviewed: Preview, current: () => boolean) {
    setPreview(undefined);
    const { id, index_id, kind, snapshot } = row;
    // The snapshot names the reviewed content, so the same folders at a newer revision still give the same record.
    const result = await onCurrentSelection(reviewed.selection, async selection => read(selection, 'workbench_record_export', {
      id, index_id, kind, snapshot, class: reviewed.class,
      scope_identity: selection.expected_catalog_revision === reviewed.selection.expected_catalog_revision ? reviewed.identity : await identityOf(selection),
    }));
    if (result.id !== id || result.class !== reviewed.class || result.snapshot !== snapshot || typeof result.bundle !== 'string') {
      throw Error('The service returned another saved record.');
    }
    if (!current()) return;
    const url = URL.createObjectURL(new Blob([result.bundle], { type: 'application/json' }));
    try {
      const link = document.createElement('a');
      link.href = url;
      link.download = 'airk-record-' + (row.title.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '').slice(0, 60) || 'export') + '.json';
      link.click();
      setNotice('Download started: ' + link.download + (row.withheld.length ? ' (with citation omissions).' : '.'));
    } finally { window.setTimeout(() => URL.revokeObjectURL(url), 0); }
  }

  const names = createNameResolver(project.members.map(row => ({
    kind: 'index', id: row.id, name: row.name, folder: row.roots[0]?.path,
  })));
  const label = classes.find(([key]) => key === className)?.[1] ?? 'Saved record';
  const folder = (row: TransferRow) => names.resolve('index', row.index_id).label;
  return <section aria-label="Export record">
    <h3>Export record</h3>
    {!preview && !problem?.previewLimit && <button type="button" disabled={busy} onClick={() => void run(review)}>{problem ? 'Review record again' : 'Review record export'}</button>}
    {busy && ui.LoadingState({ message: 'Checking the record export…' })}
    {problem && <p role="alert">{problem.message} {problem.previewLimit && <a href={PROJECTS} target="_blank" rel="noopener">Open Projects</a>}</p>}
    {notice && <p role="status">{notice}</p>}
    {preview && <>
      <dl class="wb-transfer-facts"><dt>Record</dt><dd>{preview.row.title || record.title}</dd>
        <dt>Type</dt><dd>{label}</dd><dt>Saved under</dt><dd>{folder(preview.row)}</dd>
        <dt>Destination</dt><dd>Browser downloads</dd><dt>Records</dt><dd>1</dd>
        <dt>Citations omitted</dt><dd>{preview.row.withheld.length}</dd></dl>
      {preview.row.withheld.length > 0 && <ul aria-label="Citations excluded from the download">
        {preview.row.withheld.map(ordinal => <li key={ordinal}>Citation {ordinal} · Outside the selected folders</li>)}
      </ul>}
      <button type="button" disabled={busy} onClick={() => void run(current => download(preview.row, preview, current))}>Download record</button>
    </>}
  </section>;
}
