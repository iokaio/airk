// SPDX-License-Identifier: Apache-2.0
import type { JSX } from 'preact';
import { useId, useLayoutEffect, useRef, useState } from 'preact/hooks';
import type {
  AgentSetupPreview, AgentSetupStatus, ClientConfig, ClientReview,
  ConnectionReport, ServiceNeed, StartupChange, StartupReview, StartupStatus,
} from '../../../contracts-gen/i3';
import { pathOf, topicPath } from '../address';
import { isUnconfirmedChange } from '../api';
import { visibleText } from '../helpText';
import { Link, type Go } from '../navigation';
import { pageHost, type AgentSetupCalls } from '../pageHost';
import { pickReply, rec, str, type Reply } from './native';
import { Button, CopyButton, Notice, Pill, Switch, Trouble, focusSoon, useAction, useRead } from './parts';
import { CLIENTS, type SkillClient } from './skills';

type Operation = keyof AgentSetupCalls;
type Review = { kind: 'entry'; requested: AgentSetupPreview; shown: ClientReview }
  | { kind: 'startup'; shown: StartupReview };

export async function request<T>(calls: AgentSetupCalls, operation: Operation, body: object, test: (value: Record<string, unknown>) => boolean, signal?: AbortSignal): Promise<Reply<T>> {
  const reply = await calls[operation](body, signal);
  if (reply.kind === 'failed') {
    const message = str(rec(reply.envelope.error.native)?.message);
    if (message) {
      const code = reply.envelope.error.code;
      const shown = code === 'login_startup_ownership_unproven'
        ? visibleText(message).replace(/[\t\n]/g, character => character === '\t' ? '\\u{9}' : '\\u{a}')
        : visibleText(message);
      return { ok: false, failure: { code, message: shown, unknown: isUnconfirmedChange(reply) } };
    }
  }
  return pickReply(reply, 'checking Agent setup', value => test(value) ? value as unknown as T : null);
}

export const setupStatus = (data: Record<string, unknown>) => !!str(data.endpoint) && Array.isArray(data.clients) && Array.isArray(data.choices);
const startupStatus = (data: Record<string, unknown>) => !!rec(data.login) && typeof data.keep_running === 'boolean' && Array.isArray(data.needed_by);
const configuration = (data: Record<string, unknown>) => typeof data.file === 'string' && typeof data.text === 'string';
export const connectionReport = (data: Record<string, unknown>) => Array.isArray(data.stages) && data.stages.length === 5 && typeof data.verified === 'boolean';
export const stageNames: Readonly<Record<string, string>> = { service: 'Local service', endpoint: 'Endpoint', access: 'Default search location', index: 'Index', retrieval: 'Read a citation' };
const stageWords: Readonly<Record<string, string>> = { passed: 'Passed', failed: 'Failed', skipped: 'Skipped', not_testable: 'Could not test' };
export const manualOnly = new Set(['client_file_unreadable', 'client_edit_refused', 'client_change_unfinished', 'client_folder_missing', 'client_entry_unsupported']);

const reviewConnection = new Set(['client_entry_missing', 'client_entry_outdated', 'default_not_set']);
const runningReasons: Readonly<Record<ServiceNeed, string>> = {
  watched_folders: 'watched folders',
  work: 'running or queued work',
  connection: 'open connections',
  browser_session: 'signed-in browsers',
};
const reasonList = new Intl.ListFormat('en', { style: 'long', type: 'conjunction' });

function TestReport({ report, connect }: { report: ConnectionReport; connect: { href: string; follow(): void } }): JSX.Element {
  const location = report.verified ? report.location : null;
  const citation = report.verified ? report.citation : null;
  const lines = citation?.lines;
  return <>
    <div class="section-head"><h3>Test connection</h3><Pill tone={report.verified ? 'good' : 'wait'}>{report.verified ? 'AIRK answered' : 'Needs review'}</Pill></div>
    {location && <p class="muted agent-tested-location" aria-label="Verified default search location">
      {visibleText(location.name)} · {location.folders} {location.folders === 1 ? 'folder' : 'folders'}
    </p>}
    <ol class="agent-stages">
      {report.stages.map(stage => <li key={stage.stage} class="agent-stage">
        <div class="section-head"><strong>{stageNames[stage.stage]}</strong>
          <Pill tone={stage.state === 'passed' ? 'good' : stage.state === 'skipped' ? 'quiet' : 'wait'}>{stageWords[stage.state]}</Pill></div>
        <p class="muted">{visibleText(stage.message)}</p>
        {stage.stage === 'retrieval' && citation && <p class="agent-citation"><code>
          {visibleText(citation.path)}{lines && ':' + lines.start + (lines.end === lines.start ? '' : '–' + lines.end)}
        </code></p>}
        {reviewConnection.has(stage.code) ? <p>Choose a default search location and select <a href={connect.href} onClick={event => {
          event.preventDefault();
          connect.follow();
        }}>Connect</a> in Agent setup.</p> : stage.next && <p>{visibleText(stage.next)}</p>}
      </li>)}
    </ol>
  </>;
}

