// SPDX-License-Identifier: Apache-2.0
// Usage (usage.document, N1): one index's recorded usage, read as the same
// document `airk usage report --format json` and `airk usage policy`
// print (the kernel's UsageView, crates/airk-kernel/src/usage.rs). The page
// explains the recording policy, summarizes calls by client, operation and day,
// shows recording health and labels every saving as an estimate. Nothing is
// computed that the document does not carry; a missing value reads "not
// available". Exports (Markdown/CSV) and settings documents are the same reads in
// other formats. Every read keeps its complete native result in a collapsed JSON
// block.
import { Fragment, h, type ComponentChildren, type JSX } from 'preact';
import { useEffect, useLayoutEffect, useRef, useState } from 'preact/hooks';
import { body, isDigest, OPS, type UsageRead } from './operations';
import { presentError } from '../../ui/src/errorCatalog';
import { createNameResolver } from '../../ui/src/nameResolver';
import { presentationComponents } from '../../ui/src/presentation';
import type { UsageTab } from '../../ui/src/usagePresentation';
import { AGENT_CATALOG } from '../../contracts-gen/i3.agent-catalog';
import { browserPath, managementBookmark } from './browserRoutes';
import { CatalogObservation, useCatalogCall } from './CatalogObservation';
import { ProjectSettingObservation, type SettingView } from './CatalogProjectSettings';
import { Panel, Text, type CallState } from './render';
import { currentSession } from './session';

// ---------------------------------------------------------------------------
// Readers over untyped native JSON.

type Obj = Record<string, unknown>;

function obj(value: unknown): Obj | undefined {
  return typeof value === 'object' && value !== null && !Array.isArray(value) ? (value as Obj) : undefined;
}

function str(value: unknown): string | undefined {
  return typeof value === 'string' ? value : undefined;
}

function num(value: unknown): number | undefined {
  if (typeof value === 'number' && Number.isFinite(value)) return value;
  if (typeof value === 'string' && /^-?\d+$/.test(value)) return Number(value);
  return undefined;
}

/** Wide totals are decimal strings (usage.rs wide_number!); format without precision loss. */
function count(value: unknown): string {
  if (typeof value === 'number' && Number.isFinite(value)) return value.toLocaleString();
  if (typeof value === 'string' && /^-?\d+$/.test(value)) return BigInt(value).toLocaleString();
  return 'not available';
}

function bytes(value: unknown): string {
  const n = num(value);
  if (n === undefined) return 'not available';
  const sign = n < 0 ? '-' : '';
  let size = Math.abs(n);
  const units = ['bytes', 'KiB', 'MiB', 'GiB', 'TiB'];
  let unit = 0;
  while (size >= 1024 && unit < units.length - 1) {
    size /= 1024;
    unit += 1;
  }
  return unit === 0 ? `${sign}${size.toLocaleString()} bytes` : `${sign}${size.toFixed(1)} ${units[unit]}`;
}

function localTime(ms: unknown): string {
  const n = num(ms);
  return n === undefined ? 'not available' : new Date(n).toLocaleString();
}

function utcBoundary(ms: unknown): string {
  const time = num(ms);
  return time === undefined ? 'not available' : new Date(time).toLocaleString(undefined, { timeZone: 'UTC' });
}

function utcDay(ms: unknown): string {
  const n = num(ms);
  return n === undefined ? '?' : new Date(n).toISOString().slice(0, 10);
}

function words(key: string): string {
  return key.replace(/_/g, ' ');
}

function okResult(state: CallState): Obj | undefined {
  return state.phase === 'done' && state.result.kind === 'ok' ? obj(state.result.envelope.result) : undefined;
}

/** The `document` of a UsageDocument result, or undefined. */
function documentOf(state: CallState): unknown {
  const r = okResult(state);
  return str(r?.status) === 'usage_document' ? r?.document : undefined;
}

// ---------------------------------------------------------------------------
// Failures and complete results.

function problemOf(state: CallState, action = 'the usage read') {
  if (state.phase !== 'done') return null;
  const result = state.result;
  if (result.kind === 'ok' && okResult(state)?.status !== 'usage_read_failed') return null;
  const error = result.kind === 'failed' ? result.envelope.error : undefined;
  return presentError({ ...error, retry_after_ms: error?.retry_after_ms ?? undefined }, { action, dispatch: 'read' });
}

function Problem({ state, action }: { state: CallState; action?: string }): JSX.Element | null {
  if (state.phase === 'pending') return <p role="status">Reading {action ?? 'usage'}…</p>;
  const problem = problemOf(state, action);
  return problem && <div class="au-problem" role="alert">
    <p>{problem.message}</p>
    {problem.retryAfterSeconds !== undefined
      ? <p>Wait at least {problem.retryAfterSeconds} {problem.retryAfterSeconds === 1 ? 'second' : 'seconds'} before trying again.</p>
      : <p>{problem.nextStep}</p>}
  </div>;
}

