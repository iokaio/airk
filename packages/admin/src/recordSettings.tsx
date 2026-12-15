// SPDX-License-Identifier: Apache-2.0
import { h, type ComponentChildren, type JSX } from 'preact';
import { useEffect, useRef, useState } from 'preact/hooks';
import type { SettingsDocument } from '../../contracts-gen/i3';
import type { NativeDiagnostic } from '../../ui/src/errorCatalog';
import { presentationComponents } from '../../ui/src/presentation';
import { createNameResolver } from '../../ui/src/nameResolver';
import { fields } from '../../ui/src/workbench/search';
import type { Client, TrailPage, TrailStatus } from '../../contracts-gen/workbench_reads';
import { renderTrailPage } from '../../ui/src/workbench/runActivity';
import type { PublicManagementObservation } from '../../vscode/src/management/pageState';
import { presentResult } from '../../ui/src/resultPresenter';
import { body, OPS } from './operations';
import { useCall } from './render';
import { currentSession } from './session';
import { settingsDocumentOf } from './settingsWorkspace';

const ui = presentationComponents<JSX.Element>(h);
const classes = [
  ['activity', 'Run activity', 'Keep a history of actions observed during an agent run.'],
  ['conversation', 'Conversation records', 'Keep conversations sent from Workbench.'],
  ['brief', 'Briefs', 'Keep the context and excerpts saved for a task.'],
  ['decision', 'Decisions', 'Keep decisions and their supporting evidence.'],
  ['selectedEvidence', 'Selected evidence', 'Keep sources chosen for later review.'],
  ['changeReport', 'Change reports', 'Keep summaries of proposed and observed changes.'],
  ['reviewNote', 'Review notes', 'Keep notes saved while reviewing evidence.'],
  ['savedQuery', 'Saved searches', 'Keep searches to run again.'],
  ['reusableReadPlan', 'Workflow guides', 'Keep steps and sources for a repeatable task.'],
] as const;
const captures = { outline: 'Outline only', full_text: 'Full text' } as const;
const retentions = { days_90: '90 days', until_removed: 'Until removed' } as const;
type Capture = keyof typeof captures;
type Retention = keyof typeof retentions;
type RecordClass = (typeof classes)[number][0];
export type RecordPolicyChange = { recordClass: RecordClass; expectedRevision: string; capture?: Capture; retention?: Retention };

function allowed<T extends string>(choices: Record<T, string>, value: unknown): T | undefined {
  return typeof value === 'string' && Object.hasOwn(choices, value) ? value as T : undefined;
}

type Props = {
  document?: SettingsDocument;
  activity?: ComponentChildren;
  pending: boolean;
  diagnostic?: NativeDiagnostic;
  publicResult?: unknown;
  fullText?: boolean;
  accessUnavailable?: boolean;
  readOnlyInBrowser?: boolean;
  refresh(): void;
  save?(change: RecordPolicyChange): void;
  disclose?(enabled: boolean): void;
  recipes?(): void;
  result?: { ok: boolean; publicResult: unknown };
};

