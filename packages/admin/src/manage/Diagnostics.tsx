// SPDX-License-Identifier: Apache-2.0
// The local service, the health of each index, and what a person needs for a report.
import type { JSX } from 'preact';
import { useEffect, useState } from 'preact/hooks';
import { displayPath } from '../../../ui/src/displayPath';
import { call, observedInstance, onServiceReach, reviewedCall, serviceAnswers } from '../api';
import { Icon } from '../icons';
import { LOG_WORDS } from '../logWords';
import { body, CALLS } from '../operations';
import { pageHost } from '../pageHost';
import type { Catalog, Folder } from './catalog';
import { NextStep } from './Folders';
import { healthLine, type Health } from './health';
import { ask, failureOf, num, pickReply, rec, recs, str, type Rec, type Reply } from './native';
import { Button, Command, CopyButton, focusSoon, Notice, Pill, plural, size, Switch, Trouble, useAction, useRead } from './parts';

type Service = { version: string; uptime: number | null; /** Another start of the service has another one. */ instance: string | null };
async function readService(signal?: AbortSignal): Promise<Reply<Service>> {
  const reply = await call(CALLS.health, body.health(), signal);
  return pickReply(reply, 'reading the state of the service', result => {
    const seen = rec(result.observation), version = str(seen?.version);
    return version === null ? null : { version, uptime: num(seen?.uptime_ms), instance: observedInstance(reply) };
  });
}
type Login = { supported: boolean; on: boolean };
const loginOf = (result: Rec): Login | null => { const login = rec(result.login); return login && { supported: login.supported === true, on: login.registered === true }; };
export type LogLine = { at: number; text: string };
export const logLine = (record: Rec): LogLine | null => {
  const at = num(record.observed_unix_ms), kind = str(record.kind);
  return at === null || kind === null ? null : { at, text: ((LOG_WORDS as Record<string, string | undefined>)[kind] ?? 'Another event') + (str(record.code) ? ` (${str(record.code)!.replaceAll('_', ' ')})` : '') + ((num(record.count) ?? 1) > 1 ? `, ${num(record.count)} times` : '') };
};
const time = (unixMs: number) => new Date(unixMs).toLocaleString();
export function duration(milliseconds: number): string {
  const minutes = Math.floor(milliseconds / 60_000), hours = Math.floor(minutes / 60), days = Math.floor(hours / 24);
  return minutes < 1 ? 'less than a minute' : hours < 1 ? plural(minutes, 'minute') : days < 1 ? plural(hours, 'hour') : plural(days, 'day');
}
/** Folder names and paths stay out, so that the text can go into a public report. */
export function report(service: Service | null, folders: readonly Folder[], health: ReadonlyMap<string, Health>, platform: string): string {
  const lines = ['AIRK diagnostics', `Version: ${service?.version ?? 'unknown'}`, `${pageHost().kind === 'browser' ? 'Browser' : 'Editor'}: ${platform}`, `Folders: ${folders.length}`];
  folders.forEach((folder, at) => {
    const state = health.get(folder.id);
    lines.push(`Folder ${at + 1}: ${state ? `${state.label}. ${state.text}` : 'not read'}${state?.files == null ? '' : ` ${plural(state.files, 'file')}.`}${state?.leftOut ? ` ${plural(state.leftOut, 'file')} left out.` : ''}`);
  });
  return lines.join('\n') + '\n';
}

/** The sign-out of all browsers belongs to the shell, so that it goes on when the person leaves this page. */
export type SignOutState = { state: 'none' | 'sent' | 'unsure'; send(): void; /** The person does not try again. */ clear(): void };

