// SPDX-License-Identifier: Apache-2.0
import { h, type JSX } from 'preact';
import { useLayoutEffect, useMemo, useRef, useState } from 'preact/hooks';
import { PROJECT_SETTING_VIEWS, projectSettingsBody } from '../../vscode/src/adminUiContract';
import { presentationComponents } from '../../ui/src/presentation';
import { presentResult } from '../../ui/src/resultPresenter';
import { call, type CallResult } from './api';
import { generatedAction } from './generatedActions';
import { isDigest, OPS, type Operation } from './operations';
import { resultOf, useCall } from './render';
import { useCatalogCall } from './CatalogObservation';
import { currentSession } from './session';

const ui = presentationComponents<JSX.Element>(h);
const views: Record<typeof PROJECT_SETTING_VIEWS[number], string> = {
  extraction_policy: 'File extraction',
  vector_selection: 'Semantic indexing',
  vector_status: 'Semantic index status',
  roots: 'Source folders',
  scan_limits: 'File scan limits',
  quota_policy: 'Storage limits',
  quota_status: 'Storage use',
};

function useIndexAction(project: string) {
  const [, refresh] = useState(0);
  const session = currentSession();
  const owner = useMemo(() => session && generatedAction(session, 'index-settings/' + project, () => refresh(n => n + 1)), [session, project]);
  useLayoutEffect(() => () => owner?.dispose(), [owner]);
  const held = owner?.snapshot();
  const blocked = !owner || held?.pending || held?.unknown || held?.capacity;
  const mutate = async (operation: Operation, method: unknown) => {
    if (!owner || session !== currentSession()) return;
    const intent = owner.begin(operation, method);
    if (!intent) return;
    let result: CallResult;
    try { result = await call(operation, intent.method); }
    catch { result = { kind: 'transport', status: null, message: 'The original outcome was unavailable.' }; }
    owner.settle(intent, result, Date.now());
  };
  return { session, held, blocked, mutate };
}

function ChangeOutcome({ held, label, check }: { held: ReturnType<typeof useIndexAction>['held']; label: string; check?: { label: string; nextStep: string; run(): void } }) {
  if (!held?.intent) return null;
  const result = held.result;
  const failure = result?.kind === 'failed' ? result.envelope.error : undefined;
  const view = presentResult(held.pending ? { phase: 'loading' }
    : result?.kind === 'ok' && !held.unknown ? { phase: 'success', value: label }
      : { phase: 'error', diagnostic: { code: failure?.code }, context: { action: label.toLowerCase(), dispatch: held.unknown ? 'unknown' : 'not-sent' } }, {
    title: label, pending: 'Waiting for the original request…',
    success: title => ({ title, status: 'AIRK accepted the request. Follow its progress in Jobs and logs.' }),
    recover: (_diagnostic, unknown) => unknown ? check : undefined,
  });
  if (held.unknown && check) view.nextStep = check.nextStep;
  return ui.Outcome(view, result ? { filename: 'airk-index-change.json', value: { input: held.intent.method, result } } : undefined);
}

export function ReindexAction({ project, name = 'this folder', onActivity }: { project: string; name?: string; onActivity?(): void }) {
  const { held, blocked, mutate } = useIndexAction(project);
  const [review, setReview] = useState(false);
  const opener = useRef<HTMLButtonElement>(null);
  const confirm = useRef<HTMLButtonElement>(null);
  useLayoutEffect(() => { if (review) confirm.current?.focus(); }, [review]);
  if (!isDigest(project)) return null;
  function close() { setReview(false); opener.current?.focus(); }
  return <>
    <button ref={opener} type="button" class="small" disabled={blocked} onClick={() => setReview(true)}>Review rebuild</button>
    {review && <section class="panel">
      <h3>Rebuild {name}</h3>
      <p>AIRK will rebuild this index from its source folders. Your original files stay where they are.</p>
      <div class="actions">
        <button ref={confirm} type="button" disabled={blocked} onClick={() => {
          void mutate(OPS.jobsEnqueue, { enqueue: { project, kind: 'rebuild' } });
          close();
        }}>Rebuild {name}</button>
        <button type="button" class="secondary" onClick={close}>Cancel</button>
      </div>
    </section>}
    {held?.intent?.operation === OPS.jobsEnqueue && <ChangeOutcome held={held} label="Rebuild queued" check={onActivity ? { label: 'Open Jobs and logs', nextStep: `Look for a Rebuild job for ${name} around the time you requested it before trying again.`, run: onActivity } : undefined} />}
  </>;
}