export function RecordSettings(props: Props): JSX.Element {
  const [recordClass, setClass] = useState<RecordClass>('conversation');
  const [draft, setDraft] = useState<{ capture?: Capture; retention?: Retention }>({});
  const [review, setReview] = useState<{ kind: 'settings'; revision: string } | { kind: 'disclosure'; enabled: boolean }>();
  const trigger = useRef<HTMLButtonElement>();
  const confirm = useRef<HTMLButtonElement>(null);
  const [kind, title, description] = classes.find(item => item[0] === recordClass)!;
  const revision = props.document?.revision;
  const valueOf = (setting: string) => props.document?.entries.find(entry => entry.key === 'workbench.records.' + kind + '.' + setting)?.value;
  const capture = allowed(captures, valueOf('capture'));
  const retention = allowed(retentions, valueOf('retention'));
  const nextCapture = capture && draft.capture !== capture ? draft.capture : undefined;
  const nextRetention = retention && draft.retention !== retention ? draft.retention : undefined;
  const stale = review?.kind === 'settings' && review.revision !== revision || review?.kind === 'disclosure' && review.enabled === props.fullText;
  useEffect(() => { if (review && !stale) confirm.current?.focus(); }, [review, stale]);
  function close() { setReview(undefined); trigger.current?.focus(); }

  return <section aria-label="Record settings">
    {props.readOnlyInBrowser && <div class="panel">
      <p>Read-only in the browser. In VS Code, open AIRK Management, then Record settings to change capture, retention or access.</p>
    </div>}
    {ui.Toolbar({ label: 'Record settings actions', items: [
      <button type="button" class="secondary" disabled={props.pending} onClick={props.refresh}>Check again</button>,
      props.recipes ? <button type="button" class="secondary" onClick={props.recipes}>Saved searches and workflow guides</button> : '',
    ] })}
    {props.pending && ui.LoadingState({ message: 'Reading saved settings…' })}
    {props.diagnostic && ui.Outcome(presentResult({ phase: 'error', diagnostic: props.diagnostic,
      context: { action: 'reading record settings', dispatch: 'read' } }, {
      title: 'Record settings', pending: 'Reading saved settings…', success: () => ({ title: '', status: '' }),
    }))}
    {!props.pending && !props.diagnostic && !props.document && ui.EmptyState({ title: 'Record settings are unavailable',
      description: 'Check the local service to read the saved policy.' })}
    {props.document && <section class="panel">
      <h2>{title}</h2>
      <p>{description} The policy applies to this AIRK installation.</p>
      <label class="field">Record class
        <select value={recordClass} disabled={props.pending} onChange={event => {
          setClass(event.currentTarget.value as RecordClass);
          setDraft({});
          setReview(undefined);
        }}>{classes.map(([id, label]) => <option key={id} value={id}>{label}</option>)}</select>
      </label>
      {props.readOnlyInBrowser ? <dl class="summary">
        {capture && <><dt>Capture</dt><dd>{captures[capture]}</dd></>}
        {retention && <><dt>Retention</dt><dd>{retentions[retention]}</dd></>}
      </dl> : <div class="row">
        {capture && <label class="field">Capture
          <select value={draft.capture ?? capture} disabled={!props.save || props.pending} onChange={event => {
            setDraft(previous => ({ ...previous, capture: allowed(captures, event.currentTarget.value) }));
            setReview(undefined);
          }}>{Object.entries(captures).map(([id, label]) => <option key={id} value={id}>{label}</option>)}</select>
        </label>}
        {retention && <label class="field">Retention
          <select value={draft.retention ?? retention} disabled={!props.save || props.pending} onChange={event => {
            setDraft(previous => ({ ...previous, retention: allowed(retentions, event.currentTarget.value) }));
            setReview(undefined);
          }}>{Object.entries(retentions).map(([id, label]) => <option key={id} value={id}>{label}</option>)}</select>
        </label>}
      </div>}
      {props.save && <button type="button" disabled={!revision || !(nextCapture || nextRetention) || props.pending} onClick={event => {
        trigger.current = event.currentTarget;
        if (revision) setReview({ kind: 'settings', revision });
      }}>Review changes</button>}
      {review?.kind === 'settings' && !stale && <section class="panel">
        <h3>Review changes to {title.toLowerCase()}</h3>
        {capture && nextCapture && <p>Capture changes from {captures[capture]} to {captures[nextCapture]}.</p>}
        {retention && nextRetention && <p>Retention changes from {retentions[retention]} to {retentions[nextRetention]}.</p>}
        <div class="actions">
          <button ref={confirm} type="button" disabled={props.pending} onClick={() => {
            props.save?.({ recordClass, expectedRevision: review.revision, capture: nextCapture, retention: nextRetention });
            close();
          }}>Apply changes</button>
          <button type="button" class="secondary" onClick={close}>Cancel</button>
        </div>
      </section>}
      {stale && <p role="alert">The saved policy changed. Review the current values before applying your draft.</p>}
    </section>}
    {(props.fullText !== undefined || props.accessUnavailable) && <section class="panel">
      <h2>Access by other local programs</h2>
      {props.accessUnavailable && <p>AIRK could not check whether other local programs can read full saved-record text. Check again to retry.</p>}
      {props.fullText !== undefined && <p>Programs running under your account {props.fullText ? 'can request full saved-record text.' : 'receive outlines through ordinary record reads.'}</p>}
      {props.disclose && props.fullText !== undefined && <button type="button" class="secondary" disabled={props.pending} onClick={event => {
        trigger.current = event.currentTarget;
        setReview({ kind: 'disclosure', enabled: !props.fullText });
      }}>Review access</button>}
      {review?.kind === 'disclosure' && props.fullText !== undefined && !stale && <section class="panel">
        <h3>{review.enabled ? 'Allow local programs to read full text' : 'Restrict access to full text'}</h3>
        <p>This affects programs running under your account that request saved records from AIRK.</p>
        <div class="actions">
          <button ref={confirm} type="button" disabled={props.pending} onClick={() => { props.disclose?.(review.enabled); close(); }}>
            {review.enabled ? 'Allow full text' : 'Restrict full text'}
          </button>
          <button type="button" class="secondary" onClick={close}>Cancel</button>
        </div>
      </section>}
    </section>}
    {!props.save && !props.readOnlyInBrowser && <details><summary>How to change these settings</summary>
      <p>In the VS Code Command Palette, open AIRK Management and choose Record settings. Review capture, retention or access there.</p>
    </details>}
    {props.activity}
    {props.result && (props.result.ok ? <p role="status">Record settings were saved.</p>
      : <p role="alert">AIRK could not confirm the change. Check the current record settings before applying it again.</p>)}
    {props.result && ui.TechnicalDetails({ filename: 'airk-record-settings-change.json', value: props.result.publicResult })}
    {props.publicResult !== undefined && ui.TechnicalDetails({ filename: 'airk-record-settings.json', value: props.publicResult })}
  </section>;
}

