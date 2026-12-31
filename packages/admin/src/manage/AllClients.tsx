// SPDX-License-Identifier: Apache-2.0
// Agent setup for every known client at once: one default search location, one
// review and one save. The page asks for the reviewed change of each client and
// of each skills folder, one after another, and sends only what the review
// showed. No change of one file depends on another file.
import type { JSX } from 'preact';
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'preact/hooks';
import type { AgentSetupPreview, AgentSetupStatus, ClientReview, ClientStatus, ConnectionReport, DefaultLocation } from '../../../contracts-gen/i3';
import { pathOf, topicPath } from '../address';
import { visibleText } from '../helpText';
import { Icon } from '../icons';
import { closeSent, leaveSent, openSent, unfinished, type Sent } from '../kept';
import { Link, type Go } from '../navigation';
import { pageHost, type AgentSetupCalls } from '../pageHost';
import { SKILLS, skillOf } from '../skillCatalog';
import { connectionReport, manualOnly, request, setupStatus, stageNames } from './AgentConnection';
import type { Failure, Reply } from './native';
import { folderOf } from './openFolder';
import { Button, Notice, Pill, Trouble, focusSoon, listOf, plural, sure, useAction, useRead } from './parts';
import { changing, CLIENT_IDS, CLIENTS, listSkills, previewSkills, titlesOf, totals, writes,
  type Folder, type SkillClient, type SkillInventory, type SkillOperation, type SkillReview } from './skills';

type Action = AgentSetupPreview['action'];
/**
 * A client that reads only its own folder needs that folder. Every other client also reads the shared folder, and the
 * service says which clients read each folder, so these folders reach them as well.
 */
const OWN_FOLDERS: readonly Folder[] = CLIENT_IDS.filter(client => !CLIENTS[client].shares).map(client => ({ client, shared: false }));
/** After these answers the next request fails the same way. */
const ENDS: ReadonlySet<string> = new Set(['signed_out', 'no_answer']);
/** The person can still add or remove the entry in the file, from the page of that client. A client that was never started has no file yet. */
const BY_HAND: ReadonlySet<string> = new Set([...[...manualOnly].filter(code => code !== 'client_folder_missing'), 'client_entry_ambiguous', 'client_entry_foreign']);
const CHANGES: Readonly<Record<ClientReview['change'], string>> = { add: 'Add', update: 'Update', remove: 'Remove', none: 'No change' };
const VERBS = { install: 'Install', update: 'Update', remove: 'Remove' } as const;
const REVIEW = 'all-review';

type Entry = { kind: 'entry'; key: string; client: SkillClient; requested: AgentSetupPreview; review: ClientReview };
type Skills = { kind: 'skills'; key: string; asked: SkillOperation; review: SkillReview; serves: readonly SkillClient[] };
type Item = Entry | Skills;
/** What AIRK does not change, and why. */
type Left = { key: string; name: string; failure: Failure; client?: SkillClient };
type Prepared = { action: Action; location: string; items: readonly Item[]; same: readonly Entry[]; left: readonly Left[] };
type Outcome = { state: 'saved'; words: string } | { state: 'failed'; failure: Failure } | { state: 'left' };

/** The location that every connected client already has, when they agree. */
function agreed(found: AgentSetupStatus | null): string | null {
  const ids = new Set(found?.clients.flatMap(row => row.in_settings_file && row.default ? [row.default.id] : []));
  return ids.size === 1 ? [...ids][0]! : null;
}
const flip = <T,>(set: ReadonlySet<T>, item: T): ReadonlySet<T> => { const next = new Set(set); if (!next.delete(item)) next.add(item); return next; };