export function Diagnostics({ catalog, health, reload, reloadHealth, epoch, checked, signOut }: { catalog: Catalog | null; health: ReadonlyMap<string, Health>; reload(): void; reloadHealth(): void; epoch: number; checked: string | null; signOut?: SignOutState }): JSX.Element {
  const service = useRead(readService, [epoch]);
  return <>
    <header class="page-head"><div><h2 tabIndex={-1}>Service and diagnostics</h2><p class="muted">Local settings for this account</p></div></header>
    <ServiceCard service={service.value} answers={service.failure === null} />
    <Trouble failure={service.failure} again={service.again} />
    <section aria-label="Index health"><h2>Index health</h2>
      {catalog && catalog.folders.length === 0 && <p class="muted">No folder is approved.</p>}
      {catalog && catalog.folders.length > 0 && <ul class="card lines health">{catalog.folders.map(folder => {
        const state = health.get(folder.id);
        return <li key={folder.id}><strong class="name">{folder.name}</strong>{state ? <Pill tone={checked ? 'quiet' : state.tone}>{state.label}</Pill> : <Pill tone="quiet">Checking</Pill>}
          <span class="mono revision">{state?.revision ?? ''}</span><span class="grow">{state ? healthLine(state) : 'Reading the state of this index…'}</span>
          {state && <NextStep folder={folder} state={state} after={() => { reload(); reloadHealth(); }} />}</li>; })}</ul>}
    </section>
    <Logs />
    <Space />
    {signOut && <SignOut {...signOut} />}
    <footer class="page-foot"><span class="grow" /><CopyButton label="Copy diagnostics" text={() => report(service.value, catalog?.folders ?? [], health, navigator.userAgent)} /></footer>
  </>;
}

type Order = 'stop' | 'restart';
/** What became of a request to stop or restart: AIRK took it, or its answer was lost and a look at the service says what is known. */
type Sent = { order: Order; seen: 'taken' | 'silent' | 'other' | 'same' | 'unsure'; /** The service that got the request, or null when this page had not read it yet. */ from: string | null };
function sentText({ order, seen }: Sent): string {
  const stop = order === 'stop';
  switch (seen) {
    case 'taken': return stop ? 'AIRK is stopping. It finishes the work in hand first.' : 'AIRK is restarting. This page continues when it answers.';
    case 'silent': return `AIRK did not confirm that it ${stop ? 'stops' : 'restarts'}, and it does not answer now.`;
    case 'unsure': return `AIRK did not confirm that it ${stop ? 'stops' : 'restarts'}. It answers now, but this page cannot tell whether it started again.`;
    case 'other': return 'AIRK has started again.';
    case 'same': return `AIRK did not confirm that it ${stop ? 'stops' : 'restarts'}. It still runs as before. Try again if that stays so.`;
  }
}