function Facts(props: { rows: [string, ComponentChildren][] }): JSX.Element {
  return (
    <dl class="summary">
      {props.rows.map(([label, value]) => (
        <Fragment key={label}>
          <dt>{label}</dt>
          <dd>{value}</dd>
        </Fragment>
      ))}
    </dl>
  );
}

// ---------------------------------------------------------------------------
// Index choice: every `indexes` page of the catalog, following continuations.

type Choice = { binding: string; label: string };

function choicesOf(page: Obj | undefined): Choice[] {
  const items = Array.isArray(page?.items) ? page.items : [];
  const entries = items.flatMap(entry => {
    const item = obj(entry);
    const value = obj(item?.value);
    const backing = obj(value?.backing);
    const binding = str(backing?.binding);
    if (item?.kind !== 'index' || value === undefined || binding === undefined || !isDigest(binding)) return [];
    return [{ kind: 'index' as const, id: binding, name: str(value.name), folder: str(backing?.root), retired: value.tombstone === true }];
  });
  const names = createNameResolver(entries);
  return entries.map(entry => {
    const name = names.resolve('index', entry.id);
    const disambiguation = name.folder && name.folder !== name.label ? ' · ' + name.folder : '';
    return { binding: entry.id, label: name.label + disambiguation + (entry.retired ? ' (retired)' : '') };
  });
}

type IndexList = {
  choices: Choice[];
  continuation: unknown;
  revision: number | null;
  namespace: string | null;
  loading: boolean;
  error: string | null;
};

function useIndexes() {
  const [state, read, input] = useCatalogCall();
  const [list, setList] = useState<IndexList>({
    choices: [], continuation: null, revision: null, namespace: null, loading: false, error: null,
  });
  const latest = useRef(0);
  const load = (more: boolean): void => {
    const session = currentSession();
    const ticket = ++latest.current;
    const after = more ? list.continuation : null;
    const revision = more ? list.revision : null;
    setList(current => ({ ...current, loading: true, error: null }));
    void (async () => {
      const result = await read(OPS.catalogPage, body.catalogPage('indexes', {}, after, revision));
      if (ticket !== latest.current || session !== currentSession()) return;
      const page = result.kind === 'ok' ? obj(obj(result.envelope.result)?.page) : undefined;
      const rev = num(page?.revision) ?? null;
      const namespace = str(page?.namespace) ?? null;
      if (!page || !Array.isArray(page.items) || rev === null || namespace === null) {
        setList(current => ({ ...current, loading: false, error: 'AIRK couldn’t read the index list.' }));
        return;
      }
      if (more && (revision !== rev || list.namespace !== namespace)) {
        setList(current => ({ ...current, loading: false, error: 'The index list changed. Check it again before continuing.' }));
        return;
      }
      setList(current => ({
        choices: more ? [...current.choices, ...choicesOf(page)] : choicesOf(page),
        continuation: page.continuation ?? null,
        revision: rev,
        namespace,
        loading: false,
        error: null,
      }));
    })();
  };
  return { list, load, state, input };
}

// ---------------------------------------------------------------------------
// Policy.

const MODE_TEXT: Record<string, string> = {
  disabled: 'Off. AIRK records nothing for this index.',
  aggregates_only:
    'On, daily totals only. AIRK counts calls, outcomes, timings and sizes per day; it never stores queries, paths, file contents or tokens.',
  diagnostic_events:
    'On, daily totals plus short-lived diagnostic events (still without queries, paths, contents or tokens).',
};

/** UsagePolicy (crates/airk-core/src/usage.rs UsagePolicy), wherever the document carries it. */
function policyIn(value: unknown, depth = 0): Obj | undefined {
  const o = obj(value);
  if (o === undefined || depth > 3) return undefined;
  if (typeof o.mode === 'string' && 'aggregate_retention_days' in o) return o;
  for (const key of ['policy', 'structuredContent', 'result', 'value']) {
    const found = policyIn(o[key], depth + 1);
    if (found !== undefined) return found;
  }
  return undefined;
}