/** The reviews of everything that the person ticked. Nothing is written. */
async function prepare(calls: AgentSetupCalls, action: Action, clients: readonly SkillClient[], location: string, skills: boolean, signal: AbortSignal): Promise<Reply<Prepared>> {
  const items: Item[] = [], same: Entry[] = [], left: Left[] = [], absent = new Set<SkillClient>();
  for (const client of clients) {
    const requested: AgentSetupPreview = { client, action, default: action === 'connect' ? location : null };
    const reply = await request<ClientReview>(calls, 'preview', requested, row => typeof row.file === 'string' && typeof row.request_id === 'string', signal);
    if (reply.ok) (reply.value.change === 'none' ? same : items).push({ kind: 'entry', key: client, client, requested, review: reply.value });
    else if (ENDS.has(reply.failure.code)) return reply;
    else {
      // The client was never started on this computer, so it needs no skills either.
      if (reply.failure.code === 'client_folder_missing') absent.add(client);
      left.push({ key: client, name: CLIENTS[client].label, failure: reply.failure, client });
    }
  }
  const waiting = new Set(skills && action === 'connect' ? clients.filter(client => !absent.has(client)) : []);
  let read = true;
  const folders = function* (): Generator<Folder> {
    yield* OWN_FOLDERS;
    // A client that none of those folders reaches is asked for the shared folder itself, unless a folder could not be read.
    for (const client of [...waiting]) if (read && waiting.has(client)) yield { client, shared: true };
  };
  for (const folder of folders()) {
    if (waiting.size === 0) break;
    const found = await listSkills(folder, signal);
    if (!found.ok) {
      if (ENDS.has(found.failure.code)) return found;
      // Without its readers, AIRK cannot tell which clients this folder would have reached. The next folder is still read.
      left.push({ key: `skills-${folder.client}`, name: 'AIRK skills', failure: found.failure });
      read = false;
      continue;
    }
    const serves = found.value.destination.readers.filter(client => waiting.has(client));
    if (serves.length === 0) continue;
    serves.forEach(client => waiting.delete(client));
    // A copy that somebody changed, or that is not AIRK's, is neither missing nor older. The review says that it stays.
    const kept = found.value.skills.flatMap(row => skillOf(row.name) && !['current', 'missing', 'older'].includes(row.state) ? [row.name] : []);
    if (kept.length > 0) left.push({ key: `skills-${folder.client}-kept`, name: 'AIRK skills', failure: { code: 'skills_kept', unknown: false,
      message: `AIRK leaves ${plural(kept.length, 'skill')} in ${visibleText(found.value.destination.path)} as ${kept.length === 1 ? 'it is' : 'they are'}: ${titlesOf(kept)}. The page of one client says why.` } });
    // Each review names its own skills. A review of every skill would cover what the other change writes, and the service would refuse the second save.
    for (const [change, state] of [['install', 'missing'], ['update', 'older']] as const) {
      const names = found.value.skills.flatMap(row => row.state === state && skillOf(row.name) ? [row.name] : []);
      if (names.length === 0) continue;
      const asked: SkillOperation = { ...folder, action: change, selection: { kind: 'names', names } }, key = `skills-${folder.client}-${change}`;
      const reply = await previewSkills(asked, signal);
      if (reply.ok && writes(reply.value) > 0) items.push({ kind: 'skills', key, asked, review: reply.value, serves });
      // The folder changed between the two reads, so the review has nothing to write.
      else if (reply.ok) left.push({ key, name: 'AIRK skills', failure: { code: 'skills_changed', unknown: false,
        message: `The skills in ${visibleText(found.value.destination.path)} changed while AIRK read them. Review again.` } });
      else if (ENDS.has(reply.failure.code)) return reply;
      else left.push({ key, name: 'AIRK skills', failure: reply.failure });
    }
  }
  if (read) for (const client of waiting) left.push({ key: `skills-none-${client}`, name: CLIENTS[client].label,
    failure: { code: 'skills_folder_unknown', unknown: false, message: 'AIRK found no skills folder that this client reads. Its own page installs the skills.' } });
  return { ok: true, value: { action, location, items, same, left } };
}

