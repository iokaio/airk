// SPDX-License-Identifier: Apache-2.0
import { Fragment, h, type JSX } from 'preact';
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'preact/hooks';
import { PROJECT_SETTING_VIEWS, projectSettingsBody } from '../../vscode/src/adminUiContract';
import { presentationComponents } from '../../ui/src/presentation';
import { presentResult, type OutcomeAction } from '../../ui/src/resultPresenter';
import { JOB_STATE } from './activity';
import { call, type CallResult } from './api';
import { generatedAction } from './generatedActions';
import { body, isDigest, OPS, type Operation } from './operations';
import { resultOf, useCall } from './render';
import { useCatalogCall } from './CatalogObservation';
import { currentSession } from './session';
import { StateLabel } from './pageParts';

const ui = presentationComponents<JSX.Element>(h);
const views: Record<typeof PROJECT_SETTING_VIEWS[number], string> = {
  extraction_policy: 'File extraction',
  vector_selection: 'Meaning-based search rules',
  vector_status: 'Meaning-based search',
  roots: 'Source folders',
  scan_limits: 'File scan limits',
  quota_policy: 'Storage limits',
  quota_status: 'Storage use',
};

/** Runs `run` after `ms`; the returned function cancels it. */
export type After = (ms: number, run: () => void) => () => void;
const afterTimeout: After = (ms, run) => { const timer = window.setTimeout(run, ms); return () => window.clearTimeout(timer); };
const DROPPED_READ_PAUSE_MS = 500;
const DROPPED_READ_REPEATS = 2;

/** Whether AIRK dropped the read because its list of indexes changed meanwhile. No other reply reads like this. */
function droppedRead(result: CallResult): boolean {
  if (result.kind !== 'failed' || result.envelope.error.code !== 'usage_read_failed') return false;
  const native = record(result.envelope.error.native);
  return native?.status === 'usage_read_failed' && record(native.native)?.code === 'service_request_outcome_unknown';
}

/**
 * Makes one settings read, and makes it again after a dropped one. Only for reads: a change is never sent twice.
 * `done` gets the last answer. The returned function ends the read, and then nothing more is asked or reported.
 */
export function readSetting(read: () => Promise<CallResult>, done: (result: CallResult) => void, repeating = () => {},
  after: After = afterTimeout): () => void {
  let live = true;
  let cancelPause = () => {};
  const attempt = async (repeats: number): Promise<void> => {
    const result = await read();
    if (!live) return;
    if (repeats === 0 || !droppedRead(result)) { done(result); return; }
    repeating();
    cancelPause = after(DROPPED_READ_PAUSE_MS, () => void attempt(repeats - 1));
  };
  void attempt(DROPPED_READ_REPEATS);
  return () => { live = false; cancelPause(); };
}

/** `call` for settings reads made by a button. A later read, or leaving the page, ends the earlier one. */
function useSettingCall(): typeof call {
  const stop = useRef(() => {});
  useEffect(() => () => stop.current(), []);
  return (operation, method) => new Promise(done => {
    stop.current();
    stop.current = readSetting(() => call(operation, method), done);
  });
}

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
      ['Changes waiting to be indexed', pending(doc.pending_reindex)],
    ];
    case 'vector_status': return [
      ['Meaning-based search', onOff(doc.enabled)], ['Indexed vectors', count(doc.indexed_vectors)],
      ['Changes waiting to be indexed', pending(doc.pending_reindex)],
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
      ['Exclude from meaning-based search', policy.exclusions],
      ['Include in meaning-based search', Array.isArray(policy.inclusions) ? policy.inclusions : []],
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
  const [state, run, input] = useCatalogCall(useSettingCall());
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
      return { title: `Watching for file changes is ${watch ? 'on' : 'off'} for ${name}`, status: '' };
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
    {held?.intent?.operation === OPS.jobsEnqueue && <ChangeOutcome held={held} label={indexActionLabel(held.intent)} name={name} onJob={onActivity} check={onActivity ? { label: 'Open Jobs and logs', nextStep: `Look for a Rebuild job for ${name} around the time you requested it before trying again.`, run: () => onActivity() } : undefined} />}
  </>;
}

