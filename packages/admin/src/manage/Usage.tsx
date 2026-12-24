// SPDX-License-Identifier: Apache-2.0
import type { JSX } from 'preact';
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'preact/hooks';
import { pathOf, topicPath } from '../address';
import { Icon } from '../icons';
import { Link, type Go } from '../navigation';
import { readCatalog } from './catalog';
import { Button, CopyButton, Notice, Trouble, focusSoon, useRead } from './parts';
import { FOLDER_PICKER, UsageFolderPicker } from './UsageFolderPicker';
import { UsageTable, type Disclosure } from './UsageTable';
import { coverage, folderOptions, formatCount, readUsage, usageCsv, usageResults, type Days, type FolderOption, type UsageMemory, type UsageSnapshot } from './usageData';

const HEADING = 'usage-heading';
const REVIEW = 'usage-review-sharing';
const DAY = 86_400_000;
const LOSS: Record<NonNullable<UsageSnapshot['incomplete']>, string> = {
  not_saved: 'AIRK could not save some counts.',
  file_replaced: 'AIRK set aside a damaged counts file and started a new one.',
  other_version: 'The counts file belongs to another version of AIRK. This version leaves it as it is.',
};

function useUtcRollover(again: () => void): void {
  useEffect(() => {
    let day = Math.floor(Date.now() / DAY), timer = 0;
    const check = () => {
      clearTimeout(timer);
      const next = Math.floor(Date.now() / DAY);
      if (day !== next) { day = next; again(); }
      timer = window.setTimeout(check, (next + 1) * DAY - Date.now() + 25);
    };
    check();
    document.addEventListener('visibilitychange', check);
    return () => { clearTimeout(timer); document.removeEventListener('visibilitychange', check); };
  }, [again]);
}