/**
 * Whether the settings file has the change now, or null when AIRK cannot tell. A new review of the same request says
 * "No change" exactly when the file has it. What the status says about the default cannot tell that: an update can keep the default.
 */
async function entryNow(calls: AgentSetupCalls, { requested }: Entry): Promise<boolean | null> {
  const again = await request<ClientReview>(calls, 'preview', requested, row => typeof row.change === 'string');
  return again.ok ? again.value.change === 'none' : null;
}

/** One reviewed change. It is sent once. After an answer that never came, AIRK looks at the file or the folder and does not send the change again. */
async function saveOne(calls: AgentSetupCalls, item: Item): Promise<Outcome> {
  if (item.kind === 'entry') {
    const reply = sure(await request(calls, 'apply', { ...item.requested, request_id: item.review.request_id }, () => true));
    const saved: Outcome = { state: 'saved', words: item.requested.action === 'connect' ? 'Saved' : 'Removed' };
    if (reply.ok) return saved;
    if (!reply.failure.unknown) return { state: 'failed', failure: reply.failure };
    const now = await entryNow(calls, item);
    if (now) return saved;
    // AIRK answered the second look, so the next change can be sent. The first answer is still missing.
    if (now === false) return { state: 'failed', failure: { code: 'client_change_not_found', unknown: true,
      message: `${reply.failure.message} AIRK read the file again, and it does not have this change.` } };
    return { state: 'failed', failure: { ...reply.failure, message: `${reply.failure.message} AIRK could not read the file again.` } };
  }
  const change = changing(item.asked, item.review, null, null);
  let reply = sure(await change.send());
  if (!reply.ok && reply.failure.unknown) reply = sure(await change.check());
  if (!reply.ok) return { state: 'failed', failure: reply.failure };
  if (unfinished(reply.value)) return { state: 'failed', failure: { code: 'skills_running', unknown: true, message: 'AIRK is still at work on these skills. The page of one client shows when it has finished.' } };
  const undone = change.undone?.(reply.value) ?? null;
  if (undone !== null) return { state: 'failed', failure: { code: 'skills_incomplete', message: undone, unknown: false } };
  return { state: 'saved', words: reply.value.result ? totals(reply.value.result) : 'Done' };
}

const nameOf = (item: Item): string => item.kind === 'entry' ? CLIENTS[item.client].label : `Skills in ${visibleText(item.review.destination.path)}`;
/** What a finished save left undone, in words. Admin shows them when the person left the page before the end. */
function notMade(rows: readonly (readonly [Item, Outcome])[]): string | null {
  const open = rows.filter(([, outcome]) => outcome.state !== 'saved');
  if (open.length === 0) return null;
  const unsure = open.filter(([, outcome]) => outcome.state === 'failed' && outcome.failure.unknown).length, certain = open.length - unsure;
  return [...certain > 0 ? [`${certain} of ${plural(rows.length, 'change')} ${certain === 1 ? 'was' : 'were'} not made.`] : [],
    ...unsure > 0 ? [`The outcome of ${plural(unsure, 'change')} is not known.`] : [],
    ...open.map(([item, outcome]) => `${nameOf(item)}: ${outcome.state === 'failed' ? outcome.failure.message : 'Not attempted.'}`)].join(' ');
}
/** A fault of the page itself says nothing about the change, and the next one would meet it too. */
const FAULT: Failure = { code: 'no_answer', unknown: true, message: 'The page could not read AIRK’s answer, so it is not known whether this change was made.' };

/** The folders that an editor has open, as the approved folder that holds one. A browser has none. */
function useOpenFolder(folders: readonly { id: string; path: string }[] | null): string | null {
  const [open, setOpen] = useState<readonly string[]>([]);
  useEffect(() => {
    const read = pageHost().workspaceFolders;
    if (!read) return;
    const ended = new AbortController();
    void read(ended.signal).then(found => { if (!ended.signal.aborted && found) setOpen(found); }, () => {});
    return () => ended.abort();
  }, []);
  return useMemo(() => folders ? folderOf(open, folders) : null, [open, folders]);
}