export function CatalogProjectSettings({ project }: { project: string }) {
  const [view, setView] = useState<typeof PROJECT_SETTING_VIEWS[number]>('roots');
  const [settings, runSettings, settingsInput] = useCatalogCall();
  const [enabled, setEnabled] = useState<boolean>();
  const [review, runReview] = useCall();
  const [prepared, setPrepared] = useState<unknown>();
  const [action, setAction] = useState<'pause' | 'resume' | 'watch' | 'stop-watch' | 'reindex'>();
  const revision = useRef(0);
  const { session, held, blocked, mutate } = useIndexAction(project);
  if (!isDigest(project)) return <p>Index settings become available after the folder is registered.</p>;
  const prepare = async () => {
    if (enabled === undefined) return;
    const ticket = ++revision.current;
    setPrepared(undefined);
    const result = await runReview(OPS.indexesPrepareConfiguration, { prepare_configuration: { project, draft: { operation: 'vectors', enabled } } });
    if (session !== currentSession() || revision.current !== ticket || result.kind !== 'ok') return;
    const output = result.envelope.result as { status?: string; request?: unknown } | null;
    if (output?.status === 'configuration_prepared' && output.request) setPrepared(output.request);
  };
  const labels = {
    pause: 'Pause indexing', resume: 'Resume indexing', watch: 'Watch for source changes', 'stop-watch': 'Stop watching for source changes', reindex: 'Update the index',
  };
  function apply() {
    if (!action) return;
    setAction(undefined);
    if (action === 'pause' || action === 'resume') {
      void mutate(OPS.indexesPause, { pause: { project, paused: action === 'pause' } });
    } else if (action === 'watch' || action === 'stop-watch') {
      void mutate(OPS.indexesWatch, { configure_watch: { project, enabled: action === 'watch' } });
    } else {
      void mutate(OPS.jobsEnqueue, { enqueue: { project, kind: 'index' } });
    }
  }
  return <section>
    <h3>Index settings</h3>
    <label>Setting to check
      <select value={view} onChange={event => setView(event.currentTarget.value as typeof view)}>
        {PROJECT_SETTING_VIEWS.map(key => <option key={key} value={key}>{views[key]}</option>)}
      </select>
    </label>
    <button type="button" onClick={() => void runSettings(OPS.usageDocument, projectSettingsBody(project, view))}>Check settings</button>
    {settings.phase === 'pending' && ui.LoadingState({ message: 'Checking index settings…' })}
    {settings.phase === 'done' && <p role={settings.result.kind === 'ok' ? 'status' : 'alert'}>
      {resultOf(settings) ? 'The service returned the selected settings.' : 'AIRK could not read the selected settings.'}
    </p>}
    {settings.phase === 'done' && ui.TechnicalDetails({ filename: 'airk-index-settings.json', value: { input: settingsInput, result: settings.result } })}
    <h4>Semantic indexing</h4>
    <label>New setting
      <select value={enabled === undefined ? '' : String(enabled)} onChange={event => {
        revision.current++;
        setEnabled(event.currentTarget.value === '' ? undefined : event.currentTarget.value === 'true');
        setPrepared(undefined);
      }}>
        <option value="">Choose a setting</option><option value="true">On</option><option value="false">Off</option>
      </select>
    </label>
    <button type="button" disabled={blocked || enabled === undefined || review.phase === 'pending'} onClick={() => void prepare()}>Review change</button>
    {review.phase === 'pending' && ui.LoadingState({ message: 'Preparing the settings review…' })}
    {review.phase === 'done' && review.result.kind !== 'ok' && <p role="alert">AIRK could not prepare this change. Check the current index settings.</p>}
    {prepared !== undefined && <section class="panel">
      <h4>Turn semantic indexing {enabled ? 'on' : 'off'}</h4>
      <p>This setting applies when AIRK indexes this folder.</p>
      <div class="actions">
        <button type="button" disabled={blocked} onClick={() => {
          setPrepared(undefined);
          void mutate(OPS.indexesConfigure, { configure_project: { project, request: prepared } });
        }}>Apply setting</button>
        <button type="button" class="secondary" onClick={() => setPrepared(undefined)}>Cancel</button>
      </div>
    </section>}
    {review.phase === 'done' && ui.TechnicalDetails({ filename: 'airk-index-settings-review.json', value: review.result })}
    <h4>Indexing and source changes</h4>
    <div class="actions">{(Object.entries(labels) as [keyof typeof labels, string][]).map(([key, label]) =>
      <button type="button" key={key} class="secondary" disabled={blocked} onClick={() => setAction(key)}>{label}…</button>)}
    </div>
    {action && <section class="panel">
      <h4>{labels[action]}</h4>
      <p>{action === 'pause' ? 'Search can continue using the published index while indexing is paused.' : 'This change applies to the selected folder.'}</p>
      <div class="actions">
        <button type="button" disabled={blocked} onClick={apply}>{labels[action]}</button>
        <button type="button" class="secondary" onClick={() => setAction(undefined)}>Cancel</button>
      </div>
    </section>}
    <ChangeOutcome held={held} label="Index change accepted" />
  </section>;
}