function PolicyView({ policy: p }: { policy: Obj }): JSX.Element {
  const mode = str(p.mode) ?? '';
  return <>
    <p><strong>Recording</strong> <Text value={MODE_TEXT[mode] ?? 'Recording mode is unavailable.'} /></p>
    <Facts rows={[
      ['Daily totals kept for', `${count(p.aggregate_retention_days)} days`],
      ['Diagnostic events kept for', `${count(p.diagnostic_retention_hours)} hours`],
      ['Size limit for this index', bytes(p.max_collection_bytes)],
      ['Size limit for its data folder', bytes(p.max_data_root_bytes)],
    ]} />
    <p>Manage recording from a local terminal in the index’s source folder.</p>
    <a href={managementBookmark(browserPath({ space: 'service', area: 'manage', view: 'help' }), { guide: 'usage-report', library: 'installed' })}>Open Help for usage reporting</a>
  </>;
}

// ---------------------------------------------------------------------------
// Report (UsageView).

const STATUS_TEXT: Record<string, string> = {
  disabled: 'Recording is off for this index, so there is nothing new to report.',
  empty: 'Recording is on, but no calls were recorded in this window.',
  partial:
    'The report shows recorded calls. Totals can be higher if recording missed activity.',
};

const CLIENT_NAMES: Record<string, string> = {
  ...Object.fromEntries(AGENT_CATALOG.windows.flatMap(agent =>
    [agent.id, ...agent.aliases].map(id => [id, agent.display_name]))),
  unknown: 'Unknown client',
  native_scheduler: 'AIRK scheduler',
  cli: 'airk',
  vscode: 'VS Code',
  cline: 'Cline',
  kilo: 'Kilo',
  windsurf: 'Windsurf',
  copilot_cli: 'Copilot CLI',
  open_code: 'OpenCode',
  amazon_q: 'Amazon Q',
  explorer: 'Legacy VS Code client',
  workbench: 'AIRK Workbench',
};

const BASELINE_NAMES: Record<string, string> = {
  full_returned_sources: 'Versus reading every returned source in full',
  observed_alternative: 'Versus an observed alternative',
  user_supplied: 'Versus a user-supplied baseline',
};

function entries(value: unknown): [string, unknown][] {
  const o = obj(value);
  return o === undefined ? [] : Object.entries(o);
}

function ClientsTable(props: { clients: unknown; total: number }): JSX.Element {
  const rows = entries(props.clients).sort((a, b) => (num(b[1]) ?? 0) - (num(a[1]) ?? 0));
  if (rows.length === 0) return <p class="muted">No calls by any client in this window.</p>;
  return (
    <table class="au-table">
      <caption>Calls by client</caption>
      <thead>
        <tr>
          <th scope="col">Client</th>
          <th scope="col" class="num">
            Calls
          </th>
          <th scope="col" class="num">
            Share
          </th>
        </tr>
      </thead>
      <tbody>
        {rows.map(([key, value]) => {
          const n = num(value) ?? 0;
          return (
            <tr key={key}>
              <td>{CLIENT_NAMES[key] ?? words(key)}</td>
              <td class="num">{count(value)}</td>
              <td class="num">{props.total > 0 ? `${Math.round((n / props.total) * 100)}%` : '—'}</td>
            </tr>
          );
        })}
      </tbody>
    </table>
  );
}

