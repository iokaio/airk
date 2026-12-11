// SPDX-License-Identifier: Apache-2.0
import { Fragment, h, type JSX } from 'preact';
import { useLayoutEffect, useMemo, useRef, useState } from 'preact/hooks';
import { PROJECT_SETTING_VIEWS, projectSettingsBody } from '../../vscode/src/adminUiContract';
import { presentationComponents } from '../../ui/src/presentation';
import { presentResult, type OutcomeAction } from '../../ui/src/resultPresenter';
import { JOB_STATE } from './activity';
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

export type SettingView = typeof PROJECT_SETTING_VIEWS[number];
type SettingFact = readonly [string, string];

function record(value: unknown): Record<string, unknown> | undefined {
  return value && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : undefined;
}

function settingFacts(view: SettingView, value: unknown): SettingFact[] {
  const doc = record(value);
  if (!doc) return [];
  const policy = record(doc.policy);
  const count = (value: unknown, unit = '') => typeof value === 'number' && Number.isFinite(value)
    ? value.toLocaleString() + unit : 'Not reported';
  const onOff = (value: unknown) => value === true ? 'On' : value === false ? 'Off' : 'Not reported';
  const pending = (value: unknown) => value === true ? 'Yes' : value === false ? 'No' : 'Not reported';
  const detail = (value: unknown) => {
    const choices = { essential: 'Essential', agent_lean: 'Agent lean', balanced: 'Balanced', detailed: 'Detailed' };
    return typeof value === 'string' && Object.hasOwn(choices, value) ? choices[value as keyof typeof choices] : 'Not reported';
  };
  const paths = (value: unknown) => {
    const entries = record(value);
    if (!entries) return 'Not reported';
    const values = Object.values(entries).filter((path): path is string => typeof path === 'string');
    return values.length ? values.join(', ') : 'None';
  };
  switch (view) {
    case 'extraction_policy': return [
      ['Configured detail', detail(doc.configured_detail)], ['Indexed detail', detail(doc.published_detail)],
      ['Extraction rules', count(Array.isArray(policy?.rules) ? policy.rules.length : undefined)],
      ['Extraction changes waiting to be indexed', pending(doc.pending_reindex)],
    ];
    case 'vector_selection': return [
      ['Exclusions', count(Array.isArray(policy?.exclusions) ? policy.exclusions.length : undefined)],
      ['Inclusions', count(Array.isArray(policy?.inclusions) ? policy.inclusions.length : policy ? 0 : undefined)],
      ['Semantic settings waiting to be indexed', pending(doc.pending_reindex)],
    ];
    case 'vector_status': return [
      ['Semantic indexing', onOff(doc.enabled)], ['Indexed vectors', count(doc.indexed_vectors)],
      ['Semantic settings waiting to be indexed', pending(doc.pending_reindex)],
    ];
    case 'roots': return [
      ['Primary folder', typeof doc.primary_root === 'string' ? doc.primary_root : 'Not reported'],
      ['Additional folders configured', paths(doc.configured)], ['Additional folders indexed', paths(doc.indexed)],
      ['Indexed version', count(doc.generation)], ['Folder changes waiting to be indexed', pending(doc.pending_index)],
    ];
    case 'scan_limits': return [
      ['Per-file limit', count(doc.file_bytes, ' bytes')], ['Total file size limit', count(doc.corpus_bytes, ' bytes')],
      ['Extracted text limit', count(doc.extracted_bytes, ' bytes')], ['Files allowed', count(doc.files)],
      ['Maximum entries to scan', count(doc.discovery_entries)], ['Read limit', count(doc.read_bytes, ' bytes')],
    ];
    case 'quota_policy': return [
      ['Storage limit', count(doc.root_bytes, ' bytes')], ['Default limit per index', count(doc.default_collection_bytes, ' bytes')],
    ];
    case 'quota_status': return [
      ['Storage used', count(doc.used_bytes, ' bytes')], ['Storage reserved', count(doc.reserved_bytes, ' bytes')],
      ['Storage limit', count(doc.root_limit_bytes, ' bytes')], ['Active reservations', count(doc.active_reservations)],
    ];
  }
}