function entryWords(row: ClientStatus | undefined): string {
  if (!row) return 'Not known';
  if (row.issue === 'client_entry_ambiguous') return 'Several AIRK entries';
  if (manualOnly.has(row.issue ?? '')) return 'AIRK cannot edit this file';
  if (!row.in_settings_file) return 'No AIRK entry';
  return row.default ? `Starts in ${visibleText(row.default.name)}` : 'AIRK’s entry, without a default search location';
}

/** What stands in one skills folder. The line reads it again whenever it is shown. */
function FolderLine({ folder, epoch }: { folder: Folder; epoch: number }): JSX.Element {
  const read = useRead(signal => listSkills(folder, signal), [epoch]), found: SkillInventory | null = read.value;
  if (!found) return <li><span class="grow muted" role="status">{read.failure ? 'The state of this folder is not known.' : 'Looking into your personal folder…'}</span>
    {read.failure && <Button look="link" onClick={read.again}>Try again</Button>}</li>;
  const of = (state: string) => found.skills.filter(row => row.state === state && skillOf(row.name)).length, older = of('older');
  return <li><div class="grow"><p class="path" data-skill-folder>{visibleText(found.destination.path)}</p>
    <p class="muted">Read by {listOf(found.destination.readers.map(client => CLIENTS[client].label))}</p></div>
    <span>{of('current') + older} of {SKILLS.length} installed{older > 0 && `, ${older} from an earlier AIRK`}</span></li>;
}

/** One client after another, because each test asks the service as that client does. */
function Tests({ calls, clients, turn, open, running }: {
  calls: AgentSetupCalls; clients: readonly SkillClient[]; turn: number; open(client: SkillClient): void;
  /** The service runs one test at a time, so the page starts no other meanwhile. */
  running(now: boolean): void;
}): JSX.Element | null {
  const [found, setFound] = useState<ReadonlyMap<SkillClient, Reply<ConnectionReport>>>(new Map()), [now, setNow] = useState<SkillClient | null>(null);
  const [tested, setTested] = useState<readonly SkillClient[]>([]);
  useEffect(() => {
    if (!turn) return;
    const ended = new AbortController();
    setFound(new Map()); setTested(clients); running(true);
    void (async () => {
      for (const client of clients) {
        setNow(client);
        const reply = await request<ConnectionReport>(calls, 'test', { client }, connectionReport, ended.signal).catch((): Reply<ConnectionReport> => ({ ok: false, failure: FAULT }));
        if (ended.signal.aborted) return;
        setFound(before => new Map(before).set(client, reply));
        if (!reply.ok && ENDS.has(reply.failure.code)) break;
      }
      setNow(null); running(false);
    })();
    return () => { ended.abort(); running(false); };
  }, [turn]);
  if (!turn) return null;
  /** The page of that client shows every stage of its test. */
  const unverified = (client: SkillClient) => { const reply = found.get(client); return reply?.ok === true && !reply.value.verified; };
  const words = (client: SkillClient): JSX.Element => {
    const reply = found.get(client);
    if (!reply) return <span class="grow muted" role="status">{now === client ? 'Testing the entry in the settings file…' : now === null ? 'Not tested' : 'Waiting'}</span>;
    if (!reply.ok) return <><Pill tone="wait">Could not test</Pill><span class="grow">{reply.failure.message}</span></>;
    const report = reply.value, stopped = report.stages.find(stage => stage.state !== 'passed');
    return report.verified ? <><Pill tone="good">AIRK answered</Pill><span class="grow muted">{report.location && `${visibleText(report.location.name)} · ${plural(report.location.folders, 'folder')}`}</span></>
      : <><Pill tone="wait">Needs review</Pill><span class="grow">{stopped && `${stageNames[stopped.stage]}: ${visibleText(stopped.message)}`}</span></>;
  };
  return <section class="card agent-all" aria-label="Connection tests">
    <h3 id="all-tests" tabIndex={-1}>Test all connections</h3>
    {tested.length === 0 ? <p>No client has AIRK’s entry in its settings file yet.</p>
      : <ul class="lines">{tested.map(client => <li key={client}><strong class="name">{CLIENTS[client].label}</strong>{words(client)}
        {unverified(client) && <Button look="link" label={`Open ${CLIENTS[client].label}`} onClick={() => open(client)}>Open</Button>}</li>)}</ul>}
  </section>;
}