/** The meaning-based search value that a configuration request saves. */
const savedMeaning = (method: unknown): boolean | null => {
  const enabled = record(record(record(record(method)?.configure_project)?.request)?.configuration)?.enabled;
  return typeof enabled === 'boolean' ? enabled : null;
};

function indexActionLabel(intent: { operation: Operation; method: unknown } | null | undefined): string {
  const method = record(intent?.method);
  switch (intent?.operation) {
    case OPS.indexesConfigure:
      return savedMeaning(method) === true
        ? 'Turn on meaning-based search' : 'Turn off meaning-based search';
    case OPS.indexesPause:
      return record(method?.pause)?.paused === true ? 'Pause indexing' : 'Resume indexing';
    case OPS.indexesWatch:
      return record(method?.configure_watch)?.enabled === true ? 'Start watching' : 'Stop watching';
    default: return record(method?.enqueue)?.kind === 'rebuild' ? 'Rebuild' : 'Index update';
  }
}

/** One saved setting at a time, for the few people who need the exact values. */
export function SettingCheck({ project, name }: { project: string; name: string }): JSX.Element {
  const [view, setView] = useState<SettingView>('roots');
  if (!isDigest(project)) return <p>Index settings become available after the folder is registered.</p>;
  return <div class="form">
    <div class="row"><label class="field half">Setting to check
      <select value={view} onChange={event => setView(event.currentTarget.value as SettingView)}>
        {PROJECT_SETTING_VIEWS.map(key => <option key={key} value={key}>{views[key]}</option>)}
      </select>
    </label></div>
    <ProjectSettingObservation key={project + ':' + view} project={project} name={name} view={view} />
  </div>;
}

/** One setting as the service last reported it; `on` is null when a finished read did not report it. */
export type SettingState = { on: boolean | null; checking: boolean };

/**
 * Reads a setting while it is in view: once for each `reload` of the page, and again when `report` changes.
 * The last value stays in place for the second kind, so a row does not flicker while AIRK works.
 */
function useSetting(project: string, reload: number, inView: boolean, report: unknown, operation: Operation, method: unknown,
  pick: (result: Record<string, unknown>) => unknown): SettingState {
  const [answer, setAnswer] = useState<{ project: string; reload: number; report: unknown; on: boolean | null } | null>(null);
  const [repeating, setRepeating] = useState(false);
  const current = answer?.project === project ? answer : null;
  const wanted = inView && isDigest(project) && !(current?.reload === reload && current.report === report);
  useEffect(() => {
    if (!wanted) return;
    const stop = readSetting(() => call(operation, method), result => {
      const value = pick((result.kind === 'ok' ? record(result.envelope.result) : undefined) ?? {});
      setRepeating(false);
      setAnswer({ project, reload, report, on: typeof value === 'boolean' ? value : null });
    }, () => setRepeating(true));
    return () => { stop(); setRepeating(false); };
  }, [wanted, project, reload, report]);
  return { on: current?.on ?? null, checking: repeating || current?.reload !== reload };
}

/** Whether AIRK watches this folder for changes. */
export const useWatchSetting = (project: string, reload: number, inView: boolean): SettingState =>
  useSetting(project, reload, inView, null, OPS.indexesWatchState, body.indexesWatchState(project),
    result => result.status === 'watch' && result.project === project ? record(result.observation)?.enabled : undefined);

/** How long a saved setting waits for its job before it is read again, and how often at most. */
const SAVED_RECHECK_MS = 3_000;
const SAVED_RECHECKS = 20;

/**
 * The saved meaning-based search setting. A change takes effect when its job ends, and AIRK reports
 * that job only while it waits. So the setting is read again until it has the value that was `wanted`.
 */