export function Usage({ epoch, memory, go }: { epoch: number; memory: UsageMemory; go: Go }): JSX.Element {
  const read = useRead(readUsage, [epoch]), catalog = useRead(readCatalog, [epoch]);
  useUtcRollover(read.again);
  const [view, setView] = useState(() => ({ ...memory }));
  const retry = useRef(false), filterFocus = useRef<string | null>(null);
  const update = (change: Partial<UsageMemory>) => {
    Object.assign(memory, change);
    setView({ ...memory });
  };
  const { folder, days, sort, groups, details, failures } = view;
  const snapshot = read.failure ? null : read.value;
  const readingFolders = catalog.busy && catalog.value === null;
  const catalogs = catalog.failure && !catalog.busy ? null : catalog.value;
  const canFilter = catalogs !== null;
  const { options, base } = useMemo(() => folderOptions(snapshot, catalogs), [snapshot, catalogs]);
  const selected = folder === null ? undefined : base.get(folder);
  const label = folder === null ? 'All folders' : selected?.label ?? (readingFolders ? 'Reading folders…' : 'Folder unavailable');
  const result = useMemo(() => {
    if (!snapshot || readingFolders && folder !== null) return null;
    const result = usageResults(snapshot, days, folder, sort, base);
    if (!readingFolders) return result;
    const groups = result.groups.map(group => ({ ...group, children: group.children.filter(row => row.folder?.status === 'removed') }));
    return { ...result, groups, childCount: groups.reduce((sum, group) => sum + group.children.length, 0) };
  }, [snapshot, days, folder, sort, base, readingFolders]);
  const dates = snapshot && coverage(snapshot, days);
  const populated = !!result?.groups.length;
  const defaultOpen = (result?.childCount ?? 0) <= 20;
  const expanded = (agent: Parameters<typeof groups.get>[0]) => groups.get(agent) ?? defaultOpen;
  const branches = result?.groups.filter(group => group.children.length !== 0) ?? [];
  const someOpen = branches.some(group => expanded(group.main.agent));
  useEffect(() => {
    if (!result || folder !== null || readingFolders) return;
    const next = new Map(memory.groups);
    for (const { main, children } of result.groups) {
      if (children.length && !next.has(main.agent)) next.set(main.agent, defaultOpen);
    }
    if (next.size !== memory.groups.size) update({ groups: next });
  }, [result, folder, defaultOpen, readingFolders]);
  const setDays = (value: Days) => update({ days: value, ...(folder === null ? { all: { days: value, sort } } : {}) });
  const setSort = (column: typeof sort.column) => {
    const next = { column, ascending: sort.column === column ? !sort.ascending : column === 'name' };
    update({ sort: next, ...(folder === null ? { all: { days, sort: next } } : {}) });
  };
  const toggle = (id: string, kind: Disclosure) => {
    const next = new Set(view[kind]);
    if (!next.delete(id)) next.add(id);
    update({ [kind]: next });
  };
  const setFolder = (id: string | null, opener = '') => {
    if (id === folder) return;
    if (id === null) update({ folder: null, ...view.all, filterOpener: '' });
    else update({ folder: id, filterOpener: opener || view.filterOpener });
    if (id === null || opener) filterFocus.current = id === null ? view.filterOpener || FOLDER_PICKER : FOLDER_PICKER;
  };
  useLayoutEffect(() => {
    if (filterFocus.current === null || !canFilter) return;
    const target = document.getElementById(filterFocus.current) ?? document.getElementById(FOLDER_PICKER);
    filterFocus.current = null;
    target?.focus();
  }, [folder, canFilter]);
  const refresh = () => { if (!read.busy && !catalog.busy) { read.again(); catalog.again(); } };

  // The page keeps view choices, focus and scroll only in the current shell session.
  const restore = useRef({ focus: memory.focus, scroll: memory.scroll, waiting: true });
  useLayoutEffect(() => {
    if (snapshot) {
      const didRetry = retry.current;
      if (didRetry) { retry.current = false; focusSoon(HEADING); }
      if (!restore.current.waiting || catalog.busy) return;
      const { focus, scroll } = restore.current;
      restore.current.waiting = false;
      if ((focus || scroll) && !didRetry) {
        const scroller = document.querySelector('main');
        scroller?.scrollTo(0, scroll);
        if (focus) (document.getElementById(focus) ?? document.getElementById(HEADING))?.focus({ preventScroll: true });
      }
    }
  }, [snapshot, catalog.busy]);
  useEffect(() => {
    const scroller = document.querySelector('main');
    const moved = () => {
      if (restore.current.waiting) return;
      memory.scroll = scroller?.scrollTop ?? 0;
    };
    scroller?.addEventListener('scroll', moved);
    return () => scroller?.removeEventListener('scroll', moved);
  }, [memory]);

  const diagnostic = <Link to={pathOf('diagnostics')} go={go} look="button link"><Icon name="service" /><span>Diagnostics</span></Link>;
  const sharing = selected?.folder && canFilter ? <FolderSharing option={selected} go={go} /> : null;
  const obsolete = folder !== null && !selected && canFilter && !populated && !result?.hidden;
  const removed = selected?.status === 'removed';
  const unavailable = folder !== null && !obsolete && !removed && selected?.status !== 'live';
  return <section class="usage" onFocusIn={event => {
    const target = event.target;
    if (target instanceof HTMLElement && target.id) memory.focus = target.id;
  }}>
    <header class="page-head">
      <h2 id={HEADING} tabIndex={-1}>Agent tool calls</h2>
      {!read.failure && <div class="actions">
        <button id="usage-refresh" type="button" class="button link" aria-disabled={read.busy || catalog.busy} aria-busy={read.busy || catalog.busy} onClick={refresh}><Icon name="refresh" /><span>Refresh</span></button>
        {snapshot && dates && result && populated && catalogs && (!folder || selected) &&
          <CopyButton text={() => usageCsv(snapshot, dates, result, selected)} label="Copy as CSV" disabled={read.busy || catalog.busy} />}
      </div>}
    </header>
    <div class="usage-toolbar">
      <fieldset class="usage-period" aria-label="Period">
        {([7, 30] as const).map(value => <label key={value}>
          <input id={'usage-days-' + value} name="usage-period" type="radio" checked={days === value} onChange={() => setDays(value)} />
          <span>{value} days</span>
        </label>)}
      </fieldset>
      <UsageFolderPicker options={options} label={label} selected={folder} disabled={!canFilter} change={setFolder} />
      {folder !== null && <Button id="usage-clear-filter" look="link" onClick={() => setFolder(null)}>Clear filter</Button>}
      {dates && <span class="usage-dates muted">{dates.label}</span>}
    </div>
    {readingFolders ? <p class="muted" role="status">Reading folders…</p> : <Trouble failure={catalog.failure} again={catalog.again} />}
    {read.busy && <p class="muted" role="status">{snapshot ? 'Refreshing call counts…' : 'Reading call counts…'}</p>}
    {read.failure && !read.busy && <Notice tone="bad" action={<Button look="link" onClick={() => { retry.current = true; read.again(); }}>Try again</Button>}>
      AIRK could not read the call counts. {read.failure.message}
    </Notice>}
    {snapshot && dates && result && <div class="usage-results" aria-busy={read.busy}>
      {snapshot.incomplete && <Notice action={diagnostic}>{LOSS[snapshot.incomplete]} {populated ? 'The numbers below may be low.' : 'No counts are available for this period.'}</Notice>}
      {result.hidden > 0n && <Notice>{formatCount(result.hidden)} {result.hidden === 1n ? 'agent–folder row is' : 'agent–folder rows are'} outside this view’s limit. {folder === null ? 'Agent totals include all calls.' : 'This folder’s counts may be low.'}</Notice>}
      {removed && <p class="muted">This folder was removed.</p>}
      {obsolete && <Notice>Counts for this folder are no longer available.</Notice>}
      {unavailable && <p class="muted">Folder unavailable.</p>}
      {populated ? <>
        <div class="usage-summary">
          <p role="status" aria-live="polite" aria-atomic="true" class="usage-summary-total"><strong>{formatCount(result.summary.calls)} {result.summary.calls === 1n ? 'call' : 'calls'}</strong> · <strong class={result.summary.failed > 0n ? 'usage-positive-failures' : undefined}>{formatCount(result.summary.failed)} failed</strong></p>
          <p class="usage-summary-note muted">{folder === null ? 'One call can appear in several folders. It counts once for the agent.' : 'Only calls that used ' + label + '.'}</p>
          {branches.length > 0 && <Button id="usage-groups" look="link" onClick={() => update({ groups: new Map([...groups, ...branches.map(group => [group.main.agent, !someOpen] as const)]) })}>{someOpen ? 'Collapse all' : 'Expand all'}</Button>}
        </div>
        <div class="card usage-card">
          <UsageTable result={result} caption={'Agent tool calls, ' + label + ', ' + dates.range}
            folder={folder} sort={sort} setSort={setSort} expanded={expanded}
            toggleGroup={agent => update({ groups: new Map(groups).set(agent, !expanded(agent)) })}
            details={details} failures={failures} toggle={toggle} filter={setFolder} canFilter={canFilter} />
          {sharing}
        </div>
      </> : <>
        {!snapshot.incomplete && !obsolete && !unavailable && result.hidden === 0n && <EmptyUsage snapshot={snapshot} days={days} folder={selected} short={dates.short} sharing={selected?.folder ? <FolderSharing option={selected} go={go} empty /> : null} go={go} showLonger={() => setDays(30)} />}
        {(snapshot.incomplete || result.hidden > 0n) && sharing && <div class="card usage-card">{sharing}</div>}
      </>}
    </div>}
    <footer class="page-foot">
      <Link to={pathOf('agents')} go={go} look="button link"><Icon name="person" /><span>Agent setup</span></Link>
      {diagnostic}
      <p class="muted">Only agent calls to AIRK are counted. Counts stay on this computer for up to 30 days.</p>
    </footer>
    <p class="muted usage-storage">AIRK stores the UTC day, agent family, tool, folder ID and call and failure counts. It stores no questions, paths, arguments or results. Purging an index deletes its folder counts.</p>
  </section>;
}