function Said({ outcome, busy }: { outcome: Outcome | undefined; busy: boolean }): JSX.Element | null {
  if (busy) return <span role="status">Saving…</span>;
  if (!outcome) return null;
  return outcome.state === 'saved' ? <Pill tone="good">{outcome.words}</Pill> : outcome.state === 'left' ? <Pill tone="quiet">Not attempted</Pill>
    : <p class="problem" role="alert">{outcome.failure.message}</p>;
}

/** Exactly what one save covers, then what each change did. */
function ReviewAll({ prepared, place, calls, saved, close, test, canTest, open }: {
  prepared: Prepared; place: DefaultLocation | null; calls: AgentSetupCalls;
  /** The files changed, so what the page read of them is old. */
  saved(): void; close(): void; test(): void; canTest: boolean; open(client: SkillClient): void;
}): JSX.Element {
  const { action, items, same, left } = prepared, connect = action === 'connect';
  const [out, setOut] = useState<ReadonlySet<string>>(new Set()), [outcomes, setOutcomes] = useState<ReadonlyMap<string, Outcome>>(new Map());
  const [phase, setPhase] = useState<'review' | 'saving' | 'ended'>('review'), [now, setNow] = useState<string | null>(null);
  const heading = useRef<HTMLHeadingElement>(null), alive = useRef(true), following = useRef<Sent | null>(null);
  // A save goes on when the person leaves the page. Admin then follows it and shows how it ended.
  useLayoutEffect(() => { alive.current = true; return () => { alive.current = false; if (following.current) leaveSent(following.current); }; }, []);
  useLayoutEffect(() => heading.current?.focus(), [phase === 'ended']);
  const chosen = items.filter(item => !out.has(item.key)), done = chosen.filter(item => outcomes.get(item.key)?.state === 'saved').length;
  const save = () => {
    if (following.current) return;
    setPhase('saving');
    const results = new Map<string, Outcome>(), sending = chosen;
    const outcome = (async (): Promise<Reply<readonly (readonly [Item, Outcome])[]>> => {
      let over = false;
      for (const item of sending) {
        // After the session or the service ended, a change that was not sent stays as it is, and the page says so.
        if (over) { results.set(item.key, { state: 'left' }); continue; }
        if (alive.current) setNow(item.key);
        const result = await saveOne(calls, item).catch((): Outcome => ({ state: 'failed', failure: FAULT }));
        results.set(item.key, result);
        if (result.state === 'failed' && ENDS.has(result.failure.code)) over = true;
        if (alive.current) setOutcomes(new Map(results));
      }
      return { ok: true, value: sending.map(item => [item, results.get(item.key)!] as const) };
    })();
    const sent = following.current = openSent({ doing: `saving ${plural(sending.length, 'change')} for all clients`, outcome, check: () => outcome,
      undone: value => notMade(value as readonly (readonly [Item, Outcome])[]) });
    void outcome.then(() => {
      // The outcome is known now. Admin keeps the notice of a save whose page was left until the person closes it.
      closeSent(sent);
      if (!alive.current) return;
      setOutcomes(new Map(results)); setNow(null); setPhase('ended'); saved();
    });
  };
  const ended = phase === 'ended', whole = done === chosen.length;
  const title = ended ? whole ? `${plural(done, 'change')} saved` : `${done} of ${plural(chosen.length, 'change')} saved`
    : connect ? 'Review setup for all clients' : 'Review removal from all clients';
  /** `whole` tells two lines with the same words apart for someone who hears them. */
  const named = (item: Item, name: string, whole?: string) => phase === 'review'
    ? <label class="agent-check"><input type="checkbox" aria-label={whole} checked={!out.has(item.key)} onChange={() => setOut(flip(out, item.key))} /><span>{name}</span></label> : <strong class="name">{name}</strong>;
  const said = (item: Item) => <Said outcome={outcomes.get(item.key)} busy={phase === 'saving' && now === item.key} />;
  const entries = items.filter((item): item is Entry => item.kind === 'entry'), skills = items.filter((item): item is Skills => item.kind === 'skills');
  const partial = [...entries, ...same].some(item => item.review.warnings.includes('default_partial'));
  const change = (item: Skills) => `${VERBS[item.review.action]} ${plural(writes(item.review), 'skill')}`;
  const written = (item: Skills) => item.review.changes.flatMap(change => change.plan === 'unchanged' || change.plan === 'kept' ? [] : [change.skill.name]);
  const byHand = connect ? 'Add by hand' : 'Remove by hand';
  return <section class="review review-page agent-all" aria-label={title}>
    <h2 ref={heading} tabIndex={-1}>{title}</h2>
    {ended ? <div class={`banner ${whole ? 'good' : 'wait'}`}><span class="tile"><Icon name={whole ? 'check' : 'warning'} size={24} /></span>
        <p class="grow">{whole ? 'Every change that you selected is in place.' : 'Not every change was made. Each line says what happened.'}</p></div>
      : <p class="muted">Only the changes selected here are made.{connect && place && <> Every client starts in <strong>{visibleText(place.name)}</strong>.</>}</p>}
    {partial && <Notice>Only the available part of this default can be searched.</Notice>}
    {(entries.length > 0 || same.length > 0) && <section class="card" aria-label="Settings files"><h3>Settings files</h3>
      <ul class="lines">{entries.map(item => <li key={item.key} class="agent-all-item">{named(item, CLIENTS[item.client].label)}
        <Pill tone="wait">{CHANGES[item.review.change]}</Pill><span class="path grow">{visibleText(item.review.file)}</span>{said(item)}
        {connect && !item.review.file_exists && <p class="muted">This file does not exist yet. AIRK creates it.</p>}
        {item.review.warnings.includes('entry_disabled') && <p class="muted">This entry is turned off in the client. AIRK leaves that choice alone.</p>}
        <details open={!ended}><summary>AIRK’s entry in {CLIENTS[item.client].label}</summary><div class="agent-settings-grid">
          <div><h4>In the file</h4>{item.review.before ? <pre>{visibleText(item.review.before)}</pre> : <p>No AIRK entry.</p>}</div>
          <div><h4>After saving</h4>{item.review.after ? <pre>{visibleText(item.review.after)}</pre> : <p>No AIRK entry.</p>}</div></div></details></li>)}
        {same.map(item => <li key={item.key}><strong class="name">{CLIENTS[item.client].label}</strong><Pill tone="quiet">{CHANGES.none}</Pill><span class="path grow">{visibleText(item.review.file)}</span></li>)}</ul>
      <p class="muted">Other servers and settings stay. The folders available to agents stay the same.</p></section>}
    {skills.length > 0 && <section class="card" aria-label="AIRK skills"><h3>AIRK skills</h3>
      <ul class="lines">{skills.map(item => <li key={item.key} class="agent-all-item">{named(item, change(item), `${change(item)} in ${visibleText(item.review.destination.path)}`)}
        <span class="path grow" data-skill-folder>{visibleText(item.review.destination.path)}</span>{said(item)}
        <p class="muted">For {listOf(item.serves.map(client => CLIENTS[client].label))}.{item.review.counts.kept > 0 && ` AIRK leaves ${plural(item.review.counts.kept, 'skill')} alone. The page of one client says why.`}</p>
        <details><summary>The {plural(writes(item.review), 'skill')}</summary><p>{titlesOf(written(item))}</p></details></li>)}</ul>
      <p class="muted">The files are part of the installed AIRK. Nothing is downloaded.</p></section>}
    {left.length > 0 && <section class="card" aria-label="Left as they are"><h3>Left as they are</h3>
      <ul class="lines">{left.map(row => <li key={row.key}><strong class="name">{row.name}</strong><span class="grow">{row.failure.message}</span>
        {row.client && BY_HAND.has(row.failure.code) && <Button look="link" label={`${byHand} in ${row.name}`} onClick={() => open(row.client!)}>{byHand}</Button>}</li>)}</ul></section>}
    <footer class="page-foot">{ended ? <>
      <p class="grow muted">{connect ? 'Start a new session in each client to use the change. AIRK did not see the clients use it.' : 'A session that is already open can still use AIRK. Personal skills stay in place.'}</p>
      {connect && <Button disabled={!canTest} onClick={test}>Test all connections</Button>}
      <Button look="primary" onClick={close}>Done</Button></>
      : <><strong class="grow" role="status">{chosen.length === 0 ? 'Nothing to change.' : `${plural(chosen.length, 'change')} selected`}</strong>
        <Button look="link" disabled={phase === 'saving'} onClick={close}>{items.length === 0 ? 'Back' : 'Cancel'}</Button>
        {items.length > 0 && <Button look="primary" busy={phase === 'saving'} disabled={chosen.length === 0} onClick={save}>{`Save ${plural(chosen.length, 'change')}`}</Button>}</>}</footer>
  </section>;
}

