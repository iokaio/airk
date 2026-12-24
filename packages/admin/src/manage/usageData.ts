// SPDX-License-Identifier: Apache-2.0
// Usage presentation shared by the browser and VS Code. The read owns both UTC windows and the agent totals.
import type { AgentUsage, ClientFamily, UsagePeriod, UsageRow } from '../../../contracts-gen/i3';
import { CLIENT_FAMILIES } from '../../../contracts-gen/i3.agent-catalog';
import { call } from '../api';
import { CALLS } from '../operations';
import type { Catalog, Folder } from './catalog';
import { arr, pickReply, num, rec, str, type Reply } from './native';

// The native schema owns the roster. Keep the existing Usage labels that
// require special spacing, capitalization or a different display name.
const labelOverrides: Partial<Record<ClientFamily, string>> = {
  unknown: 'Other', native_scheduler: 'AIRK scheduler', cli: 'AIRK CLI', vscode: 'VS Code',
  roo: 'Roo Code', copilot_cli: 'GitHub Copilot CLI', open_code: 'OpenCode',
  amazon_q: 'Amazon Q', connection_test: 'Connection test',
};
const agentLabels = new Map<string, string>(CLIENT_FAMILIES.map(agent =>
  [agent, labelOverrides[agent] ?? agent.replace(/(?:^|_)([a-z])/g, (_, letter: string) => ' ' + letter.toUpperCase()).trim()]));
const agentLabel = (agent: ClientFamily): string => agentLabels.get(agent) ?? agent;

const toolNames = new Map(Object.entries({
  project_overview: 'Overview', search: 'Search', read_source: 'Read source', map_change: 'Map change',
  related_code: 'Related code', airk_help: 'Help',
}));
export const toolLabel = (tool: string): string => toolNames.get(tool) ?? tool;

type Counts = { calls: bigint; failed: bigint };
type ExactRow = Omit<UsageRow, keyof Counts> & Counts;
type ExactPeriod = Omit<UsagePeriod, 'rows' | 'folders_left_out'> & { rows: ExactRow[]; folders_left_out: bigint };
export type UsageSnapshot = Omit<AgentUsage, 'periods'> & { periods: Map<number, ExactPeriod> };
export type Days = 7 | 30;
type Column = 'name' | 'calls' | 'failed';
export type Sort = { column: Column; ascending: boolean };
export type UsageMemory = {
  days: Days; folder: string | null; sort: Sort; all: { days: Days; sort: Sort };
  groups: Map<ClientFamily, boolean>; details: Set<string>; failures: Set<string>;
  filterOpener: string; focus: string; scroll: number;
};
export const createUsageMemory = (): UsageMemory => {
  const sort: Sort = { column: 'calls', ascending: false };
  return { days: 7, folder: null, sort, all: { days: 7, sort }, groups: new Map(), details: new Set(),
    failures: new Set(), filterOpener: '', focus: '', scroll: 0 };
};

const DAY = 86_400_000;
const date = (iso: string) => new Date(iso + 'T00:00:00Z');
const utc = (day: Date) => day.toISOString().slice(0, 10);
const validDay = (value: unknown): value is string => typeof value === 'string' && /^\d{4}-\d\d-\d\d$/u.test(value)
  && value >= '1970-01-01' && Number.isFinite(+date(value)) && utc(date(value)) === value;
const exact = (value: unknown): bigint | null =>
  typeof value === 'string' && /^(0|[1-9]\d{0,19})$/u.test(value) && BigInt(value) <= 18_446_744_073_709_551_615n ? BigInt(value) : null;
const ZERO = { calls: 0n, failed: 0n };
const add = (to: Counts, part: Counts): void => { to.calls += part.calls; to.failed += part.failed; };

function rowOf(input: unknown): ExactRow | null {
  const row = rec(input), scope = rec(row?.of), agent = str(row?.agent), tool = str(row?.tool);
  const calls = exact(row?.calls), failed = exact(row?.failed);
  if (agent === null || tool === null || calls === null || failed === null || calls <= 0n || failed > calls) return null;
  const family = agentLabels.has(agent) ? agent as ClientFamily : 'unknown';
  if (scope?.kind === 'agent') return { agent: family, tool, calls, failed, of: { kind: 'agent' } };
  const id = str(scope?.index_id);
  return scope?.kind === 'folder' && id !== null && typeof scope.removed === 'boolean'
    ? { agent: family, tool, calls, failed, of: { kind: 'folder', index_id: id, removed: scope.removed } } : null;
}