const ruleCriteria = [
  ['path', 'Path'], ['prefix', 'Folder'], ['path_prefix', 'Folder'], ['basename', 'File name'],
  ['suffix', 'File ending'], ['configuration', 'Build configuration'], ['language', 'Language'],
] as const;

function ruleMatches(fields: Record<string, unknown> | undefined): string[] {
  return ruleCriteria.flatMap(([key, label]) => {
    const value = fields?.[key];
    return typeof value === 'string' && value.length ? [label + ': ' + value] : [];
  });
}

type RuleRow = { key: string; matches: string[]; action: string };
function configuredRules(view: SettingView, document: unknown): RuleRow[] | undefined {
  const doc = record(document), policy = record(doc?.policy);
  if (view === 'extraction_policy' && Array.isArray(policy?.rules)) {
    const adapters = Array.isArray(doc?.adapters) ? doc.adapters.map(adapter => record(record(adapter)?.profile)) : [];
    return policy.rules.map((entry, index) => {
      const rule = record(entry);
      const selector = record(rule?.selector);
      const matches = ruleMatches(selector);
      if (selector?.kind === 'scoped' && matches.length === 0) matches.push('All folders in this index');
      if (typeof rule?.case_sensitive === 'boolean') matches.push(rule.case_sensitive ? 'Case-sensitive match' : 'Case-insensitive match');
      const profile = adapters.find(profile => typeof rule?.adapter_id === 'string' && profile?.adapter_id === rule.adapter_id);
      const language = profile?.language;
      const treatment = typeof language === 'string' ? language === 'cpp' ? 'C++' : language === 'c' ? 'C' : language : undefined;
      return { key: String(index), matches, action: treatment ? 'Extract as ' + treatment : 'Use custom extraction' };
    });
  }
  if (view === 'vector_selection' && Array.isArray(policy?.exclusions)) {
    const groups = [
      ['Exclude from semantic indexing', policy.exclusions],
      ['Include in semantic indexing', Array.isArray(policy.inclusions) ? policy.inclusions : []],
    ] as const;
    return groups.flatMap(([action, rules]) => rules.map((value, index) => {
      const rule = record(value);
      const matches = ruleMatches(rule);
      // Adapter-only rules remain identifiable without showing registry keys.
      if (typeof rule?.adapter === 'string') {
        const adapter = rule.adapter;
        matches.push(adapter === 'cpp' ? 'C++ files' : adapter === 'c' ? 'C files' : 'Files using the ' + adapter.replaceAll('-', ' ') + ' reader');
      }
      return { key: action + index, matches, action };
    }));
  }
  return undefined;
}

export function ProjectSettingObservation({ project, name, view, label = 'Check settings' }: {
  project: string; name: string; view: SettingView; label?: string;
}) {
  const [state, run, input] = useCatalogCall();
  const result = record(resultOf(state));
  const facts = result?.status === 'usage_document' ? settingFacts(view, result.document) : [];
  const rules = result?.status === 'usage_document' ? configuredRules(view, result.document) : undefined;
  return <>
    <button type="button" disabled={state.phase === 'pending'} onClick={() => void run(OPS.usageDocument, projectSettingsBody(project, view))}>
      {state.phase === 'done' && state.result.kind !== 'ok' ? 'Check again' : label}
    </button>
    {state.phase === 'pending' && ui.LoadingState({ message: 'Checking index settings…' })}
    {state.phase === 'done' && <>
      {facts.length ? <section aria-label={views[view] + ' for ' + name}>
        <h4>{views[view]} for {name}</h4>
        <dl class="summary">{facts.filter(([, value]) => rules?.length !== 0 || value !== '0')
          .map(([label, value]) => <Fragment key={label}><dt>{label}</dt><dd>{value}</dd></Fragment>)}</dl>
        {rules?.length ? ui.CompactTable({
          label: 'Configured matching rules', rows: rules, key: row => row.key,
          columns: [
            { label: 'Applies to', cell: row => row.matches.length ? <ul>{row.matches.map(match => <li key={match}>{match}</li>)}</ul>
              : 'Match criteria unavailable' },
            { label: 'Action', cell: row => row.action },
          ],
        }) : rules?.length === 0 ? <p>No matching rules are configured.</p> : null}
      </section> : <p role="alert">AIRK could not read the selected settings for {name}.</p>}
      {ui.TechnicalDetails({ filename: 'airk-index-settings.json', value: { input, result: state.result } })}
    </>}
  </>;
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
    catch { result = { kind: 'transport', status: null, message: 'The original outcome was unavailable.' }; }
    owner.settle(intent, result, Date.now());
  };
  return { session, held, blocked, mutate };
}