/** The choice stays while other pages are open. */
let rememberedPlace: string | null = null;

export function AllClients({ calls, folders, open, go, epoch }: {
  calls: AgentSetupCalls;
  /** The approved folders, to find the one that an editor has open. */
  folders: readonly { id: string; path: string }[] | null;
  /** Shows the page of one client. */
  open(client: SkillClient): void;
  go: Go; epoch: number;
}): JSX.Element {
  const status = useRead(signal => request<AgentSetupStatus>(calls, 'status', {}, setupStatus, signal), [epoch]);
  const [picked, pick] = useState<string | null>(null), [off, setOff] = useState<ReadonlySet<SkillClient>>(new Set()), [skills, setSkills] = useState(true);
  const [prepared, setPrepared] = useState<{ turn: number; value: Prepared } | null>(null), [testTurn, setTestTurn] = useState(0);
  const asking = useAction(), [lifetime] = useState(() => new AbortController()), here = useOpenFolder(folders);
  useLayoutEffect(() => () => lifetime.abort(), [lifetime]);
  const found = status.value, choices = found?.choices ?? [], rows = new Map(found?.clients.map(row => [row.client, row]));
  const known = (id: string | null) => id !== null && choices.some(place => place.id === id) ? id : null;
  const selected = picked !== null ? known(picked) ?? '' : known(rememberedPlace) ?? known(here) ?? known(agreed(found)) ?? '';
  const ticked = CLIENT_IDS.filter(client => !off.has(client)), entered = (client: SkillClient) => rows.get(client)?.in_settings_file === true;
  /** A file with several AIRK entries has none that the status can name, and a removal takes them all. */
  const removable = (client: SkillClient) => entered(client) || rows.get(client)?.issue === 'client_entry_ambiguous';
  const ask = (action: Action) => void asking.run(
    () => prepare(calls, action, action === 'connect' ? ticked : ticked.filter(removable), selected, skills, lifetime.signal),
    value => { setTestTurn(0); setPrepared(before => ({ turn: (before?.turn ?? 0) + 1, value })); });
  // The tests go to the clients that the last read of the settings files found, so they wait for a read that is under way.
  const [testing, setTesting] = useState(false), canTest = found !== null && !status.busy && !testing && !asking.busy;
  const test = () => { setTestTurn(turn => turn + 1); focusSoon('all-tests'); };
  const tests = <Tests calls={calls} clients={CLIENT_IDS.filter(entered)} turn={testTurn} open={open} running={setTesting} />;
  /** Without a default search location the button is off and cannot take the focus. The heading of the page takes it then. */
  const back = () => { setPrepared(null); setTimeout(() => { const button = document.getElementById(REVIEW); if (!button || button.matches(':disabled')) focusSoon(); else button.focus(); }); };
  // The tests keep their place in both views, so that a run goes on when the review closes.
  return <>
    {prepared ? <ReviewAll key={prepared.turn} prepared={prepared.value} place={choices.find(place => place.id === prepared.value.location) ?? null} calls={calls}
      saved={status.again} test={test} canTest={canTest} open={open} close={back} /> : <>
    <section class="card agent-all" aria-label="Connect all clients">
      <div class="section-head"><h3>Connect all clients</h3><Link to={pathOf('folders')} go={go}>Shared availability</Link></div>
      <p>Every client gets the same default search location. Any local program that reaches AIRK can read the folders made available to agents.</p>
      <Trouble failure={status.failure} again={status.again} />
      {status.busy && !found && <p role="status">Checking the settings files…</p>}
      {found && <>
        <div class="field"><label for="all-location">Default search location</label>
          <select id="all-location" value={selected} disabled={asking.busy} aria-describedby={selected !== '' && selected === here ? 'all-location-note' : undefined}
            onChange={event => { const next = event.currentTarget.value; rememberedPlace = next || null; pick(next); asking.clear(); }}>
            <option value="">Choose a folder or group</option>
            {choices.map(place => <option value={place.id} key={place.id}>{visibleText(place.name)} · {place.kind}</option>)}
          </select>
          {selected !== '' && selected === here && <p id="all-location-note" class="muted">The folder that this window has open.</p>}
        </div>
        <table class="agent-all-clients"><thead><tr><th scope="col">Client</th><th scope="col">In its settings file now</th></tr></thead>
          <tbody>{CLIENT_IDS.map(client => <tr key={client}>
            <td><label class="agent-check"><input type="checkbox" checked={!off.has(client)} disabled={asking.busy} onChange={() => setOff(flip(off, client))} /><span>{CLIENTS[client].label}</span></label></td>
            <td>{entryWords(rows.get(client))}</td></tr>)}</tbody></table>
      </>}
    </section>
    <section class="card agent-all" aria-label="AIRK skills">
      <div class="section-head"><h3>AIRK skills <Pill tone="quiet">Optional</Pill></h3>
        <label class="agent-check"><input type="checkbox" checked={skills} disabled={asking.busy} onChange={() => setSkills(!skills)} /><span>Install or update the skills</span></label></div>
      <p class="muted">These personal folders reach every client, so AIRK keeps no other copy of a skill.</p>
      <ul class="lines">{OWN_FOLDERS.map(folder => <FolderLine key={folder.client} folder={folder} epoch={epoch} />)}</ul>
    </section>
    <Trouble failure={asking.failure} />
    <footer class="page-foot">
      <p class="grow muted">{asking.busy ? <span role="status">Reading each settings file…</span> : 'Nothing is written before the review.'}</p>
      <Button disabled={!canTest} onClick={test}>Test all connections</Button>
      {ticked.some(removable) && <Button busy={asking.busy} onClick={() => ask('disconnect')}>Disconnect all</Button>}
      <Button id={REVIEW} look="primary" icon="arrow" disabled={selected === '' || ticked.length === 0} busy={asking.busy} onClick={() => ask('connect')}>Review changes</Button>
    </footer></>}
    {tests}
    {!prepared && <>
      <p class="muted">Connecting a client alone never adds skills. This review adds them only when it lists them, and AIRK leaves personal skills in place when you disconnect or upgrade.</p>
      <p><Link to={topicPath('agents')} go={go}>Agent setup guide</Link></p>
    </>}
  </>;
}