function OperationsTable(props: { operations: unknown }): JSX.Element {
  const rows = entries(props.operations).sort((a, b) => (num(obj(b[1])?.calls) ?? 0) - (num(obj(a[1])?.calls) ?? 0));
  if (rows.length === 0) return <p class="muted">No operations recorded in this window.</p>;
  const measuredCount = (value: unknown) => num(value)?.toLocaleString() ?? '—';
  return (
    <div class="au-scroll">
      <table class="au-table">
        <caption>Calls by operation. A dash means the count or measurement was unavailable.</caption>
        <thead>
          <tr>
            <th scope="col">Operation</th>
            <th scope="col" class="num">
              Calls
            </th>
            <th scope="col" class="num">
              Succeeded
            </th>
            <th scope="col" class="num">
              Empty
            </th>
            <th scope="col" class="num">
              Failed
            </th>
            <th scope="col" class="num">
              Not ready
            </th>
            <th scope="col" class="num">
              Cancelled
            </th>
            <th scope="col" class="num">
              Over capacity
            </th>
            <th scope="col" class="num">
              Truncated
            </th>
            <th scope="col" class="num">
              Average time
            </th>
            <th scope="col" class="num">
              Returned
            </th>
          </tr>
        </thead>
        <tbody>
          {rows.map(([key, value]) => {
            const o = obj(value) ?? {};
            const calls = num(o.calls) ?? 0;
            const elapsed = num(o.total_elapsed_us);
            const average = calls > 0 && elapsed !== undefined ? elapsed / calls / 1000 : undefined;
            const measured = num(o.measured_responses) ?? 0;
            return (
              <tr key={key}>
                <td>{words(key)}</td>
                <td class="num">{measuredCount(o.calls)}</td>
                <td class="num">{measuredCount(o.successful)}</td>
                <td class="num">{measuredCount(o.empty)}</td>
                <td class={num(o.failed) ? 'num au-bad-text' : 'num'}>{measuredCount(o.failed)}</td>
                <td class="num">{measuredCount(o.not_ready)}</td>
                <td class="num">{measuredCount(o.cancelled)}</td>
                <td class={num(o.capacity_limited) ? 'num au-warn-text' : 'num'}>{measuredCount(o.capacity_limited)}</td>
                <td class={num(o.truncated) ? 'num au-warn-text' : 'num'}>{measuredCount(o.truncated)}</td>
                <td class="num">{average === undefined ? '—' : `${average.toFixed(average < 10 ? 1 : 0)} ms`}</td>
                <td class="num" title={`${count(o.measured_responses)} measured responses`}>
                  {measured > 0 ? bytes(o.returned_utf8_bytes) : '—'}
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
  );
}

function failedIn(report: Obj): number {
  let failed = 0;
  for (const [, value] of entries(report.operations)) failed += num(obj(value)?.failed) ?? 0;
  return failed;
}

function HistoryChart(props: { history: unknown }): JSX.Element {
  const days = (Array.isArray(props.history) ? props.history : [])
    .map((entry) => obj(entry))
    .filter((entry): entry is Obj => entry !== undefined)
    .sort((a, b) => (num(a.start_unix_ms) ?? 0) - (num(b.start_unix_ms) ?? 0));
  if (days.length === 0) return <p class="muted">No daily breakdown is available for this period.</p>;
  const max = Math.max(1, ...days.map((day) => num(day.calls) ?? 0));
  return (
    <div class="au-scroll">
      <table class="au-table au-history">
        <caption>Calls per day (UTC days)</caption>
        <thead>
          <tr>
            <th scope="col">Day (UTC)</th>
            <th scope="col" class="num">
              Calls
            </th>
            <th scope="col" class="num">
              Failed
            </th>
            <th scope="col" class="au-bar-col">
              <span class="au-sr">Bar</span>
            </th>
          </tr>
        </thead>
        <tbody>
          {days.map((day) => {
            const calls = num(day.calls) ?? 0;
            const failed = failedIn(day);
            return (
              <tr key={String(day.start_unix_ms)}>
                <td>{utcDay(day.start_unix_ms)}</td>
                <td class="num">{count(day.calls)}</td>
                <td class={failed > 0 ? 'num au-bad-text' : 'num'}>{failed.toLocaleString()}</td>
                <td class="au-bar-col" aria-hidden="true">
                  <span class="au-bar">
                    <span class="au-bar-fill" style={{ width: `${(calls / max) * 100}%` }} />
                    {failed > 0 ? (
                      <span class="au-bar-failed" style={{ width: `${(failed / max) * 100}%` }} />
                    ) : null}
                  </span>
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
  );
}

function Estimates(props: { report: Obj }): JSX.Element {
  const r = props.report;
  const comparisons = entries(r.comparisons);
  const savings = r.estimated_bill_savings;
  if (!comparisons.length && !r.calls) return <p>No comparisons are available for this window.</p>;
  return (
    <>
      <p class="muted">
        These are estimates of how much context AIRK's answers saved compared with a baseline. They count bytes
        and convert them to tokens with a fixed bytes-per-token assumption; they are not provider token counts or
        billed amounts.
      </p>
      {comparisons.length === 0 ? (
        <p>No comparisons are available for this window.</p>
      ) : (
        <div class="au-scroll">
          <table class="au-table">
            <caption>Context comparisons</caption>
            <thead>
              <tr>
                <th scope="col">Baseline</th>
                <th scope="col" class="num">
                  Compared calls
                </th>
                <th scope="col" class="num">
                  Baseline size
                </th>
                <th scope="col" class="num">
                  Returned size
                </th>
                <th scope="col" class="num">
                  Estimated tokens saved
                </th>
                <th scope="col" class="num">
                  Range
                </th>
              </tr>
            </thead>
            <tbody>
              {comparisons.map(([key, value]) => {
                const o = obj(value) ?? {};
                const t = obj(o.token_estimate) ?? {};
                return (
                  <tr key={key}>
                    <td>{BASELINE_NAMES[key] ?? words(key)}</td>
                    <td class="num">{count(o.compared_calls)}</td>
                    <td class="num">{bytes(o.baseline_utf8_bytes)}</td>
                    <td class="num">{bytes(o.returned_utf8_bytes)}</td>
                    <td class="num">{count(t.nominal_reduction)}</td>
                    <td class="num">
                      {count(t.assumption_low)} to {count(t.assumption_high)}
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      )}
      <Facts
        rows={[
          [
            'Bytes per token assumed',
            (() => {
              const h = obj(r.heuristic);
              return h === undefined
                ? 'not available'
                : `${count(h.nominal_bytes_per_token)} (range ${count(h.minimum_bytes_per_token)}–${count(h.maximum_bytes_per_token)})`;
            })(),
          ],
          ['Calls that returned source evidence', count(r.eligible_evidence_calls)],
          ['Calls without a baseline', count(r.missing_baseline_calls)],
          ['Calls with a mismatched baseline', count(r.mismatched_baseline_calls)],
          ['Calls excluded from estimates', count(r.excluded_from_estimation_calls)],
          ['Provider token usage observed', r.provider_token_usage_observed === true ? 'Yes' : r.provider_token_usage_observed === false ? 'Unavailable' : 'Unknown'],
          [
            'Estimated bill savings',
            typeof savings === 'string' ? (
              <Text value={savings} />
            ) : (
              'Not available. AIRK does not see provider bills.'
            ),
          ],
        ]}
      />
      {entries(r.baseline_unavailable).length > 0 ? (
        <p class="muted">
          Baseline unavailable:{' '}
          {entries(r.baseline_unavailable)
            .map(([key, value]) => `${words(key)} ${count(value)}`)
            .join(', ')}
          .
        </p>
      ) : null}
    </>
  );
}

function Health(props: { view: Obj; report: Obj }): JSX.Element {
  const h = obj(props.view.health) ?? {};
  const dropped = h.dropped_observations;
  const feedback = [
    [num(h.useful_feedback), 'useful'],
    [num(h.partly_useful_feedback), 'partly useful'],
    [num(h.not_useful_feedback), 'not useful'],
  ] as const;
  const feedbackCounts = feedback.flatMap(([value, label]) => value === undefined ? [] : [`${value.toLocaleString()} ${label}`]);
  return (
    <Facts
      rows={[
        ['Days on record', count(h.retained_days)],
        ['Oldest recorded day', localTime(h.earliest_retained_unix_ms)],
        ['Newest recorded day', localTime(h.latest_retained_unix_ms)],
        ['History complete', h.complete_history === true ? 'yes' : h.complete_history === false ? 'no' : 'not available'],
        ['Usage database size', bytes(h.database_bytes)],
        [
          'Lost observations',
          dropped === null || dropped === undefined
            ? 'Unknown'
            : count(dropped),
        ],
        ['Lost in this service process', count(props.view.process_dropped_observations)],
        ['Duplicate observations ignored', count(h.duplicate_observations)],
        ['Duplicate supplemental observations', count(h.supplemental_duplicate_observations)],
        ['Calls outside scope or window', count(props.report.outside_scope_or_window)],
        [
          'Feedback',
          feedbackCounts.length ? feedbackCounts.join(', ') : 'Feedback counts unavailable',
        ],
      ]}
    />
  );
}

const supplementalSources: Record<string, string> = {
  client_reported: 'Client report',
  user_supplied: 'User supplied',
  local_tokenizer: 'Local tokenizer',
};

const supplementalContent: Record<string, string> = {
  code: 'Code',
  structured_text: 'Structured text',
  markdown: 'Markdown',
  pdf: 'PDF',
  docx: 'Word document',
  xlsx: 'Excel workbook',
  pptx: 'PowerPoint slides',
  svg: 'SVG image',
  plain_text: 'Plain text',
  mixed: 'Mixed content',
};

function supplementalMeasurements(summary: Obj, baseline: string): string[] {
  const amount = num(summary.measurements);
  const lines = [amount === undefined ? 'Not reported' : `${count(amount)} ${amount === 1 ? 'measurement' : 'measurements'}`];
  if ((num(summary.context_pairs) ?? 0) > 0) {
    lines.push(baseline);
    lines.push(`Returned context: ${count(summary.returned_utf8_bytes)} bytes · Baseline: ${count(summary.baseline_utf8_bytes)} bytes`);
  }
  if ((num(summary.tokenizer_pairs) ?? 0) > 0) {
    lines.push(`Returned context: ${count(summary.returned_tokens)} tokens · Baseline: ${count(summary.baseline_tokens)} tokens`);
  }
  for (const [key, label] of [['sessions', 'Supplied sessions'], ['paired_with_airk', 'Paired sessions with AIRK'], ['paired_without_airk', 'Paired sessions without AIRK']]) {
    const record = obj(summary[key]);
    const sessions = num(record?.sessions) ?? 0;
    if (!record || !sessions) continue;
    lines.push(`${label}: ${count(sessions)} · Client requests: ${count(record.requests)}`);
    for (const [field, title] of [['input', 'Input tokens'], ['output', 'Output tokens']]) {
      const measured = num(record[`${field}_measured_sessions`]) ?? 0;
      lines.push(`${title}: ${measured ? count(record[`${field}_tokens`]) : 'Not reported'}${measured && measured < sessions ? ` (${count(measured)} of ${count(sessions)} sessions)` : ''}`);
    }
  }
  const quality = summary.paired_quality;
  if (Array.isArray(quality)) {
    const outcomes = ['passed both', 'passed only with AIRK', 'passed only without AIRK', 'failed both', 'outcome unknown'];
    const observed = outcomes.flatMap((label, index) => (num(quality[index]) ?? 0) > 0
      ? [`${count(quality[index])} ${label}`] : []);
    if (observed.length) lines.push('Paired outcomes: ' + observed.join(' · '));
  }
  return lines;
}

function AdditionalMeasurements({ supplemental }: { supplemental: unknown }): JSX.Element | null {
  if (!Array.isArray(supplemental)) return null;
  const rows = supplemental.flatMap(value => {
    const bucket = obj(value);
    const time = (num(bucket?.day) ?? NaN) * 86_400_000;
    const day = Number.isSafeInteger(time) && Math.abs(time) <= 8.64e15 ? utcDay(time) : 'Not reported';
    return Array.isArray(bucket?.summaries) ? bucket.summaries.flatMap(value => {
      const summary = obj(value);
      if (!summary) return [];
      const group = obj(summary.stratum);
      return [{
        day, client: CLIENT_NAMES[str(group?.client) ?? ''] ?? 'Not reported',
        content: supplementalContent[str(group?.content_kind) ?? ''] ?? 'Not reported',
        source: supplementalSources[str(group?.provenance) ?? ''] ?? 'Not reported',
        measurements: supplementalMeasurements(summary, BASELINE_NAMES[str(group?.baseline_kind) ?? ''] ?? 'Baseline description unavailable'),
      }];
    }) : [];
  });
  if (!rows.length) return null;
  const ui = presentationComponents<JSX.Element>(h);
  return <section>
    <h3>Additional usage measurements</h3>
    <p>{count(rows.length)} {rows.length === 1 ? 'measurement group' : 'measurement groups'}. These measurements are reported separately from recorded AIRK calls.</p>
    {ui.CompactTable({
      label: 'Additional usage measurements',
      rows: rows.map((row, index) => ({ ...row, index })),
      key: row => String(row.index),
      columns: [
        { label: 'Day (UTC)', cell: row => row.day },
        { label: 'Client', cell: row => row.client },
        { label: 'Content', cell: row => row.content },
        { label: 'Source', cell: row => row.source },
        { label: 'Measurements', cell: row => <div>{row.measurements.map((line, index) => <div key={index}>{line}</div>)}</div> },
      ],
    })}
  </section>;
}

function ReportView({ view, days, tab }: { view: Obj; days: number; tab: UsageTab }): JSX.Element {
  const report = obj(view.report);
  if (!report) return <p role="alert">AIRK couldn’t read the report summary. The original reply is in Details.</p>;
  const history = obj(view.health);
  const coverage = history?.complete_history === true ? 'Complete for the selected period'
    : history?.complete_history === false ? 'Some days or calls are missing' : 'Coverage unavailable';
  const status = STATUS_TEXT[str(view.status) ?? ''];
  const clientNames = entries(report.clients).map(([name]) => CLIENT_NAMES[name] ?? 'Unknown client');
  return <>
    <Facts rows={[
      ['Period', days === 1 ? 'Today (UTC)' : `Last ${days} UTC days`],
      ['Window starts (UTC)', utcBoundary(report.start_unix_ms)],
      ['Window ends before (UTC)', utcBoundary(report.end_unix_ms_exclusive)],
      ['Recording coverage', coverage],
      ['Calls outside the selected folder or window', count(report.outside_scope_or_window)],
    ]} />
    {status && <p role="status">{status}</p>}
    {tab === 'summary' && <div class="au-grid">
      <section>
        <h3>Measured activity</h3>
        <Facts rows={[
          ['Recorded calls', count(report.calls)],
          ['Recorded failed calls', obj(report.operations) ? failedIn(report).toLocaleString() : 'not available'],
          ['Clients observed', obj(report.clients)
            ? [count(clientNames.length), ...clientNames].join(' · ') : 'not available'],
          ['Calls retained since recording began', count(obj(view.lifetime)?.calls)],
        ]} />
      </section>
      <section>
        <h3>Estimated context savings</h3>
        <Estimates report={report} />
      </section>
    </div>}
    {tab === 'breakdown' && <>
      <div class="au-grid">
        <ClientsTable clients={report.clients} total={num(report.calls) ?? 0} />
        <HistoryChart history={view.history} />
      </div>
      <OperationsTable operations={report.operations} />
    </>}
    {tab === 'recording' && <Health view={view} report={report} />}
    <AdditionalMeasurements supplemental={view.supplemental} />
  </>;
}

const DAYS = [1, 7, 14, 30] as const;
const SETTING_NAMES = {
  roots: 'Source folders',
  extraction_policy: 'File extraction',
  vector_selection: 'Files selected for semantic search',
  vector_status: 'Semantic search status',
  scan_limits: 'File scan limits',
  quota_policy: 'Storage limits',
  quota_status: 'Storage usage',
} as const;
type ExportFormat = 'markdown' | 'csv';
const FORMATS: Record<ExportFormat, string> = { markdown: 'Markdown', csv: 'CSV' };

function ReportExport({ text, format }: { text: string; format: ExportFormat }): JSX.Element {
  const [copyResult, setCopyResult] = useState<{ text: string; state: 'copying' | 'copied' | 'failed' }>();
  const latest = useRef(0);
  const fallback = useRef<HTMLTextAreaElement>(null);
  const state = copyResult?.text === text ? copyResult.state : undefined;
  useLayoutEffect(() => {
    if (state === 'failed') {
      fallback.current?.focus();
      fallback.current?.select();
    }
  }, [state, text]);
  const copy = async () => {
    const attempt = ++latest.current;
    setCopyResult({ text, state: 'copying' });
    try {
      await navigator.clipboard.writeText(text);
      if (latest.current === attempt) setCopyResult({ text, state: 'copied' });
    } catch {
      if (latest.current === attempt) setCopyResult({ text, state: 'failed' });
    }
  };
  const save = () => {
    const url = URL.createObjectURL(new Blob([text], { type: format === 'csv' ? 'text/csv' : 'text/markdown' }));
    const anchor = document.createElement('a');
    anchor.href = url;
    anchor.download = format === 'csv' ? 'airk-usage.csv' : 'airk-usage.md';
    anchor.rel = 'noopener noreferrer';
    anchor.click();
    setTimeout(() => URL.revokeObjectURL(url), 0);
  };
  return <>
    <button type="button" class="secondary" disabled={state === 'copying'} onClick={() => void copy()}>Copy {FORMATS[format]}</button>
    <button type="button" class="secondary" onClick={save}>Download {FORMATS[format]}</button>
    {state === 'copied' && <p role="status">Copied</p>}
    {state === 'failed' && <>
      <p role="alert">Could not copy the report. Use your copy shortcut on the selected text or download it.</p>
      <textarea ref={fallback} aria-label="Report text" readOnly value={text} />
    </>}
  </>;
}

export function Usage(): JSX.Element {
  const [tab, setTab] = useState<UsageTab>('summary');
  const indexes = useIndexes();
  const [report, runReport, reportInput] = useCatalogCall();
  const [policy, runPolicy, policyInput] = useCatalogCall();
  const [exportReply, runExport, exportInput] = useCatalogCall();
  const [exportRequested, setExportRequested] = useState(false);
  const exported: CallState = exportRequested ? exportReply : { phase: 'idle' };
  const [binding, setBinding] = useState('');
  const [days, setDays] = useState(7);
  const [format, setFormat] = useState<ExportFormat>('markdown');
  const [view, setView] = useState<SettingView>('roots');
  const [loaded, setLoaded] = useState<{ binding: string; label: string; days: number }>();
  const prior = useRef<{ value: Obj; state: CallState; request: unknown; label: string; days: number }>();
  useEffect(() => indexes.load(false), []);
  const chosen = indexes.list.choices.find(choice => choice.binding === binding);
  const read = (what: UsageRead) => body.usageDocument(binding, what);
  const busy = report.phase === 'pending' || policy.phase === 'pending';
  const load = () => {
    if (!chosen || busy) return;
    setLoaded({ binding, label: chosen.label, days });
    void runReport(OPS.usageDocument, read({ report: { days, format: 'json' } }));
    void runPolicy(OPS.usageDocument, read('policy'));
  };
  const reportValue = obj(documentOf(report));
  if (reportValue && loaded && report.phase === 'done') {
    prior.current = { value: reportValue, state: report, request: reportInput, label: loaded.label, days: loaded.days };
  }
  const shown = prior.current;
  const policyValue = policyIn(documentOf(policy)) ?? policyIn(reportValue);
  const exportText = str(documentOf(exported));
  const historical = shown?.state !== report;

  return <div class="admin-usage">
    <Panel title="Usage report">
      <p>AIRK records counts, timings and response sizes for the selected index.</p>
      <div class="row">
        <label class="field">Index and source folder
          <select value={binding} onChange={event => {
            setExportRequested(false);
            setBinding(event.currentTarget.value);
          }}>
            <option value="">Choose an index</option>
            {binding && !chosen && <option value={binding}>Selected index unavailable</option>}
            {indexes.list.choices.map(choice => <option value={choice.binding} key={choice.binding}>{choice.label}</option>)}
          </select>
        </label>
        <label class="field narrow">Date range
          <select value={String(days)} onChange={event => {
            setExportRequested(false);
            setDays(Number(event.currentTarget.value));
          }}>
            {DAYS.map(day => <option key={day} value={day}>{day === 1 ? 'Today (UTC)' : `Last ${day} days`}</option>)}
          </select>
        </label>
        <button type="button" disabled={!chosen || busy || indexes.list.loading} onClick={load}>Show usage</button>
        {indexes.list.continuation != null &&
          <button type="button" class="secondary" disabled={indexes.list.loading} onClick={() => indexes.load(true)}>Load more indexes</button>}
      </div>
      {indexes.list.loading && <p role="status">Checking available indexes…</p>}
      {indexes.list.error && <p role="alert">{indexes.list.error}
        {' '}<button type="button" class="link" onClick={() => indexes.load(false)}>Check again</button>
      </p>}
      {indexes.state.phase === 'done' && !indexes.list.error && !indexes.list.choices.length &&
        <p>Add an index to see its usage.</p>}
      <CatalogObservation state={indexes.state} input={indexes.input} label="Usage index list" />
    </Panel>

    <div class="actions admin-page-tabs" aria-label="Usage views">
      {([['summary', 'Summary'], ['breakdown', 'Breakdown'], ['recording', 'Recording']] as const).map(([id, label]) =>
        <button key={id} type="button" aria-pressed={tab === id} onClick={() => setTab(id)}>{label}</button>)}
    </div>
    {report.phase === 'idle' && indexes.list.choices.length > 0 && <p>Choose an index and date range to see its usage.</p>}
    {report.phase !== 'idle' && <Panel title={shown ? `Usage for ${shown.label}` : 'Report results'}>
      {loaded && (loaded.binding !== binding || loaded.days !== days) && <p>Choose Show usage to read the current selection.</p>}
      <Problem state={report} action="usage report" />
      {shown && <>
        {historical && shown.state.phase === 'done' &&
          <p>Showing the previous report, read {new Date(shown.state.at).toLocaleString()}.</p>}
        <ReportView view={shown.value} days={shown.days} tab={tab} />
        {historical && <CatalogObservation state={shown.state} input={shown.request} label="Previous usage report" />}
      </>}
      <CatalogObservation state={report} input={reportInput} label="Usage report" />
      {tab === 'recording' && <>
        {policyValue ? <PolicyView policy={policyValue} /> : null}
        <Problem state={policy} action="recording policy" />
        <CatalogObservation state={policy} input={policyInput} label="Recording policy" />
      </>}
    </Panel>}

    {chosen && <details class="panel">
      <summary>Exports and index settings</summary>
      <div class="row">
        <label class="field">Report format
          <select value={format} onChange={event => {
            setExportRequested(false);
            setFormat(event.currentTarget.value === 'csv' ? 'csv' : 'markdown');
          }}>
            <option value="markdown">Markdown</option><option value="csv">CSV</option>
          </select>
        </label>
        <button type="button" class="secondary" disabled={exported.phase === 'pending'} onClick={() => {
          setExportRequested(true);
          void runExport(OPS.usageDocument, read({ report: { days, format } }));
        }}>Prepare export</button>
      </div>
      <Problem state={exported} action="report export" />
      {exportText !== undefined && <div class="actions">
        <p role="status">{FORMATS[format]} report ready to export.</p>
        <ReportExport text={exportText} format={format} />
      </div>}
      <CatalogObservation state={exported} input={exportInput} label="Report export" />
      <div class="row">
        <label class="field">Index settings
          <select value={view} onChange={event => setView(event.currentTarget.value as SettingView)}>
            {Object.entries(SETTING_NAMES).map(([id, label]) => <option key={id} value={id}>{label}</option>)}
          </select>
        </label>
      </div>
      <ProjectSettingObservation key={binding + ':' + view} project={binding} name={chosen.label} view={view} label="Read settings" />
    </details>}
  </div>;
}