function ChangeOutcome({ held, label, name, check, onJob }: {
  held: ReturnType<typeof useIndexAction>['held']; label: string; name: string;
  check?: OutcomeAction & { nextStep: string }; onJob?(job: string): void;
}) {
  if (!held?.intent) return null;
  const result = held.result;
  const failure = result?.kind === 'failed' ? result.envelope.error : undefined;
  const request = result?.kind === 'ok' ? result.envelope.request?.state : undefined;
  const value = result?.kind === 'ok' ? record(result.envelope.result) : undefined;
  const job = record(value?.job);
  const jobState = typeof job?.state === 'string' ? JOB_STATE[job.state]?.text : undefined;
  const jobId = typeof job?.id === 'string' && isDigest(job.id) ? job.id : undefined;
  const jobAction = jobId && onJob ? { label: 'View job', run: () => onJob(jobId) } : undefined;
  const target = `${label} for ${name}`;
  const observed = (phase: 'submitted' | 'accepted' | 'success') => {
    if (jobState) return { title: label === 'Rebuild' || label === 'Index update'
      ? `${label} ${jobState.toLowerCase()} for ${name}` : target,
      status: phase === 'submitted' ? 'AIRK has yet to confirm the request.'
        : label === 'Rebuild' || label === 'Index update' ? '' : 'Configuration job: ' + jobState + '.', action: jobAction };
    const paused = record(value?.project)?.paused;
    const watch = record(value?.observation)?.enabled;
    if (held.intent?.operation === OPS.indexesPause && typeof paused === 'boolean') {
      return { title: `Indexing ${paused ? 'paused' : 'resumed'} for ${name}`, status: '' };
    }
    if (held.intent?.operation === OPS.indexesWatch && typeof watch === 'boolean') {
      return { title: `Source watching ${watch ? 'on' : 'off'} for ${name}`, status: '' };
    }
    return { title: target, status: phase === 'submitted' ? 'Request sent. AIRK has yet to confirm it.'
      : phase === 'accepted' ? 'AIRK accepted the request. Completion was not reported.'
      : request === 'completed' ? 'AIRK confirmed the request completed. No further status was reported.'
      : 'AIRK returned no confirmed result for this change.', action: jobAction };
  };
  const view = presentResult(held.pending ? { phase: 'loading' }
    : result?.kind === 'ok' && !held.unknown && request !== 'refused'
      ? { phase: request === 'submitted' || request === 'accepted' ? request : 'success', value: null }
      : { phase: 'error', diagnostic: { code: failure?.code, class: failure?.class ?? (request === 'refused' ? 'refused' : undefined) },
        context: { action: label.toLowerCase(), target: name, dispatch: held.unknown ? 'unknown' : 'not-sent' } }, {
    title: target, pending: target + ' is being submitted…',
    submitted: () => observed('submitted'), accepted: () => observed('accepted'), success: () => observed('success'),
    errorTitle: () => held.unknown ? `${target} could not be confirmed` : `${target} could not be completed`,
    recover: (_diagnostic, unknown) => unknown ? check : undefined,
  });
  if (held.unknown && check) view.nextStep = check.nextStep;
  return ui.Outcome(view, result ? { filename: 'airk-index-change.json', value: { input: held.intent.method, result } } : undefined);
}

export function ReindexAction({ project, name = 'this folder', onActivity }: { project: string; name?: string; onActivity?(job?: string): void }) {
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
    {held?.intent?.operation === OPS.jobsEnqueue && <ChangeOutcome held={held} label="Rebuild" name={name} onJob={onActivity} check={onActivity ? { label: 'Open Jobs and logs', nextStep: `Look for a Rebuild job for ${name} around the time you requested it before trying again.`, run: () => onActivity() } : undefined} />}
  </>;
}

