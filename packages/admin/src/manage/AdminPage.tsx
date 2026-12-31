// SPDX-License-Identifier: Apache-2.0
// Admin: approved folders, saved groups, the local service and agent setup.
import type { JSX } from 'preact';
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'preact/hooks';
import { pathOf, type ManagePage } from '../address';
import { dropLeft, forgetDraft, leftChanges, onLeftChanges, unfinished, type Sent } from '../kept';
import { Link, type Go } from '../navigation';
import { readCatalog, type Catalog, type Folder } from './catalog';
import { Diagnostics, type SignOutState } from './Diagnostics';
import { Folders } from './Folders';
import { Groups } from './Groups';
import { AgentSetup } from './AgentSetup';
import type { SkillsView } from './skills';
import { readHealth, type Health } from './health';
import type { Failure } from './native';
import { Sharing } from './Sharing';
import { Usage } from './Usage';
import type { UsageMemory } from './usageData';
import { Button, Notice, StaleCatalogContext, Trouble, useRead } from './parts';

/** What a page shows below its tab. It lives in the browser's history, so Back works, and never in the address. */
export type View = { name: 'list' } | { name: 'add' } | { name: 'exclusions' | 'storage' | 'move'; folder: string } | { name: 'sharing'; folder: string; fromUsage?: boolean } | { name: 'group'; group: string | null } | SkillsView;
export const LIST: View = { name: 'list' };
export type PageProps = {
  catalog: Catalog; health: ReadonlyMap<string, Health>; view: View; go: Go;
  show(view: View): void; reload(): void; reloadHealth(): void;
  /** AIRK took the request to delete the stored index of this folder. */
  purging(folder: string): void;
  /** "Last checked at 14:32" while the page shows an earlier state. Null when what it shows was read just now. */
  checked: string | null;
};

export const ADMIN_TABS: readonly [ManagePage, string][] = [['folders', 'Folders'], ['groups', 'Groups'], ['diagnostics', 'Diagnostics'], ['agents', 'Agent setup'], ['usage', 'Usage']];
const POLL_MS = 2_000, SETTLE_MS = 5_000;

/** The state of every folder, read a few folders at a time. Folders with work in progress are read again until it ends,
 * and folders whose state is not settled are read again less often: the watcher vouches for a new index only a moment after it. */
function useHealth(folders: readonly Folder[] | null): { health: ReadonlyMap<string, Health>; again(): void; /** When the last read of every folder began. */ at: number | null } {
  const [at, setAt] = useState<number | null>(null), [health, setHealth] = useState<ReadonlyMap<string, Health>>(new Map()), [turn, setTurn] = useState(0);
  const key = folders?.map(folder => folder.binding).join() ?? '';
  useEffect(() => {
    if (!folders?.length) return;
    const ended = new AbortController();
    const timers = new Set<number>();
    const later = (list: readonly Folder[], wait: number) => {
      if (!list.length) return;
      const timer = window.setTimeout(() => { timers.delete(timer); void read(list); }, wait);
      timers.add(timer);
    };
    const read = async (list: readonly Folder[]) => {
      const busy: Folder[] = [], open: Folder[] = [];
      // The service admits 16 requests at once, and each folder takes three.
      for (let at = 0; at < list.length; at += 4) {
        const part = list.slice(at, at + 4), found = await Promise.all(part.map(folder => readHealth(folder, ended.signal)));
        if (ended.signal.aborted) return;
        setHealth(now => { const next = new Map(now); part.forEach((folder, index) => next.set(folder.binding, found[index]!)); return next; });
        part.forEach((folder, index) => {
          const { job, paused, label } = found[index]!;
          if (job && (!paused || job.running || job.work === 'applying_exclusion')) busy.push(folder); else if ((!paused && label !== 'Ready' && label !== 'Failed') || label === 'Unknown') open.push(folder);
        });
      }
      later(busy, POLL_MS);
      later(open, SETTLE_MS);
    };
    const began = Date.now();
    void read(folders).then(() => { if (!ended.signal.aborted) setAt(began); });
    return () => { ended.abort(); timers.forEach(clearTimeout); };
  }, [key, turn]);
  // Health belongs to a registration. A moved index has a new one, so what was read of the old one says nothing about it.
  const shown = useMemo(() => new Map(folders?.flatMap(folder => { const state = health.get(folder.binding); return state ? [[folder.id, state] as const] : []; })), [folders, health]);
  return { health: shown, again: () => setTurn(now => now + 1), at };
}