function useMeaningSetting(project: string, reload: number, inView: boolean, accepted: unknown, wanted: boolean | null): SettingState {
  const [again, setAgain] = useState<{ of: unknown; reads: number }>({ of: undefined, reads: 0 });
  const reads = again.of === accepted ? again.reads : 0;
  const setting = useSetting(project, reload, inView, reads, OPS.usageDocument, projectSettingsBody(project, 'vector_status'),
    result => result.status === 'usage_document' ? record(result.document)?.enabled : undefined);
  const waiting = inView && wanted !== null && !setting.checking && setting.on !== wanted && reads < SAVED_RECHECKS;
  useEffect(() => {
    if (!waiting) return;
    const timer = window.setTimeout(() => setAgain({ of: accepted, reads: reads + 1 }), SAVED_RECHECK_MS);
    return () => window.clearTimeout(timer);
  }, [waiting, accepted, reads]);
  return setting;
}

type Change = 'pause' | 'resume' | 'watch' | 'stop-watch' | 'reindex' | 'meaning-on' | 'meaning-off';
const CHANGES: Readonly<Record<Change, { row: string; title: string; effect: string; apply: string }>> = {
  pause: { row: 'Pause indexing…', title: 'Pause indexing', apply: 'Pause indexing',
    effect: 'AIRK stops indexing changes to this folder. You can still search what is already indexed.' },
  resume: { row: 'Resume indexing…', title: 'Resume indexing', apply: 'Resume indexing', effect: 'AIRK indexes the changes that are waiting.' },
  'stop-watch': { row: 'Stop watching…', title: 'Stop watching for file changes', apply: 'Stop watching',
    effect: 'New edits are not indexed until you update the index yourself.' },
  watch: { row: 'Start watching…', title: 'Watch for file changes', apply: 'Start watching', effect: 'AIRK updates the index after you save a file.' },
  'meaning-off': { row: 'Turn off…', title: 'Turn off meaning-based search', apply: 'Apply setting', effect: 'This applies the next time AIRK indexes this folder. Text search stays.' },
  'meaning-on': { row: 'Turn on…', title: 'Turn on meaning-based search', apply: 'Apply setting', effect: 'This applies the next time AIRK indexes this folder.' },
  reindex: { row: 'Update the index…', title: 'Update the index', apply: 'Update the index', effect: 'AIRK checks this folder and indexes what changed.' },
};
const SAVED_CHANGES: Readonly<Record<string, string>> = {
  idle: 'None waiting', running: 'Indexing', pending: 'Waiting', failed: 'Failed', blocked: 'Blocked', paused: 'Paused',
};