export async function readUsage(signal: AbortSignal): Promise<Reply<UsageSnapshot>> {
  const result = await call(CALLS.usageRead, {}, signal);
  const reply = pickReply<UsageSnapshot>(result, 'reading call counts', input => {
    const first = input.first_day, last = input.last_day, incomplete = input.incomplete;
    if (!validDay(first) || !validDay(last) || first > last
      || incomplete !== null && incomplete !== 'not_saved' && incomplete !== 'file_replaced' && incomplete !== 'other_version') return null;
    const tools = arr(input.tools), periods = new Map<number, ExactPeriod>();
    if (!Array.isArray(input.tools) || !tools.every((tool): tool is string => typeof tool === 'string')) return null;
    for (const item of arr(input.periods)) {
      const period = rec(item), days = num(period?.days), left = exact(period?.folders_left_out);
      if (days !== 7 && days !== 30 || periods.has(days) || left === null || !Array.isArray(period?.rows)) return null;
      const rows: ExactRow[] = [];
      for (const input of period.rows) {
        const row = rowOf(input);
        if (!row) return null;
        rows.push(row);
      }
      periods.set(days, { days, rows, folders_left_out: left });
    }
    return periods.size === 2 ? { first_day: first, last_day: last, incomplete, tools, periods } : null;
  });
  if (reply.ok) return reply;
  const { failure } = reply;
  const unavailable = result.kind === 'failed' && result.envelope.error.class === 'unavailable';
  if (failure.unknown || (unavailable && !['usage_counts_unavailable', 'registry_busy'].includes(failure.code))) {
    return { ok: false, failure: { ...failure, unknown: false, message: 'Check Diagnostics if the problem continues.' } };
  }
  return reply;
}

const dayMonthYear = new Intl.DateTimeFormat('en-GB', { day: 'numeric', month: 'short', year: 'numeric', timeZone: 'UTC' });
const dayMonth = new Intl.DateTimeFormat('en-GB', { day: 'numeric', month: 'short', timeZone: 'UTC' });
export const formatCount = new Intl.NumberFormat().format;
export function coverage({ first_day, last_day }: UsageSnapshot, days: Days) {
  const end = date(last_day), start = new Date(Math.max(+date(first_day), +end - (days - 1) * DAY));
  const from = utc(start), available = Math.round((+end - +start) / DAY) + 1;
  const startLabel = start.getUTCFullYear() !== end.getUTCFullYear() ? dayMonthYear.format(start)
    : start.getUTCMonth() !== end.getUTCMonth() ? dayMonth.format(start) : String(start.getUTCDate());
  const range = (available > 1 ? startLabel + '–' : '') + dayMonthYear.format(end) + ' UTC';
  return { from, through: last_day, range, label: available < days ? available + (available === 1 ? ' day available · ' : ' days available · ') + range : range, short: available < days };
}

export type FolderOption = { id: string; label: string; status: 'live' | 'removed' | 'unavailable'; folder?: Folder };
const byName = (a: { label: string; id: string }, b: { label: string; id: string }) => a.label.localeCompare(b.label) || a.id.localeCompare(b.id);
export function folderOptions(snapshot: UsageSnapshot | null, catalog: Catalog | null) {
  const base = new Map<string, FolderOption>();
  for (const folder of catalog?.folders ?? []) base.set(folder.id, { id: folder.id, label: folder.name, status: 'live', folder });
  for (const row of snapshot?.periods.get(30)?.rows ?? []) {
    if (row.of.kind !== 'folder' || base.has(row.of.index_id)) continue;
    const { index_id: id } = row.of;
    const removed = row.of.removed || catalog?.removed.some(folder => folder.id === id && folder.removed === 'kept');
    base.set(id, { id, label: removed ? 'Removed folder' : 'Folder unavailable', status: removed ? 'removed' : 'unavailable' });
  }
  const labels = new Map<string, FolderOption[]>();
  for (const folder of [...base.values()].sort(byName)) {
    if (!labels.has(folder.label)) labels.set(folder.label, []);
    labels.get(folder.label)!.push(folder);
  }
  for (const same of labels.values()) {
    if (same.length > 1) same.forEach((folder, index) => { folder.label += ' (' + (index + 1) + ')'; });
  }
  const options = [...base.values()].sort((a, b) => Number(b.status === 'live') - Number(a.status === 'live') || byName(a, b));
  return { options, base };
}