/**
 * `epoch` grows when the page reads its state again: after a break, a change in another tab, and a return to the tab once
 * AIRK answers. `doubted` is the time from which an older state is no longer called the present one, which a return sets at once.
 * An editor has neither a return nor a sign-out.
 */
export function AdminPage({ page, view, show, go, epoch, doubted: since = 0, signOut, usage, usageSession, usageAvailable }: { page: ManagePage; view: View; show(view: View): void; go: Go; epoch: number; doubted?: number; signOut?: SignOutState; usage: UsageMemory; usageSession: number; usageAvailable: boolean }): JSX.Element {
  const usageSharing = page === 'folders' && view.name === 'sharing' && view.fromUsage;
  const hasOwnCatalog = page === 'usage' || usageSharing;
  const catalog = useRead(hasOwnCatalog ? null : readCatalog, [epoch, hasOwnCatalog]), folders = catalog.value?.folders ?? null, health = useHealth(hasOwnCatalog ? null : folders);
  const first = useRef(true), [doubted, setDoubted] = useState(0);
  useLayoutEffect(() => { if (!first.current) setDoubted(Date.now()); }, [epoch]);
  useEffect(() => { if (first.current) first.current = false; else health.again(); }, [epoch]);
  // The last state counts as old until both reads have answered since.
  const read = catalog.at !== null && (!hasOwnCatalog && folders?.length ? health.at !== null : true) ? Math.min(catalog.at, !hasOwnCatalog && folders?.length ? health.at! : catalog.at) : null;
  const old = read !== null && read < Math.max(doubted, since), seen = useRef(read);
  if (!old) seen.current = read;
  const checked = old && seen.current !== null ? `Last checked at ${new Date(seen.current).toLocaleTimeString([], { timeStyle: 'short' })}` : null;
  // The deletion of an index goes on in the service. From its acknowledgement the list is read until it has ended, and each
  // look starts after the last one has answered, however long that took.
  const [skillsRefresh, refreshSkills] = useState(0);
  const [purges, setPurges] = useState<ReadonlySet<string>>(new Set());
  const listed = useMemo(() => catalog.value && { ...catalog.value, removed: catalog.value.removed.map(folder => folder.removed === 'kept' && purges.has(folder.id) ? { ...folder, removed: 'purging' as const } : folder) }, [catalog.value, purges]);
  const deleting = listed?.removed.some(folder => folder.removed === 'purging') === true;
  useEffect(() => {
    if (!deleting || catalog.busy) return;
    const timer = setTimeout(catalog.again, POLL_MS);
    return () => clearTimeout(timer);
  }, [deleting, catalog.busy]);
  const props: PageProps | null = listed && { catalog: listed, purging: id => setPurges(now => new Set(now).add(id)), health: health.health, view, go, show, reload: catalog.again, reloadHealth: health.again, checked };
  return <StaleCatalogContext.Provider value={catalog.again}><div class={page === 'usage' ? 'page usage-page' : 'page'}>
    <div class="page-title"><h1 tabIndex={-1}>Admin</h1><span class="muted" role="status">{!hasOwnCatalog && checked && `${checked}.${catalog.failure ? '' : ' Checking again…'}`}</span></div>
    <nav class="tabs" aria-label="Admin">{ADMIN_TABS.map(([name, label]) => <Link key={name} to={pathOf(name)} go={go} current={name === page}>{label}</Link>)}</nav>
    <LeftChanges after={() => { catalog.again(); health.again(); refreshSkills(now => now + 1); }} />
    {!hasOwnCatalog && <Trouble failure={catalog.failure} again={catalog.again} />}
    {page === 'usage' ? usageAvailable && <Usage key={usageSession} memory={usage} epoch={epoch + skillsRefresh} go={go} />
      : page === 'folders' && view.name === 'sharing' && view.fromUsage ? <UsageSharing key={view.folder} fresh={epoch} view={view} go={go} show={show} />
      : page === 'agents' ? <AgentSetup view={view} show={show} go={go} epoch={epoch + skillsRefresh} folders={folders} /> : page === 'diagnostics' ? <Diagnostics catalog={catalog.value} health={health.health} reload={catalog.again} reloadHealth={health.again} epoch={epoch} checked={checked} signOut={signOut} />
      : props === null ? catalog.failure ? null : <p class="muted" role="status">Reading your folders…</p>
      : page === 'folders' ? <Folders {...props} /> : <Groups {...props} />}
  </div></StaleCatalogContext.Provider>;
}