function ConnectionTest({ client, calls, turn, defaultName, run, connect }: {
  client: SkillClient; calls: AgentSetupCalls; turn: number; defaultName?: string; run(): void; connect: { href: string; follow(): void };
}): JSX.Element {
  const test = useRead(turn ? signal => request<ConnectionReport>(calls, 'test', { client }, connectionReport, signal) : null, [turn]);
  const report = test.value;
  const checking = !!turn && !report && !test.failure;
  const denied = report?.stages.some(stage => stage.stage === 'access' && stage.state === 'failed');
  return <section class="card" aria-label="Connection test">
    {report ? <TestReport report={report} connect={connect} /> : <h3>Test connection</h3>}
    <p class="muted">{CLIENTS[client].label}{!report?.verified && !denied && <> · {defaultName ? visibleText(defaultName) : 'No saved default search location'}</>}</p>
    <Trouble failure={test.failure} />
    {checking && <p role="status">Testing the entry in the settings file…</p>}
    <Button look="primary" busy={checking} onClick={run}>{report ? 'Test again' : 'Test connection'}</Button>
  </section>;
}

function SettingsFile({ client, file }: { client: SkillClient; file: string }): JSX.Element {
  const { openAgentFile } = pageHost();
  const [state, setState] = useState<'busy' | 'missing' | 'failed' | null>(null);
  const [lifetime] = useState(() => new AbortController());
  useLayoutEffect(() => () => lifetime.abort(), [lifetime]);
  const path = <code>{visibleText(file)}</code>;
  if (!openAgentFile) return <p>Settings file {path}</p>;
  const open = async () => {
    setState('busy');
    const result = await openAgentFile(client, lifetime.signal);
    if (!lifetime.signal.aborted) setState(result === 'opened' ? null : result ?? 'failed');
  };
  return <>
    <div class="actions"><p>Settings file {path}</p><Button busy={state === 'busy'} onClick={open}>Open file</Button></div>
    {state === 'missing' && <Notice>This file does not exist yet.</Notice>}
    {state === 'failed' && <Notice tone="bad">VS Code could not open this file.</Notice>}
  </>;
}

