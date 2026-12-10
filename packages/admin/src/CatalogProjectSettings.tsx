// SPDX-License-Identifier: Apache-2.0
import { useLayoutEffect, useMemo, useRef, useState } from 'preact/hooks';
import { PROJECT_SETTING_VIEWS, projectSettingsBody } from '../../vscode/src/adminUiContract';
import { call, type CallResult } from './api';
import { generatedAction } from './generatedActions';
import { isDigest, OPS, type Operation } from './operations';
import { Confirm, JsonBlock, Outcome, useCall } from './render';
import { CatalogObservation, useCatalogCall } from './CatalogObservation';
import { currentSession } from './session';

export function SetupModelCatalog() {
  const [state, run, input] = useCatalogCall();
  return <details>
    <summary>Model readiness before index setup</summary>
    <button type="button" onClick={() => void run(OPS.modelsCatalog, { model_catalog: {} })}>Read model catalog</button>
    <Outcome state={state} />
    <CatalogObservation state={state} input={input} label="Model catalog response" />
  </details>;
}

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
    catch { result = { kind: 'transport', status: null, message: 'The original outcome is unknown. Inspect saved requests in Activity.' }; }
    owner.settle(intent, result, Date.now());
  };
  return { session, held, blocked, mutate };
}

export function ReindexAction({ project }: { project: string }) {
  const { held, blocked, mutate } = useIndexAction(project);
  if (!isDigest(project)) return null;
  return <>
    <button type="button" class="small" disabled={blocked} onClick={() => void mutate(OPS.jobsEnqueue, { enqueue: { project, kind: 'rebuild' } })}>Reindex</button>
    {held?.result && held.intent?.operation === OPS.jobsEnqueue &&
      <Outcome state={{phase: 'done', operation: held.intent.operation, result: held.result, at: held.at}} />}
  </>;
}

export function CatalogProjectSettings({ project }: { project: string }) {
  const [view, setView] = useState<typeof PROJECT_SETTING_VIEWS[number]>('roots');
  const [settings, runSettings, settingsInput] = useCatalogCall();
  const [draft, setDraft] = useState('');
  const [review, runReview] = useCall();
  const [prepared, setPrepared] = useState<unknown>();
  const [error, setError] = useState('');
  const revision = useRef(0);
  const { session, held, blocked, mutate } = useIndexAction(project);
  if (!isDigest(project)) return <p>Project settings require a registered index binding.</p>;
  const prepare = async () => {
    const ticket = ++revision.current;
    setPrepared(undefined);
    let input: unknown;
    try { input = JSON.parse(draft); } catch { setError('Enter a JSON configuration draft.'); return; }
    setError('');
    const result = await runReview(OPS.indexesPrepareConfiguration, { prepare_configuration: { project, draft: input } });
    if (session !== currentSession() || revision.current !== ticket || result.kind !== 'ok') return;
    const output = result.envelope.result as { status?: string; request?: unknown } | null;
    if (output?.status === 'configuration_prepared' && output.request) setPrepared(output.request);
  };
  return <section>
    <h3>Project settings</h3>
    <label>Settings view <select value={view} onChange={e => setView(e.currentTarget.value as typeof view)}>
      {PROJECT_SETTING_VIEWS.map(name => <option key={name} value={name}>{name.replaceAll('_', ' ')}</option>)}
    </select></label>
    <button type="button" onClick={() => void runSettings(OPS.usageDocument, projectSettingsBody(project, view))}>Read settings</button>
    <Outcome state={settings} />
    <CatalogObservation state={settings} input={settingsInput} label="Project settings response" />
    <h4>Change configuration</h4>
    <label>Configuration draft (JSON)<textarea value={draft} placeholder='{"operation":"vectors","enabled":false}'
      onInput={e => { revision.current++; setPrepared(undefined); setError(''); setDraft(e.currentTarget.value); }} /></label>
    <button type="button" disabled={blocked || !draft.trim()} onClick={() => void prepare()}>Review configuration</button>
    {error && <p role="alert">{error}</p>}
    <Outcome state={review} />
    {prepared !== undefined && <Confirm phrase="apply" action="Apply reviewed configuration" disabled={blocked}
      onConfirm={() => { setPrepared(undefined); void mutate(OPS.indexesConfigure, { configure_project: { project, request: prepared } }); }} />}
    <h4>Index operations</h4>
    <p>Read watch status on the owner connection with <code>airk --service-project {project} index watch status</code>.</p>
    <div class="row">
      {[true, false].map(paused => <button type="button" key={String(paused)} disabled={blocked}
        onClick={() => void mutate(OPS.indexesPause, { pause: { project, paused } })}>{paused ? 'Pause indexing' : 'Resume indexing'}</button>)}
      {[true, false].map(enabled => <button type="button" key={String(enabled)} disabled={blocked}
        onClick={() => void mutate(OPS.indexesWatch, { configure_watch: { project, enabled } })}>{enabled ? 'Enable watch' : 'Disable watch'}</button>)}
      <button type="button" disabled={blocked} onClick={() => void mutate(OPS.jobsEnqueue, { enqueue: { project, kind: 'rebuild' } })}>Queue reindex</button>
    </div>
    {held?.pending && <p role="status">Waiting for the original request.</p>}
    {held?.result && held.intent && <>
      <Outcome state={{ phase: 'done', operation: held.intent.operation, result: held.result, at: held.at }} />
      <details><summary>Original request and response</summary>
        <JsonBlock name="index-action.json" value={{ operation: held.intent.operation, input: held.intent.method, output: held.result }} />
      </details>
    </>}
    {held?.unknown && <p role="alert">Inspect the original request in Activity before starting another change.</p>}
  </section>;
}