/** Each setting with its current state and only the action that applies to it. */
export function IndexSettings({ project, name, reload, inView, indexing, watching, changes, onActivity, onChanged }: {
  project: string; name: string; reload: number; inView: boolean; indexing: SettingState; watching: SettingState;
  /** What happened to the latest saved source changes; null until it is known. */
  changes: string | null; onActivity?(job?: string): void; onChanged(): void;
}): JSX.Element {
  const [open, setOpen] = useState<Change>();
  const [review, runReview] = useCall();
  const [prepared, setPrepared] = useState<unknown>();
  const revision = useRef(0);
  const opener = useRef<HTMLElement | null>(null);
  const confirm = useRef<HTMLButtonElement>(null);
  const { session, held, blocked, mutate } = useIndexAction(project);
  const meaning = open === 'meaning-on' || open === 'meaning-off';
  useLayoutEffect(() => { if (open && (!meaning || prepared !== undefined)) confirm.current?.focus(); }, [open, prepared]);
  // The rows repeat what the service reports, so a confirmed change reads them again.
  const settled = held?.result?.kind === 'ok' ? held.result : undefined;
  const saved = held?.intent?.operation === OPS.indexesConfigure ? settled : undefined;
  const meaningState = useMeaningSetting(project, reload, inView, saved, saved ? savedMeaning(held?.intent?.method) : null);
  const seen = useRef(settled);
  useLayoutEffect(() => {
    if (settled === seen.current) return;
    seen.current = settled;
    if (settled) onChanged();
  }, [settled]);
  if (!isDigest(project)) return <section class="panel"><h2>Index settings</h2><p>Index settings become available after the folder is registered.</p></section>;
  async function choose(change: Change, button: HTMLElement) {
    opener.current = button;
    const ticket = ++revision.current;
    setPrepared(undefined);
    setOpen(change);
    if (change !== 'meaning-on' && change !== 'meaning-off') return;
    const result = await runReview(OPS.indexesPrepareConfiguration,
      { prepare_configuration: { project, draft: { operation: 'vectors', enabled: change === 'meaning-on' } } });
    if (session !== currentSession() || revision.current !== ticket || result.kind !== 'ok') return;
    const output = record(result.envelope.result);
    if (output?.status === 'configuration_prepared' && output.request) setPrepared(output.request);
  }
  function close() {
    revision.current++;
    setOpen(undefined);
    opener.current?.focus();
  }
  function apply(change: Change) {
    const request = prepared;
    close();
    if (change === 'pause' || change === 'resume') void mutate(OPS.indexesPause, { pause: { project, paused: change === 'pause' } });
    else if (change === 'watch' || change === 'stop-watch') void mutate(OPS.indexesWatch, { configure_watch: { project, enabled: change === 'watch' } });
    else if (change === 'reindex') void mutate(OPS.jobsEnqueue, { enqueue: { project, kind: 'index' } });
    else void mutate(OPS.indexesConfigure, { configure_project: { project, request } });
  }
  // A setting the service did not report keeps both of its actions and a way to read it again.
  function row(label: string, { on, checking }: SettingState, offText: string, turnOff: Change, turnOn: Change) {
    const offered = on !== null ? [on ? turnOff : turnOn] : checking ? [] : [turnOff, turnOn];
    return <div class="setting"><strong>{label}</strong>
      {checking ? <span class="muted">Checking…</span> : on === null ? <span class="muted">Not reported</span>
        : <StateLabel tone={on ? '' : 'warn'}>{on ? 'On' : offText}</StateLabel>}
      {/* Keyed by place, so a button keeps the keyboard focus when its setting changes. */}
      <span class="actions">{offered.map((change, at) => <button key={at} type="button" class="secondary" disabled={blocked || open !== undefined}
        onClick={event => void choose(change, event.currentTarget)}>{CHANGES[change].row}</button>)}
        {on === null && !checking && <button key="refresh" type="button" class="secondary" aria-label={`Refresh: ${label}`} onClick={onChanged}>Refresh</button>}</span>
    </div>;
  }
  const refused = meaning && review.phase === 'done' && prepared === undefined;
  return <section class="panel">
    <h2>Index settings</h2>
    {row('Indexing', indexing, 'Paused', 'pause', 'resume')}
    {row('Watch for file changes', watching, 'Off', 'stop-watch', 'watch')}
    {row('Meaning-based search', meaningState, 'Off', 'meaning-off', 'meaning-on')}
    <div class="setting"><strong>Saved source changes</strong>
      <span class="muted">{changes === null ? 'Checking…' : SAVED_CHANGES[changes] ?? 'Not reported'}</span>
      <span class="actions"><button type="button" class="secondary" disabled={blocked || open !== undefined}
        onClick={event => void choose('reindex', event.currentTarget)}>{CHANGES.reindex.row}</button></span>
    </div>
    {open && <div class="setting-review" role="group" aria-label={CHANGES[open].title}>
      <h3>{CHANGES[open].title}</h3>
      <p>{CHANGES[open].effect}</p>
      {meaning && review.phase === 'pending' && ui.LoadingState({ message: 'Preparing this change…' })}
      {refused && <p class="error" role="alert">AIRK could not prepare this change. Choose Cancel, then try again.</p>}
      <div class="actions">
        {(!meaning || prepared !== undefined) && <button ref={confirm} type="button" disabled={blocked} onClick={() => apply(open)}>{CHANGES[open].apply}</button>}
        <button type="button" class="secondary" onClick={close}>Cancel</button>
      </div>
      {meaning && review.phase === 'done' && ui.TechnicalDetails({ filename: 'airk-index-settings-review.json', value: review.result })}
    </div>}
    <ChangeOutcome held={held} name={name} onJob={onActivity} label={indexActionLabel(held?.intent)} />
  </section>;
}
