// SPDX-License-Identifier: Apache-2.0
// Explicit browser change inputs over the same bounded Review owner as the editor.
import { h, type JSX } from 'preact';
import { useEffect, useRef, useState } from 'preact/hooks';
import { READ_TRANSPORT_DEADLINE_MS } from '../../vscode/src/generated/readBudget';
import { FactHandles } from '../../vscode/src/explorerFacts';
import { RefRegistry } from '../../vscode/src/explorerSearch';
import { EvidenceFailure, type EvidenceReadPort } from '../../ui/src/evidenceCore';
import { presentationComponents } from '../../ui/src/presentation';
import {
  createReviewOperations, DEFAULT_TEST_PATTERN, type ChangeKind, type ChangesReview,
  type ImpactReview, type ReviewPage, type TestsReview,
} from '../../ui/src/review';
import { browserSha256, capturedSingleIndexResult, boundedWorkflowRead } from './reviewRead';
import { manualReviewChanges } from './browserReview';
import { completeEvidenceMarkdown } from './evidenceExports';
import type { ScopedReadCapture, ScopedReadObservation } from './SearchScreen';
import { Text } from './render';

export const BROWSER_REVIEW_ROUTES = ['review/changes', 'review/impact', 'review/tests'] as const;
export type BrowserReviewRoute = typeof BROWSER_REVIEW_ROUTES[number];
export const isBrowserReviewRoute = (value: unknown): value is BrowserReviewRoute =>
  typeof value === 'string' && (BROWSER_REVIEW_ROUTES as readonly string[]).includes(value);

type Report = {
  scope: string;
  input: string;
  format: 'paths' | 'patch';
  kind: ChangeKind;
  result: ChangesReview | ImpactReview | TestsReview | { analysis: 'unavailable'; error: string };
  reads: ScopedReadObservation[];
  pendingReads: number;
  historical?: boolean;
};
const names: Record<BrowserReviewRoute, string> = {
  'review/changes': 'Supplied changes',
  'review/impact': 'Impact candidates',
  'review/tests': 'Test candidates',
};
const actions: Record<BrowserReviewRoute, string> = {
  'review/changes': 'Review supplied changes',
  'review/impact': 'Find impact candidates',
  'review/tests': 'Find test candidates',
};
export const browserReviewAction = (route: BrowserReviewRoute) => actions[route];
const changes: Record<ChangeKind, string> = {
  added: 'Added',
  modified: 'Modified',
  deleted: 'Deleted',
  renamed: 'Renamed',
  untracked: 'Untracked',
  conflicted: 'Conflict',
};
const ui = presentationComponents<JSX.Element>(h);

type ReviewRow = { path: string; status: string; reason: string; detail: string; original: unknown };

function rowsOf(result: Report['result']): ReviewRow[] {
  if ('snapshot' in result) return result.files.map(file => ({
    path: file.path,
    status: changes[file.change],
    reason: file.indexed ? 'Found in the indexed version' : 'File unavailable in the indexed version',
    detail: file.originalPath ? 'Previous path: ' + file.originalPath
      : file.live === 'changed_since_index' ? 'Saved file changed since indexing'
      : file.live === 'matches_index' ? 'Saved file matches the indexed version' : 'Saved file comparison unavailable',
    original: file,
  }));
  if ('items' in result) return result.items.map(item => ({
    path: item.path,
    status: 'Candidate',
    reason: `${item.references} text references · ${item.testReferences} in test files`,
    detail: [item.name, item.line && `line ${item.line}`, ...item.referenceFiles].filter(Boolean).join(' · '),
    original: item,
  }));
  if ('candidates' in result) return result.candidates.map(item => ({
    path: item.path,
    status: 'Not run',
    reason: item.reason === 'changed_test_file' ? 'Supplied change is a test file'
      : item.mentions ? `Refers to ${item.mentions}` : 'Suggested by the indexed changes',
    detail: [item.line && `Line ${item.line}`, item.text].filter(Boolean).join(' · '),
    original: item,
  }));
  return [];
}