/** A Usage link must confirm that the exact folder still exists before opening its switch. */
function UsageSharing({ fresh, view, go, show }: { fresh: number; view: Extract<View, { name: 'sharing' }>; go: Go; show(view: View): void }): JSX.Element {
  const catalog = useRead(readCatalog, [fresh]);
  const back = <Link to={pathOf('usage')} go={go} look="button link">Back to Usage</Link>;
  if (catalog.failure) return <>{back}<Trouble failure={catalog.failure} again={catalog.again} /></>;
  if (!catalog.value) return <>{back}<p role="status">Reading your folders…</p></>;
  if (!catalog.value.folders.some(folder => folder.id === view.folder)) return <Notice action={back}>This folder was removed.</Notice>;
  return <StaleCatalogContext.Provider value={catalog.again}><Sharing catalog={catalog.value} view={view} go={go} show={next => show(next.name === 'sharing' ? { ...next, fromUsage: true } : next)}
    folder={view.folder} fromUsage health={new Map()} checked={null} reload={catalog.again} reloadHealth={() => {}} purging={() => {}} /></StaleCatalogContext.Provider>;
}

/** Changes that Admin follows: their page was left, or AIRK still works on them. */
function LeftChanges({ after }: { after(): void }): JSX.Element {
  const [changes, setChanges] = useState(leftChanges());
  useEffect(() => { setChanges(leftChanges()); return onLeftChanges(() => setChanges(leftChanges())); }, []);
  return <>{changes.map(change => <LeftChange key={change.number} change={change} after={after} />)}</>;
}
type State = 'waiting' | 'running' | 'done' | Failure;
function LeftChange({ change, after }: { change: Sent; after(): void }): JSX.Element {
  const [state, setState] = useState<State>('waiting'), here = useRef(true), timer = useRef(0);
  const follow = (outcome: Sent['outcome']) => void outcome.then(reply => {
    if (!here.current) return;
    // AIRK took the change, which is no success yet. The next look starts after this one.
    if (reply.ok && unfinished(reply.value)) { setState('running'); timer.current = window.setTimeout(() => follow(change.check()), POLL_MS); return; }
    const undone = reply.ok ? change.undone?.(reply.value) ?? null : null;
    setState(!reply.ok ? reply.failure : undone === null ? 'done' : { code: 'undone', message: undone, unknown: false });
    if (!reply.ok) return;
    if (change.draft) forgetDraft(change.draft);
    after();
  });
  useEffect(() => { here.current = true; follow(change.outcome); return () => { here.current = false; clearTimeout(timer.current); }; }, [change]);
  const close = <Button look="link" onClick={() => dropLeft(change)}>Close</Button>, look = <Button look="link" onClick={() => { setState('waiting'); follow(change.check()); }}>Check what happened</Button>;
  return state === 'waiting' ? <Notice>AIRK has not answered yet: {change.doing}.</Notice>
    : state === 'running' ? <Notice>AIRK is still at work: {change.doing}.</Notice>
    : state === 'done' ? <Notice tone="good" action={close}>AIRK finished: {change.doing}.</Notice>
    : <Notice tone="bad" action={state.unknown ? look : close}>{state.unknown ? `It is not known whether AIRK finished: ${change.doing}.` : `AIRK did not finish: ${change.doing}.`} {state.message}</Notice>;
}