type ActivityProps = {
  folders: readonly { id: string; name: string; kind: 'index' | 'set'; folder?: string }[];
  observations: readonly PublicManagementObservation[];
  pending: boolean;
  scope?: unknown;
  chooseFolders(): void;
  list(index: string, after?: string): void;
  read(index: string, session: string, cursor?: string): void;
  remove?(index: string, session: string, review?: string): void;
};

const clientNames: Record<Client, string> = {
  claude_code: 'Claude Code', codex: 'Codex', copilot: 'GitHub Copilot', grok: 'Grok', antigravity: 'Google Antigravity',
};
const statuses: Record<TrailStatus, string> = {
  found: 'Saved activity', empty: 'No activity matched this session', recording_off: 'Activity recording is off',
  unsupported_client: 'This agent did not support activity recording', not_indexed: 'This folder is unavailable',
  no_session: 'This session is no longer available',
};

function trailPage(row?: PublicManagementObservation): TrailPage | undefined {
  const packet = fields(fields(row?.output).structuredContent);
  const result = fields(packet.result);
  if (row?.ok && packet.schema === 'airk.workbench.trail-query/1' && typeof result.status === 'string'
    && Object.hasOwn(statuses, result.status) && Array.isArray(result.events) && Array.isArray(result.gaps)) {
    return result as unknown as TrailPage;
  }
}

const dateText = (value: unknown): string | undefined => typeof value === 'number' && Number.isFinite(new Date(value).getTime())
  ? new Date(value).toLocaleString() : undefined;
const knownId = (value: unknown): value is string => typeof value === 'string' && /^(?!0+$)[a-f0-9]{32}$/.test(value);