export type DisplayRow = Counts & { id: string; label: string; agent: ClientFamily; folder: FolderOption | null; tools: Map<string, Counts> };
export type UsageGroup = { main: DisplayRow; children: DisplayRow[] };
const fresh = (agent: ClientFamily, folder: FolderOption | null): DisplayRow =>
  ({ ...ZERO, agent, folder, label: folder?.label ?? agentLabel(agent), id: folder ? agent + '-' + folder.id : agent, tools: new Map() });

export function usageResults(snapshot: UsageSnapshot, days: Days, folder: string | null, sort: Sort, known: ReadonlyMap<string, FolderOption>) {
  const period = snapshot.periods.get(days)!, rows = period.rows;
  const totals = new Map<ClientFamily, DisplayRow>(), children = new Map<ClientFamily, Map<string, DisplayRow>>();
  const tools = new Set(snapshot.tools);
  for (const row of rows) {
    if (folder !== null && (row.of.kind !== 'folder' || row.of.index_id !== folder)) continue;
    let target: DisplayRow;
    if (row.of.kind === 'agent' || folder !== null) {
      if (!totals.has(row.agent)) totals.set(row.agent, fresh(row.agent, null));
      target = totals.get(row.agent)!;
    } else {
      const id = row.of.index_id;
      if (!children.has(row.agent)) children.set(row.agent, new Map());
      const byFolder = children.get(row.agent)!;
      if (!byFolder.has(id)) byFolder.set(id, fresh(row.agent, known.get(id) ?? { id, label: 'Folder unavailable', status: 'unavailable' }));
      target = byFolder.get(id)!;
    }
    tools.add(row.tool);
    add(target, row);
    if (!target.tools.has(row.tool)) target.tools.set(row.tool, { ...ZERO });
    add(target.tools.get(row.tool)!, row);
  }
  const compare = (a: DisplayRow, b: DisplayRow) => {
    const { column } = sort;
    const order = column === 'name' ? a.label.localeCompare(b.label) : a[column] < b[column] ? -1 : a[column] > b[column] ? 1 : 0;
    return (sort.ascending ? order : -order) || byName(a, b);
  };
  const summary = { ...ZERO };
  const groups = [...totals.values()].sort(compare).map(main => {
    add(summary, main);
    return { main, children: [...(children.get(main.agent)?.values() ?? [])].sort(compare) };
  });
  return { summary, groups, tools: [...tools], hidden: period.folders_left_out, childCount: groups.reduce((sum, group) => sum + group.children.length, 0) };
}
export type UsageResults = ReturnType<typeof usageResults>;
export const toolCounts = (row: DisplayRow, tool: string) => row.tools.get(tool) ?? ZERO;

function csvField(value: string): string {
  // Prevent spreadsheet formulas, including prefixes after whitespace or control characters.
  const safe = /^[\s\u0000-\u001f]*[=+\-@]|^[\t\r\n]/u.test(value) ? "'" + value : value;
  return /[",\r\n]/u.test(safe) ? '"' + safe.replaceAll('"', '""') + '"' : safe;
}
export function usageCsv(snapshot: UsageSnapshot, dates: ReturnType<typeof coverage>, result: UsageResults, selected: FolderOption | undefined): string {
  const lines = ['From UTC,Through UTC,Scope,Agent,Folder,Tool,Calls,Failed,Counts may be incomplete'];
  for (const group of result.groups) {
    for (const row of [group.main, ...group.children]) {
      const folder = selected ?? row.folder;
      const flag = snapshot.incomplete !== null || (folder !== null && result.hidden > 0n) ? 'Yes' : 'No';
      for (const tool of result.tools) {
        const { calls, failed } = toolCounts(row, tool);
        lines.push([dates.from, dates.through, folder ? 'Folder' : 'Agent total', agentLabel(row.agent), folder?.label ?? '',
          toolLabel(tool), String(calls), String(failed), flag].map(csvField).join(','));
      }
    }
  }
  return lines.join('\r\n') + '\r\n';
}