export function BrowserReviewScreen(props: {
  route: BrowserReviewRoute;
  scopeIdentity?: string;
  disabled: boolean;
  capture(): ScopedReadCapture;
  active?: boolean;
}) {
  const [text, setText] = useState('');
  const [format, setFormat] = useState<'paths' | 'patch'>('paths');
  const [kind, setKind] = useState<ChangeKind>('modified');
  const [busy, setBusy] = useState(false);
  const [failureNotice, setFailureNotice] = useState<{ route: BrowserReviewRoute; message: string }>();
  const problem = failureNotice?.route === props.route ? failureNotice.message : undefined;
  const setProblem = (message: string) => setFailureNotice(message ? { route: props.route, message } : undefined);
  const [selected, setSelected] = useState(0);
  const [reports, setReports] = useState<Partial<Record<BrowserReviewRoute, Report>>>({});
  const generation = useRef(0);
  const view = useRef({ route: props.route, active: props.active !== false, epoch: 0 });
  const active = props.active !== false;
  if (view.current.active !== active || view.current.route !== props.route) {
    view.current = { route: props.route, active, epoch: view.current.epoch + 1 };
  }
  useEffect(() => () => { generation.current++; }, []);
  const report = reports[props.route];
  const historical = !!report && (report.scope !== props.scopeIdentity || report.input !== text ||
    report.format !== format || report.kind !== kind || report.historical === true);

  const run = async (page?: ReviewPage) => {
    if (busy || props.disabled || !view.current.active) return;
    const request = { scope: props.scopeIdentity ?? '', input: text, format, kind };
    let changedPaths;
    try {
      changedPaths = manualReviewChanges(text, format, kind);
    } catch (failure) {
      setProblem(failure instanceof Error ? failure.message : 'Check the supplied relative paths.');
      return;
    }
    setBusy(true);
    setProblem('');
    const owner = ++generation.current;
    const opened = view.current;
    const route = opened.route;
    const reads = page && report ? [...report.reads] : [];
    let pendingReads = 0;
    const viewCurrent = () => view.current === opened && generation.current === owner;
    try {
      const capture = props.capture();
      if (capture.indexIds.length !== 1 || !capture.backingBinding) {
        setProblem('Choose one available index and apply the selection before reviewing changes.');
        return;
      }
      const current = () => {
        capture.checkCurrent();
        if (!viewCurrent()) throw new EvidenceFailure({
          code: 'STALE_BINDING', message: 'The captured Review scope or input was replaced; no further reads were sent.',
        });
      };
      const port: EvidenceReadPort = { call: async (tool, args, options) => {
        current();
        pendingReads++;
        const original = capture.read(tool.replace(/^airk_/, ''), args);
        original.then(() => { pendingReads--; }, () => { pendingReads--; });
        const reply = await boundedWorkflowRead(original, options?.timeout ?? READ_TRANSPORT_DEADLINE_MS)
          .catch(failure => { current(); throw failure; });
        current();
        reads.push(reply);
        return capturedSingleIndexResult(capture, reply);
      } };
      const operations = createReviewOperations({
        sourceKind: 'manual', changedPaths: async () => ({ git: 'unavailable', changes: changedPaths }),
        dirty: () => false, testPattern: () => new RegExp(DEFAULT_TEST_PATTERN), sha256: browserSha256,
      });
      const context = { session: port, handles: new FactHandles(new RefRegistry()), project: capture.backingBinding, root: 'explicit-browser-input' };
      const result = route === 'review/changes' ? await operations.reviewChanges(context, page)
        : route === 'review/impact' ? await operations.reviewImpact(context) : await operations.reviewTests(context);
      current();
      setSelected(0);
      setReports(prior => ({ ...prior, [route]: { ...request, result, reads, pendingReads } }));
    } catch (failure) {
      if (viewCurrent()) setProblem('AIRK couldn’t complete the review. Check the selected folder and try again.');
      if (reads.length || pendingReads || viewCurrent()) {
        const result = { analysis: 'unavailable' as const, error: failure instanceof Error ? failure.message : String(failure) };
        setReports(prior => ({ ...prior, [route]: { ...request, result, reads, pendingReads, historical: !viewCurrent() } }));
      }
    } finally {
      setBusy(false);
    }
  };

  const copy = async (value: string) => {
    try { await navigator.clipboard.writeText(value); }
    catch { setProblem('Couldn’t copy the review. Export it to save a copy.'); }
  };
  const saveMarkdown = (markdown: string) => {
    const url = URL.createObjectURL(new Blob([markdown], { type: 'text/markdown' }));
    const anchor = document.createElement('a');
    anchor.href = url;
    anchor.download = 'airk-review.md';
    anchor.rel = 'noopener noreferrer';
    anchor.click();
    setTimeout(() => URL.revokeObjectURL(url), 0);
  };
  const rows = report ? rowsOf(report.result) : [];
  const row = rows[selected] ?? rows[0];
  const changed = report && 'snapshot' in report.result ? report.result : undefined;
  const analysis = report && 'analysis' in report.result ? report.result.analysis : undefined;
  const partial = report && ('truncated' in report.result && report.result.truncated || analysis === 'partial');
  const page = (offset: number) => {
    if (changed) void run({ offset, snapshot: changed.snapshot, publication: changed.publication });
  };
  return <section class="admin-review" aria-label="Review">
    <h2>{names[props.route]}</h2>
    <p>Supply changed paths or a Git diff. The browser reviews the indexed version of the selected folder.</p>
    <form onSubmit={event => { event.preventDefault(); void run(); }}>
      <div class="row">
        <label class="field">Input format
          <select disabled={busy} value={format} onChange={event => setFormat(event.currentTarget.value === 'patch' ? 'patch' : 'paths')}>
            <option value="paths">Relative paths, one per line</option>
            <option value="patch">Git unified diff</option>
          </select>
        </label>
        {format === 'paths' && <label class="field">Change
          <select disabled={busy} value={kind} onChange={event => setKind(event.currentTarget.value as ChangeKind)}>
            {Object.entries(changes).map(([value, label]) => <option key={value} value={value}>{label}</option>)}
          </select>
        </label>}
      </div>
      <label class="field">Changed paths or patch
        <textarea disabled={busy} value={text} maxLength={65536} rows={4} onInput={event => setText(event.currentTarget.value)} />
      </label>
      <button type="submit" disabled={busy || props.disabled || !text.trim()}>{browserReviewAction(props.route)}</button>
    </form>
    {busy && ui.LoadingState({ message: 'Reviewing the selected files…' })}
    {props.disabled && !props.scopeIdentity && <p>Choose and apply an index to review its files.</p>}
    {problem && <p role="alert"><Text value={problem} /></p>}
    {report && <section aria-label="Review results">
      {report.pendingReads > 0 && <p role="alert">Some source reads were still pending when the review stopped.</p>}
      {historical && <p role="alert">Showing an earlier review. Review the current files before continuing.</p>}
      {analysis === 'unavailable' && <p role="status">Analysis unavailable. Any listed test is a candidate from the supplied paths.</p>}
      {partial && <p role="status">Only part of the requested evidence was read. Further files or candidates may exist.</p>}
      {changed && <p>Showing {changed.offset + 1}–{changed.offset + rows.length} of {changed.total} supplied files.</p>}
      {rows.length ? ui.CompactTable({ label: names[props.route], rows, key: item => item.path + ':' + rows.indexOf(item), columns: [
        { label: 'File', cell: item => <button type="button" class="link" aria-pressed={row === item} onClick={() => setSelected(rows.indexOf(item))}><Text value={item.path} /></button> },
        { label: 'Status', cell: item => item.status },
        { label: 'Observation', cell: item => <Text value={item.reason} /> },
      ] }) : analysis !== 'unavailable' && ui.EmptyState({ title: 'No rows in this review', description: partial ? 'The available evidence is incomplete.' : undefined })}
      {row && <section aria-label="Selected file">
        <h3><Text value={row.path} /></h3>
        <p><Text value={row.detail || row.reason} /></p>
      </section>}
      {changed && <div class="actions">
        <button type="button" disabled={busy || props.disabled || historical || changed.offset === 0}
          onClick={() => page(Math.max(0, changed.offset - changed.limit))}>Previous files</button>
        <button type="button" disabled={busy || props.disabled || historical || !changed.truncated}
          onClick={() => page(changed.offset + changed.limit)}>More files</button>
      </div>}
      {(() => {
        const markdown = () => completeEvidenceMarkdown(report, { input: report.input, format: report.format, kind: report.kind });
        const details = { filename: 'airk-review.json', value: report, extraActions: <>
          <button type="button" onClick={() => void copy(markdown())}>Copy complete Review Markdown</button>
          <button type="button" onClick={() => saveMarkdown(markdown())}>Export complete Review Markdown</button>
          {row && <button type="button" onClick={() => void copy(JSON.stringify(row.original, null, 2))}>Copy selected row JSON</button>}
        </> };
        return ui.TechnicalDetails(details);
      })()}
    </section>}
  </section>;
}