function indexActionLabel(intent: { operation: Operation; method: unknown } | null | undefined): string {
  const method = record(intent?.method);
  switch (intent?.operation) {
    case OPS.indexesConfigure:
      return record(record(record(method?.configure_project)?.request)?.configuration)?.enabled === true
        ? 'Turn on semantic indexing' : 'Turn off semantic indexing';
    case OPS.indexesPause:
      return record(method?.pause)?.paused === true ? 'Pause indexing' : 'Resume indexing';
    case OPS.indexesWatch:
      return record(method?.configure_watch)?.enabled === true ? 'Start source watching' : 'Stop source watching';
    default: return 'Index update';
  }
}

export function CatalogProjectSettings({ project, name, onActivity }: { project: string; name: string; onActivity?(job?: string): void }) {
  const [view, setView] = useState<SettingView>('roots');
  const [enabled, setEnabled] = useState<boolean>();
  const [review, runReview] = useCall();
  const [prepared, setPrepared] = useState<{ request: unknown; previous: unknown; enabled: boolean; observation: CallResult }>();
  const [currentSetting, readCurrentSetting] = useCall();
  const [action, setAction] = useState<'pause' | 'resume' | 'watch' | 'stop-watch' | 'reindex'>();
  const revision = useRef(0);
  const { session, held, blocked, mutate } = useIndexAction(project);
  if (!isDigest(project)) return <p>Index settings become available after the folder is registered.</p>;
  const prepare = async () => {
    if (enabled === undefined) return;
    const ticket = ++revision.current;
    setPrepared(undefined);
    const observation = await readCurrentSetting(OPS.usageDocument, projectSettingsBody(project, 'vector_status'));
    if (session !== currentSession() || revision.current !== ticket) return;
    const document = observation.kind === 'ok' ? record(record(observation.envelope.result)?.document) : undefined;
    const result = await runReview(OPS.indexesPrepareConfiguration, { prepare_configuration: { project, draft: { operation: 'vectors', enabled } } });
    if (session !== currentSession() || revision.current !== ticket || result.kind !== 'ok') return;
    const output = result.envelope.result as { status?: string; request?: unknown } | null;
    if (output?.status === 'configuration_prepared' && output.request) {
      setPrepared({ request: output.request, previous: document?.enabled, enabled, observation });
    }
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
      <select value={view} onChange={event => setView(event.currentTarget.value as SettingView)}>
        {PROJECT_SETTING_VIEWS.map(key => <option key={key} value={key}>{views[key]}</option>)}
      </select>
    </label>
    <ProjectSettingObservation key={project + ':' + view} project={project} name={name} view={view} />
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
    <button type="button" disabled={blocked || enabled === undefined || review.phase === 'pending' || currentSetting.phase === 'pending'} onClick={() => void prepare()}>Review change</button>
    {(review.phase === 'pending' || currentSetting.phase === 'pending') && ui.LoadingState({ message: 'Preparing the settings review…' })}
    {review.phase === 'done' && review.result.kind !== 'ok' && <p role="alert">AIRK could not prepare this change. Check the current index settings.</p>}
    {prepared !== undefined && <section class="panel">
      <h4>Turn semantic indexing {prepared.enabled ? 'on' : 'off'} for {name}</h4>
      <dl class="summary">
        <dt>Current setting</dt><dd>{prepared.previous === true ? 'On' : prepared.previous === false ? 'Off' : 'Not reported'}</dd>
        <dt>Proposed setting</dt><dd>{prepared.enabled ? 'On' : 'Off'}</dd>
      </dl>
      <p>This setting applies when AIRK indexes this folder.</p>
      {ui.TechnicalDetails({ filename: 'airk-current-semantic-setting.json', value: prepared.observation })}
      <div class="actions">
        <button type="button" disabled={blocked} onClick={() => {
          setPrepared(undefined);
          void mutate(OPS.indexesConfigure, { configure_project: { project, request: prepared.request } });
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
    <ChangeOutcome held={held} name={name} onJob={onActivity} label={indexActionLabel(held?.intent)} />
  </section>;
}