export function SavedRunActivity(props: ActivityProps): JSX.Element {
  const [folderId, setFolder] = useState('');
  const [session, setSession] = useState('');
  const folders = props.folders.filter(row => row.kind === 'index');
  const folder = folders.find(row => row.id === folderId) ?? folders[0];
  const index = folder?.id;
  const scope = JSON.stringify(props.scope);
  const scoped = props.observations.filter(row => scope !== undefined && JSON.stringify(fields(row.input).selection) === scope);
  const lists = scoped.filter(row => row.operation === 'agents.sessions' && fields(row.input).index === index);
  const queries = scoped.filter(row => row.operation === 'trail_query' && fields(fields(fields(row.input).request).arguments).recording_index === index);
  const argumentsOf = (row: PublicManagementObservation) => fields(fields(fields(row.input).request).arguments);
  let roster: string[] = [];
  let nextFolderPage: string | undefined;
  let scanLimited = false;
  for (const row of lists) {
    const output = fields(row.output);
    if (!row.ok || output.schema !== 'airk.workbench.trail-sessions/1' || output.index_id !== index || !Array.isArray(output.sessions)) continue;
    if (!fields(row.input).after) { roster = []; scanLimited = false; }
    roster = [...new Set([...roster, ...output.sessions.filter(knownId)])];
    nextFolderPage = knownId(output.next_after) ? output.next_after : undefined;
    scanLimited ||= output.scan_limited === true;
  }
  const names = createNameResolver(roster.map((id, ordinal) => {
    const metadata = [...queries].reverse().find(row => argumentsOf(row).session === id && row.ok);
    const first = trailPage(metadata)?.events[0]?.row;
    const client = first?.witness?.client;
    const at = first?.observed_at_ms;
    const date = dateText(at);
    const name = date ? [client && clientNames[client], date].filter(Boolean).join(' · ') : `Saved session ${ordinal + 1}`;
    return { kind: 'session', id, name, folder: folder?.folder, at };
  }));
  const reads = queries.filter(row => argumentsOf(row).session === session && argumentsOf(row).limit !== 1);
  const latest = reads.at(-1);
  const page = trailPage(latest);
  const editorChanges = scoped.filter(row => row.operation.startsWith('agents.sessions.') && fields(row.input).index === index
    && fields(row.input).session === session);
  const removal = editorChanges.at(-1);
  const preparation = removal?.ok && removal.operation === 'agents.sessions.preview' ? fields(removal.output) : undefined;
  const preparedPlan = fields(preparation?.plan);
  const removeReview = props.remove && preparation?.index_id === index && preparedPlan.session_id === session
    && typeof preparedPlan.event_count === 'number' && knownId(preparation.review) ? preparation.review : undefined;
  const reviewedControl = useRef<HTMLButtonElement>(null);
  const confirmRemoval = useRef<HTMLButtonElement>(null);
  const [dismissed, dismiss] = useState<string>();
  useEffect(() => { if (removeReview && dismissed !== removeReview) confirmRemoval.current?.focus(); }, [removeReview, dismissed]);
  const lastInitial = reads.map(row => !argumentsOf(row).cursor).lastIndexOf(true);
  const pages = reads.slice(Math.max(lastInitial, 0)).flatMap(row => {
    const loaded = trailPage(row);
    return loaded ? [loaded] : [];
  });
  const events = new Map(pages.flatMap(loaded => loaded.events.map(item => [item.row.id, item] as const)));
  const failure = latest?.ok === false ? latest : lists.at(-1)?.ok === false ? lists.at(-1) : undefined;
  return <details class="panel">
    <summary>Browse saved run activity</summary>
    {!index ? ui.EmptyState({ title: 'Choose a folder to read saved activity',
      description: 'Saved activity is available for folders selected in this window.',
      action: { label: 'Open Workspaces', run: props.chooseFolders } })
      : <>
        <div class="row">
          <label class="field">Recording folder <select value={index} disabled={props.pending} onChange={event => {
            setFolder(event.currentTarget.value);
            setSession('');
          }}>
            {folders.map(row => <option key={row.id} value={row.id}>{row.name}</option>)}
          </select></label>
          <button type="button" class="secondary" disabled={props.pending} onClick={() => { setSession(''); props.list(index); }}>Check saved sessions</button>
        </div>
        {props.pending && ui.LoadingState({ message: 'Reading saved activity…' })}
        {failure && ui.Outcome(presentResult({ phase: 'error', diagnostic: { code: failure.nativeError?.code ?? failure.error },
          context: { action: 'reading saved activity', dispatch: 'read' } }, {
          title: 'Saved run activity', pending: 'Reading saved activity…', success: () => ({ title: '', status: '' }),
        }))}
        {lists.at(-1)?.ok === true && !roster.length && ui.EmptyState({ title: 'No saved sessions in this scan' })}
        {roster.length > 0 && <div class="row">
          <label class="field">Saved session <select value={session} disabled={props.pending} onChange={event => setSession(event.currentTarget.value)}>
            <option value="">Choose a saved session</option>
            {roster.map(id => <option key={id} value={id}>{names.resolve('session', id).label}</option>)}
          </select></label>
          <button type="button" class="secondary" disabled={!roster.includes(session) || props.pending}
            onClick={() => props.read(index, session)}>Read activity</button>
          {props.remove && <button ref={reviewedControl} type="button" class="secondary" disabled={!roster.includes(session) || props.pending}
            onClick={() => { dismiss(undefined); props.remove?.(index, session); }}>Review session removal</button>}
        </div>}
        {removeReview && dismissed !== removeReview && <section class="panel">
          <h3>Remove saved activity</h3>
          <p>{names.resolve('session', session).label} · {folder?.name}</p>
          <p>Remove {String(preparedPlan.event_count)} saved activity {preparedPlan.event_count === 1 ? 'event' : 'events'} from this session.</p>
          <div class="actions">
            {!page && <button type="button" class="secondary" disabled={props.pending}
              onClick={() => props.read(index, session)}>Read saved events</button>}
            <button ref={confirmRemoval} type="button" disabled={props.pending}
              onClick={() => props.remove?.(index, session, removeReview)}>Remove saved activity</button>
            <button type="button" class="secondary" onClick={() => { dismiss(removeReview); reviewedControl.current?.focus(); }}>Cancel</button>
          </div>
        </section>}
        {removal?.operation === 'agents.sessions.apply' && removal.ok && <p role="status">The reviewed activity was removed. Check saved sessions for the current list.</p>}
        {removal?.ok === false && <p role="alert">AIRK could not confirm removal. Check saved sessions before reviewing again.</p>}
        {scanLimited && <p>Some sessions were outside this scan.</p>}
        {nextFolderPage && <button type="button" class="secondary" disabled={props.pending}
          onClick={() => props.list(index, nextFolderPage)}>Load more sessions</button>}
        {page && <section class="panel" aria-label="Run activity timeline">
          <h3>{statuses[page.status]}</h3>
          <p>{page.recording === 'on' ? 'Recording on' : page.recording === 'off' ? 'Recording off' : 'Recording status unavailable'}
            {' · '}{page.client_coverage === 'supported' ? 'Supported agent' : page.client_coverage === 'unsupported' ? 'Agent capture unavailable' : 'Agent coverage unavailable'}
            {' · '}{page.disclosed_capture === 'full_text' ? 'Full text' : 'Outline only'}</p>
          {renderTrailPage<JSX.Element>(h, {
            ...page,
            events: [...events.values()],
            gaps: pages.flatMap(loaded => loaded.gaps),
            unavailable: pages.flatMap(loaded => loaded.unavailable ?? []),
            write_folder_outside_project: pages.some(loaded => loaded.write_folder_outside_project),
          }, { pending: props.pending, onMore: cursor => props.read(index, session, cursor) })}
        </section>}
        {(lists.length > 0 || queries.length > 0 || editorChanges.length > 0) && ui.TechnicalDetails({
          filename: 'airk-run-activity.json', value: { sessionList: lists, observations: queries, removals: editorChanges },
        })}
      </>}
  </details>;
}

export function BrowserRecordSettings(): JSX.Element {
  const [state, run] = useCall();
  const session = currentSession();
  const refresh = () => void run(OPS.agentsSettings, body.agentSettings(''));
  useEffect(refresh, [session]);
  const reply = state.phase === 'done' ? state.result : undefined;
  const document = reply ? settingsDocumentOf(reply) ?? undefined : undefined;
  const error = reply?.kind === 'failed' ? reply.envelope.error : undefined;
  return <RecordSettings document={document} pending={state.phase === 'pending'} refresh={refresh} readOnlyInBrowser
    diagnostic={reply && !document ? { code: error?.code, class: error?.class, retryable: error?.retryable,
      retry_after_ms: error?.retry_after_ms ?? undefined } : undefined}
    publicResult={reply?.kind === 'ok' || reply?.kind === 'failed' ? reply.envelope : undefined} />;
}