function ServiceCard({ service, answers }: { service: Service | null; answers: boolean }): JSX.Element {
  const login = useRead(signal => ask(CALLS.loginStatus, body.loginStartup('status'), 'reading the sign-in setting', loginOf, signal), []);
  const [asked, setAsked] = useState<Order | null>(null), [sent, setSent] = useState<Sent | null>(null), work = useAction(), setting = useAction(), from = service?.instance ?? null, [reached, setReached] = useState(serviceAnswers());
  useEffect(() => onServiceReach(setReached), []);
  // Only two known starts of the service can be compared.
  const compared = (before: string | null, now: string | null): Sent['seen'] => before === null || now === null ? 'unsure' : now === before ? 'same' : 'other';
  const lifecycle = (order: Order) => void work.run<Sent>(async () => {
    const reply = await call(order === 'stop' ? CALLS.serviceStop : CALLS.serviceRestart, order === 'stop' ? body.serviceStop() : body.serviceRestart());
    if (reply.kind === 'ok') return { ok: true, value: { order, seen: 'taken', from } };
    if (reply.kind !== 'transport') return { ok: false, failure: failureOf(reply, order === 'stop' ? 'stopping AIRK' : 'restarting AIRK') };
    // The request may never have arrived, or the service ended before its answer did.
    const now = await readService();
    return { ok: true, value: { order, from, seen: now.ok ? compared(from, now.value.instance) : 'silent' } };
  }, value => { setAsked(null); setSent(value); focusSoon(`${order}-service`); });
  // After a silence, the next answer says which service it is.
  useEffect(() => {
    if (!service || !sent) return;
    const seen = compared(sent.from, service.instance);
    if (sent.seen === 'silent' || seen === 'other') setSent({ ...sent, seen });
  }, [service]);
  return <section class="card" aria-label="AIRK Service">
    <div class="card-row"><Icon name="service" size={22} /><h3>AIRK Service {service && answers && reached && <Pill tone="good">Running</Pill>}</h3>
      {service && <span class="muted">Version {service.version}{service.uptime !== null && ` · running for ${duration(service.uptime)}`}</span>}<span class="grow" />
      <Button id="restart-service" look="link" onClick={() => setAsked('restart')}>Restart</Button><Button id="stop-service" onClick={() => setAsked('stop')}>Stop service</Button></div>
    {asked && <div class="ask" role="group" aria-label={asked === 'stop' ? 'Stop AIRK' : 'Restart AIRK'}>
      <p>{asked === 'stop' ? 'Searches, watching and MCP stop until AIRK starts again. To start it, use this command:' : 'Searches and MCP stop for a few seconds. Indexing continues afterwards.'}</p>
      {asked === 'stop' && <Command>airk service start</Command>}
      <div class="actions"><Button look="primary" busy={work.busy} onClick={() => lifecycle(asked)}>{asked === 'stop' ? 'Stop AIRK' : 'Restart AIRK'}</Button><Button look="link" disabled={work.busy} onClick={() => { setAsked(null); focusSoon(`${asked}-service`); }}>Cancel</Button></div></div>}
    <Trouble failure={work.failure} />{sent && <Notice>{sentText(sent)}</Notice>}
    <div class="card-row"><strong class="name">Start at sign-in</strong><span class="muted grow">{login.value && !login.value.supported ? 'This system does not offer it.' : 'Otherwise, start AIRK with airk service start or by opening it.'}</span>
      {login.value?.supported && <Switch label="Start at sign-in" on={login.value.on} disabled={setting.busy}
        onChange={on => void setting.run(() => ask(on ? CALLS.loginInstall : CALLS.loginUninstall, body.loginStartup(on ? 'install' : 'uninstall'), 'changing the sign-in setting', loginOf), login.again)} />}</div>
    <Trouble failure={login.failure ?? setting.failure} again={login.failure ? login.again : undefined} />
  </section>;
}

function Logs(): JSX.Element {
  const [open, setOpen] = useState(false), exporting = useAction();
  const logs = useRead(open ? signal => ask(CALLS.logsRecent, body.logsRecent(50), 'reading the log', result => recs(rec(result.page)?.records).flatMap(record => logLine(record) ?? []), signal) : null, [open]);
  return <section aria-label="Log"><div class="section-head"><h2>Log</h2><Button look="link" onClick={() => setOpen(now => !now)}>{open ? 'Hide' : 'Show the last 50 entries'}</Button></div>
    {open && <div class="card"><Trouble failure={logs.failure ?? exporting.failure} again={logs.failure ? logs.again : undefined} />
      {logs.value && (logs.value.length === 0 ? <p class="muted">The log is empty.</p> : <ul class="lines log">{logs.value.map((line, at) => <li key={at}><time dateTime={new Date(line.at).toISOString()}>{time(line.at)}</time><span class="grow">{line.text}</span></li>)}</ul>)}
      <p class="muted">The full text of errors is in the folder <span class="mono">job-errors-1</span> under Logs, which Storage shows. It can name your files, so read it before you share it.</p>
      <div class="actions"><Button look="link" icon="refresh" busy={logs.busy} onClick={logs.again}>Read again</Button>
        <Button look="link" busy={exporting.busy} onClick={() => void exporting.run(() => ask(CALLS.logsExport, body.logsRecent(500), 'exporting the log', result => JSON.stringify(result, null, 2)), text => void pageHost().saveText('airk-log.json', text))}>Save as a file</Button></div></div>}
  </section>;
}