function FolderSharing({ option, go, empty }: { option: FolderOption; go: Go; empty?: boolean }): JSX.Element {
  const folder = option.folder!;
  return <div class="card-row usage-sharing">
    {!empty && <><Icon name="folder" /><strong>{option.label}</strong></>}
    <span>Available to AI agents</span>
    <strong class={folder.sharing.on && !folder.sharing.review ? 'usage-sharing-on' : undefined}>{folder.sharing.review ? 'Off · Review needed' : folder.sharing.on ? 'On' : 'Off'}</strong>
    <span class="grow" />
    <Button id={REVIEW} look={empty ? 'primary' : 'link'} onClick={() => go(pathOf('folders'), { name: 'sharing', folder: folder.id, fromUsage: true })}>Review sharing</Button>
  </div>;
}

function EmptyUsage({ snapshot, days, folder, short, sharing, go, showLonger }: {
  snapshot: UsageSnapshot; days: Days; folder?: FolderOption; short: boolean; sharing: JSX.Element | null; go: Go; showLonger(): void;
}): JSX.Element {
  if (folder) return <section class="card usage-empty usage-folder-empty">
    <span class="tile"><Icon name="folder" size={24} /></span>
    <div class="usage-empty-body">
      <h3>No calls for {folder.label}</h3>
      <p class="muted">AIRK recorded no calls for this folder {short ? 'in the available days' : 'in the last ' + days + ' days'}.</p>
      {sharing}
    </div>
  </section>;
  if (days === 7 && snapshot.periods.get(30)!.rows.length > 0) return <section class="card usage-empty">
    <h3>No agent calls in the last 7 days</h3><Button look="link" onClick={showLonger}>Show 30 days</Button>
  </section>;
  const first = coverage(snapshot, 30).short;
  return <section class="card usage-empty">
    <span class="tile"><Icon name="person" size={24} /></span>
    <div class="usage-empty-body">
      <h3>{first ? 'No agent calls yet' : 'No agent calls in the last 30 days'}</h3>
      <p class="muted">Share a folder with agents, then add AIRK to your agent in Agent setup. Calls appear here after the agent uses AIRK.</p>
      <div class="actions">
        <Link to={pathOf('agents')} go={go} look="button primary"><span>Open Agent setup</span></Link>
        <Link to={topicPath('agents')} go={go} look="button link"><Icon name="book" /><span>Agent setup guide</span></Link>
      </div>
    </div>
  </section>;
}