export function AgentConnection({ client, calls, go, epoch, details, showDetails }: {
  client: SkillClient; calls: AgentSetupCalls; go: Go; epoch: number;
  details: boolean; showDetails(next: boolean): void;
}): JSX.Element {
  const id = useId(), heading = useRef<HTMLHeadingElement>(null);
  const entryAction = useAction(), startupAction = useAction(), saving = useAction();
  const status = useRead(signal => request<AgentSetupStatus>(calls, 'status', {}, setupStatus, signal), [epoch]);
  const startup = useRead(details ? signal => request<StartupStatus>(calls, 'startup', {}, startupStatus, signal) : null, [details, epoch]);
  const [picked, pick] = useState<string | null>(null), [showConfig, setShowConfig] = useState(false);
  const [review, setReview] = useState<Review | null>(null), [notice, setNotice] = useState('');
  const [testTurn, setTestTurn] = useState(0);
  const [login, setLogin] = useState<boolean | null>(null), [keep, setKeep] = useState<boolean | null>(null);
  const saved = status.value?.clients.find(row => row.client === client);
  const [manual, setManual] = useState(false);
  const byHand = manual || manualOnly.has(saved?.issue ?? '');
  const selected = picked ?? saved?.default?.id ?? '';
  const config = useRead((showConfig || byHand) && !details ? async signal => {
    const reply = await request<ClientConfig>(calls, 'config', { client, default: selected || null }, configuration, signal);
    return reply.ok ? { ok: true, value: { selected, config: reply.value } } : reply;
  } : null, [showConfig, byHand, selected, details, epoch]);
  const tentative = startup.value;
  const shownLogin = login ?? tentative?.login.registered ?? false;
  const shownKeep = keep ?? tentative?.keep_running ?? false;

  useLayoutEffect(() => { if (review) heading.current?.focus(); }, [review]);
  const closeReview = () => {
    setReview(null);
    saving.clear();
    focusSoon(id + (review?.kind === 'startup' ? '-startup' : '-connect'));
  };
  const view = (next: boolean) => {
    closeReview();
    setTestTurn(0);
    setLogin(null);
    setKeep(null);
    showDetails(next);
  };
  const testNow = () => {
    if (!details) view(true);
    setTestTurn(turn => turn + 1);
  };

  const connect = {
    href: '#' + id + '-connect',
    follow: () => {
      view(false);
      focusSoon(id + (selected && !byHand ? '-connect' : '-location'));
    },
  };

  const askEntry = (action: AgentSetupPreview['action']) => {
    if (saving.busy) return;
    const requested = { client, action, default: action === 'connect' ? selected || null : null };
    setNotice('');
    saving.clear();
    void entryAction.run(
      async () => {
        const reply = await request<ClientReview>(calls, 'preview', requested, row => typeof row.file === 'string' && typeof row.request_id === 'string');
        if (!reply.ok && manualOnly.has(reply.failure.code)) setManual(true);
        return reply;
      },
      shown => setReview({ kind: 'entry', requested, shown }),
    );
  };
  const askStartup = (change: StartupChange) => {
    if (saving.busy) return;
    setNotice('');
    saving.clear();
    void startupAction.run(
      () => request<StartupStatus>(calls, 'startup', { change }, startupStatus),
      answer => { if (answer.review) setReview({ kind: 'startup', shown: answer.review }); },
    );
  };
  const save = () => {
    if (!review || saving.failure) return;
    const requestBody = review.kind === 'entry' ? { ...review.requested, request_id: review.shown.request_id }
      : { change: review.shown.change, request_id: review.shown.request_id };
    void saving.run(async () => {
      const reply = await request(calls, review.kind === 'entry' ? 'apply' : 'startupSet', requestBody, () => true);
      if (reply.ok || reply.failure.unknown) {
        if (review.kind === 'entry') status.again(); else startup.again();
      }
      if (!reply.ok && reply.failure.unknown) {
        return { ok: false, failure: { ...reply.failure, message: reply.failure.message + ' Checking what is saved now.' } };
      }
      return reply;
    }, () => {
      if (review.kind === 'entry') {
        setNotice(review.requested.action === 'connect' ? 'AIRK’s entry is in the settings file.' : 'AIRK’s entry was removed.');
        setTestTurn(0);
      } else {
        setNotice('Startup setting saved.');
        setLogin(null);
        setKeep(null);
      }
      closeReview();
    });
  };

  const beforeAndAfter = review && <section class="card agent-review" aria-label="Review changes">
    <h3 ref={heading} tabIndex={-1}>{review.kind === 'startup' ? 'Review startup setting' : 'Review settings change'}</h3>
    {review.kind === 'entry' ? <>
      <p><strong>Settings file</strong> <code>{visibleText(review.shown.file)}</code></p>
      {review.shown.warnings.includes('default_partial') && <Notice>Only the available part of this default can be searched.</Notice>}
      <div class="agent-settings-grid">
        <div><h4>In the file</h4>{review.shown.before ? <pre>{visibleText(review.shown.before)}</pre> : <p>No AIRK entry.</p>}</div>
        <div><h4>After saving</h4>{review.shown.after ? <pre>{visibleText(review.shown.after)}</pre> : <p>No AIRK entry.</p>}</div>
      </div>
      <p class="muted">Other servers and settings stay. The folders available to agents stay the same.</p>
    </> : <>
      <p>{review.shown.change.setting === 'login' ? 'Start AIRK at sign-in' : 'Keep running for agents'} changes from {review.shown.from ? 'On' : 'Off'} to {review.shown.change.to ? 'On' : 'Off'}.</p>
      <p class="muted">An explicit Stop still wins. This change does not start AIRK.</p>
    </>}
    <Trouble failure={saving.failure} />
    <div class="actions"><Button disabled={saving.busy} onClick={closeReview}>{saving.failure ? 'Close review' : 'Cancel'}</Button>
      <Button look="primary" busy={saving.busy} disabled={!!saving.failure} onClick={save}>Save change</Button></div>
  </section>;

  if (details) return <>
    <Button id={id + '-startup'} look="link" onClick={() => view(false)}>Back to Agent setup</Button>
    <div class="agent-startup-grid">
      <section class="card"><h3>Service startup</h3>
        <Trouble failure={startup.failure} again={startup.again} />
        {tentative ? <>
          <fieldset><legend class="hidden-text">Start AIRK</legend>
            {[true, false].map(on => <label class="agent-radio" key={String(on)}>
              <input type="radio" name={id + '-login'} checked={shownLogin === on} aria-labelledby={id + '-login-' + on}
                aria-describedby={id + '-login-help-' + on}
                disabled={!tentative.login.supported || saving.busy || !!review} onChange={() => { startupAction.clear(); setLogin(on); }} />
              <span id={id + '-login-' + on}>{on ? 'Start AIRK when I sign in' : 'Start AIRK manually'}</span>
              <span id={id + '-login-help-' + on} class="muted">
                {on ? 'Available after sign-in on this computer.' : <>Start it from Admin or run <code>airk service start</code>.</>}
              </span>
            </label>)}
          </fieldset>
          {tentative.login.detail && <p class="muted">{visibleText(tentative.login.detail)}</p>}
          <p class="muted">At sign-in: {tentative.login.supported ? (tentative.login.registered ? 'On' : 'Off') : 'Unavailable here'}</p>
          <Button disabled={!tentative.login.supported || shownLogin === tentative.login.registered || !!review || startup.busy}
            busy={startupAction.busy} onClick={() => askStartup({ setting: 'login', to: shownLogin })}>Review sign-in startup</Button>
          <hr class="agent-startup-divider" />
          <div class="section-head"><strong>Keep running for agents</strong>
            <Switch label="Keep running for agents" on={shownKeep} onChange={next => { startupAction.clear(); setKeep(next); }} disabled={saving.busy || !!review} /></div>
          <p class="muted">Saved setting: {tentative.keep_running ? 'On' : 'Off'}.</p>
          <p>Keep the service available between requests.</p>
          <p>An agent cannot wake a stopped service.</p>
          <p>An explicit Stop remains in effect until you start AIRK again.</p>
          {tentative.explicitly_stopped && <Notice>AIRK has a saved Stop.</Notice>}
          {!!tentative.needed_by.length && <p>AIRK stays running now because of {reasonList.format(tentative.needed_by.map(need => runningReasons[need]))}.</p>}
          <Button disabled={shownKeep === tentative.keep_running || !!review || startup.busy}
            busy={startupAction.busy} onClick={() => askStartup({ setting: 'keep_running', to: shownKeep })}>Review keep running</Button>
          <Trouble failure={startupAction.failure} />
        </> : !startup.failure && <p role="status">Reading startup settings…</p>}
      </section>
      <ConnectionTest key={testTurn} client={client} calls={calls} turn={testTurn} defaultName={saved?.default?.name} run={testNow} connect={connect} />
    </div>
    {notice && <Notice tone="good">{notice}</Notice>}
    {beforeAndAfter}
  </>;

  return <>
    <section class="card agent-connection">
      <div class="section-head"><h3>Connect an MCP client</h3><Link to={pathOf('folders')} go={go}>Shared availability</Link></div>
      <p>Any local program that reaches this address can read the folders made available to agents. The default search location only sets where this client starts.</p>
      <Trouble failure={status.failure} again={status.again} />
      {status.busy && <p role="status">Checking the settings file…</p>}
      {status.value && <>
        <dl class="agent-endpoint"><dt>Service address</dt><dd><code>{visibleText(status.value.endpoint)}</code></dd>
          <dt>Default in the settings file</dt><dd>{saved?.default ? visibleText(saved.default.name) : 'None'}</dd></dl>
        <div class="field"><label for={id + '-location'}>Default search location</label>
          <select id={id + '-location'} value={selected} disabled={!!review || saving.busy} onChange={event => { pick(event.currentTarget.value); entryAction.clear(); }}>
            <option value="">None</option>
            {status.value.choices.map(place => <option value={place.id} key={place.id}>{visibleText(place.name)} · {place.kind}</option>)}
          </select>
        </div>
        {saved?.in_settings_file && !status.busy && <p>AIRK’s entry is in the settings file.</p>}
        <div class="actions">
          {!byHand && <Button id={id + '-connect'} look="primary" disabled={!selected || !!review || saving.busy} busy={entryAction.busy} onClick={() => askEntry('connect')}>Connect</Button>}
          {!byHand && saved?.in_settings_file && <Button id={id + '-disconnect'} disabled={!!review || saving.busy} busy={entryAction.busy} onClick={() => askEntry('disconnect')}>Disconnect</Button>}
          {!byHand && <Button expanded={showConfig} onClick={() => setShowConfig(!showConfig)}>{showConfig ? 'Hide config' : 'View config'}</Button>}
          <Button onClick={testNow}>Test connection</Button>
        </div>
      </>}
      <Trouble failure={entryAction.failure} />
      {entryAction.failure && !byHand && !showConfig && <Button look="link" onClick={() => setShowConfig(true)}>View settings to paste</Button>}
      {byHand && <p>AIRK cannot edit this settings file safely. Add the entry in the settings file yourself.</p>}
      {(showConfig || byHand) && <div class="agent-config">
        <Trouble failure={config.failure} again={config.again} />
        {config.value?.selected === selected && !config.busy && <>
          <SettingsFile client={client} file={config.value.config.file} />
          <pre class="agent-config-text">{visibleText(config.value.config.text)}</pre>
          <CopyButton text={config.value.config.text} label="Copy settings" />
        </>}
      </div>}
      <div class="actions"><Button look="link" onClick={() => view(true)}>Startup and connection test</Button>
        <Link to={topicPath('agents')} go={go}>Agent setup guide</Link></div>
    </section>
    {notice && <Notice tone="good">{notice}</Notice>}
    {beforeAndAfter}
  </>;
}