type Place = { kind: string; path: string; bytes: number; files: number; complete: boolean };
const PLACES: Record<string, string> = { program: 'Program files', data: 'Indexes', state: 'Settings and records', cache: 'Cache', logs: 'Logs' };
type Purge = { kind: 'cache' | 'logs'; path: string; digest: string; files: number; bytes: number };
function Space(): JSX.Element {
  const [open, setOpen] = useState(false), [plan, setPlan] = useState<Purge | null>(null), work = useAction();
  const places = useRead(open ? signal => ask(CALLS.storageInventory, body.storageInventory(), 'measuring the storage', result => {
    const locations = rec(result.inventory)?.locations;
    return Array.isArray(locations) ? recs(locations).flatMap((row): Place[] => { const kind = str(row.kind), path = str(row.path); return kind && path ? [{ kind, path, bytes: num(row.bytes) ?? 0, files: num(row.files) ?? 0, complete: row.complete !== false }] : []; }) : null;
  }, signal) : null, [open]);
  const clear = (kind: Purge['kind'], path: string) => void work.run(() => ask(CALLS.storagePurgePlan, body.storagePurgePlan(kind), 'checking what can be deleted', result => {
    const digest = str(result.plan_digest), listed = rec(result.plan)?.files;
    return digest === null || !Array.isArray(listed) ? null : { kind, path, digest, files: listed.length, bytes: recs(listed).reduce((sum, file) => sum + (num(file.bytes) ?? 0), 0) };
  }), setPlan);
  const purge = (now: Purge) => void work.run<true>(async () => pickReply(await call(CALLS.storagePurge, reviewedCall(body.storagePurge(now.kind, now.digest), null, now.path)), 'deleting the files', () => true as const), () => { setPlan(null); places.again(); });
  return <section aria-label="Storage"><div class="section-head"><h2>Storage</h2><Button look="link" onClick={() => setOpen(now => !now)}>{open ? 'Hide' : 'Show what AIRK stores'}</Button></div>
    {open && <div class="card"><Trouble failure={places.failure ?? work.failure} again={places.failure ? places.again : undefined} />
      {places.value && <ul class="lines">{places.value.map(place => <li key={place.kind + place.path}><strong class="name">{PLACES[place.kind] ?? place.kind}</strong><span class="mono grow">{displayPath(place.path)}</span><span>{place.complete ? '' : 'At least '}{size(place.bytes)}</span>
        {(place.kind === 'cache' || place.kind === 'logs') && <Button look="link" disabled={work.busy} onClick={() => clear(place.kind as Purge['kind'], place.path)}>{place.kind === 'cache' ? 'Clear cache' : 'Delete old logs'}</Button>}</li>)}</ul>}
      {plan && <div class="ask" role="group" aria-label="Delete files">{plan.files === 0 ? <><p>There is nothing to delete.</p><Button look="link" onClick={() => setPlan(null)}>Close</Button></>
        : <><p>AIRK deletes {plural(plan.files, 'file')} ({size(plan.bytes)}) in <span class="mono">{displayPath(plan.path)}</span>. Your indexes and your files stay.</p>
          <div class="actions"><Button look="primary" busy={work.busy} onClick={() => purge(plan)}>Delete</Button><Button look="link" disabled={work.busy} onClick={() => setPlan(null)}>Cancel</Button></div></>}</div>}</div>}
  </section>;
}

function SignOut({ state, send, clear }: SignOutState): JSX.Element {
  const [asked, setAsked] = useState(state !== 'none'), busy = state === 'sent';
  return <section aria-label="Browser sign-in"><div class="section-head"><h2>Browser sign-in</h2>{!asked && <Button id="sign-out" look="link" onClick={() => setAsked(true)}>Sign out all browsers</Button>}</div>
    {asked && <div class="card ask" role="group" aria-label="Sign out all browsers"><p>Every browser of this account loses access, this one included. To sign in again, use:</p><Command>airk open admin</Command>
      <div class="actions"><Button look="primary" busy={busy} onClick={send}>Sign out</Button>
        <Button look="link" disabled={busy} onClick={() => { clear(); setAsked(false); focusSoon('sign-out'); }}>Cancel</Button></div>
      {/* The page is covered until AIRK says so, thus who reads this is still signed in. */}
      {state === 'unsure' && <Notice tone="bad">AIRK did not confirm the sign-out, and this browser is still signed in. Try again.</Notice>}</div>}
  </section>;
}
