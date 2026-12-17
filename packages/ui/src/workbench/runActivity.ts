// SPDX-License-Identifier: Apache-2.0
import type { Observation, TrailPage, TrailQueryOutcome, TrailStatus } from '../../../contracts-gen/workbench_reads';
import { presentationComponents } from '../presentation';
import { snapshotNotice } from './disposition';

const messages: Record<TrailStatus, string> = {
  found: 'Recorded activity',
  empty: 'No activity was saved for this period.',
  recording_off: 'Activity recording is off.',
  unsupported_client: 'This client cannot record its activity.',
  not_indexed: 'This index is unavailable.',
  no_session: 'No admitted Workbench session was found.',
};

export function trailReadStatus(result: TrailQueryOutcome): string {
  if ('status' in result) return messages[result.status];
  if (result.reason === 'cursor_expired') return 'This activity page expired. Reopen the session to start again.';
  if (result.reason === 'byte_limit') return 'A recorded event exceeds the display limit.';
  return 'Could not read activity for this session in the selected folder.';
}

const eventTitles: Record<Observation['kind'], string> = {
  command_launch: 'Command started', command_exit: 'Command finished', agent_statement: 'Agent statement',
  output_assertion: 'Output checked', file_action: 'File action observed', test_receipt: 'Test results',
  case_witness: 'Test case observed', mcp_read: 'Indexed evidence read', agent_decision: 'Agent decision',
  gap: 'Recording gap', workspace_change: 'File changed', workspace_change_coverage: 'Workspace changes checked',
};
const runners = { cargo: 'Cargo', dotnet_test: '.NET tests', pytest: 'pytest', unknown: 'Test runner unavailable' };
const localTime = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'medium' });

function eventOutcome(event: Observation): string | undefined {
  switch (event.kind) {
    case 'command_exit': {
      const termination = event.termination;
      if (termination.kind === 'exit') return termination.code === 0 ? 'Exited successfully' : 'Exited with status ' + termination.code;
      if (termination.kind === 'signal') return 'Stopped by a signal';
      if (termination.kind === 'cancellation') return 'Interrupted';
      if (termination.kind === 'timeout') return 'Timed out';
      return;
    }
    case 'output_assertion':
      return event.outcome === 'passed' ? 'Output check passed' : 'Output check failed';
    case 'file_action':
      return { read: 'File read', edit: 'File edited', search: 'File searched' }[event.action];
    case 'test_receipt': {
      const { counts, failing_names, completion } = event;
      const completionText: Record<typeof completion, string | undefined> = {
        finished_tests: undefined, build_failed: 'Build failed', build_only: 'Build only',
        discovery_only: 'Test discovery only', interrupted: 'Interrupted', unknown: 'Test completion unconfirmed',
      };
      return [
        completionText[completion],
        counts ? counts.passed + ' passed, ' + counts.failed + ' failed, ' + counts.ignored + ' ignored'
          : 'Test counts unavailable',
        failing_names.join(', '),
      ].filter(Boolean).join(' · ');
    }
    case 'case_witness': {
      const failed = event.assertions.filter(assertion => assertion.outcome === 'failed').length;
      const checks = event.assertions.length ? (event.assertions.length - failed) + ' passed, ' + failed + ' failed'
        : 'No output checks recorded';
      return (event.exit_code === 0 ? 'Exited successfully' : 'Exited with status ' + event.exit_code) + ' · ' + checks;
    }
    case 'mcp_read':
      return event.outcome?.kind === 'completed' ? 'Read completed'
        : event.outcome?.kind === 'refused' ? 'Read declined' : undefined;
    case 'agent_decision':
      if (event.decision.stage === 'resolved') {
        if (event.decision.outcome === 'expired') return 'Permission request expired';
        if (event.decision.outcome === 'unresolved') return 'Permission request unresolved';
        if (event.decision.answer === 'allow') return 'Permission granted';
        if (event.decision.answer === 'deny') return 'Permission denied';
      }
      return;
    case 'workspace_change':
      return { added: 'Added', modified: 'Modified', removed: 'Removed' }[event.change];
    case 'workspace_change_coverage':
      return event.complete ? 'Changes checked' : 'Changes partially checked';
    case 'agent_statement':
    case 'command_launch':
    case 'gap':
      return;
  }
}

function displaySubject(value: string | null | undefined): string | undefined {
  const plain = value?.replace(/\b(?:airk-r1:[0-9a-f:]+|(?:idx|prj|src|grt|dny)_[0-9a-f]+|[0-9a-f]{32,})\b/gi, '[identifier]')
    .replace(/\s+/g, ' ').trim();
  return plain && plain.length > 180 ? plain.slice(0, 179) + '…' : plain || undefined;
}

function eventSubject(event: Observation, command: (execution: string) => string | null | undefined): string | null {
  switch (event.kind) {
    case 'command_launch': return displaySubject(event.command_text) ?? 'Command text unavailable';
    case 'command_exit': return displaySubject(command(event.execution_id)) ?? 'Command text unavailable';
    case 'agent_statement': return displaySubject(event.statement_text) ?? 'Statement text unavailable';
    case 'output_assertion': return displaySubject(event.output?.source_relative_path) ?? null;
    case 'file_action': return displaySubject(event.source.source_relative_path) ?? null;
    case 'test_receipt': return runners[event.runner] ?? runners.unknown;
    case 'case_witness': return displaySubject(event.fixture.source_relative_path) ?? null;
    case 'mcp_read': return displaySubject(event.citations?.map(source => source.source_relative_path).join(', ')) ?? null;
    case 'workspace_change': return displaySubject(event.path) ?? null;
    default: return null;
  }
}

function eventRows(page: TrailPage) {
  const commands = new Map(page.events.flatMap(({ row: { event } }) => event.kind === 'command_launch'
    ? [[event.execution_id, event.command_text] as const] : []));
  return page.events.map(({ row, snapshot_status }) => {
    const at = Number.isSafeInteger(row.observed_at_ms) && Math.abs(row.observed_at_ms) <= 8.64e15
      ? new Date(row.observed_at_ms) : undefined;
    const outcome = eventOutcome(row.event);
    return {
      id: row.id, at, time: at ? localTime.format(at) : 'Time unavailable',
      event: (Number.isSafeInteger(row.sequence) ? row.sequence + ' · ' : '') + eventTitles[row.event.kind],
      subject: eventSubject(row.event, execution => commands.get(execution)),
      outcome: outcome ? (row.status === 'asserted' ? 'Reported: ' : '') + outcome : 'Outcome not recorded.',
      notice: snapshotNotice(snapshot_status),
    };
  });
}

const eventHeaders = ['Time (local)', 'Event', 'Subject', 'Outcome'] as const;

/** Copy exactly the disclosed event cells that are on screen, never the retained raw trail. */
export function shownTrailText(pages: readonly TrailPage[]) {
  const rows = pages.flatMap(eventRows);
  const lines = rows.map(row => [row.time, row.event, row.subject ?? '', [row.outcome, row.notice].filter(Boolean).join(' ')]
    .map(value => value.replace(/[\t\r\n]+/g, ' ')).join('\t'));
  return { count: rows.length, text: [eventHeaders.join('\t'), ...lines].join('\n') + '\n' };
}

export function renderTrailPage<N>(h: Parameters<typeof presentationComponents<N>>[0], page: TrailPage, options: {
  pending: boolean; onMore(cursor: string): void;
}): N {
  const ui = presentationComponents(h);
  const cursor = page.next_cursor;
  const events = eventRows(page);
  const unavailable = page.unavailable?.length ?? 0;
  return h('div', null,
    page.status === 'found' ? h('p', null, events.length
      ? events.length + (events.length === 1 ? ' recorded event in this view.' : ' recorded events in this view.')
      : 'No recorded events in this view.') : null,
    page.write_folder_outside_project ? h('p', null, 'The agent worked outside the indexed project.') : null,
    unavailable ? h('p', null, (unavailable === 1 ? 'One activity is' : unavailable + ' activities are') + ' unavailable in the selected folders.') : null,
    page.gaps.length ? h('p', null, 'Some activity could not be recorded. See Details for the affected events.') : null,
    events.length ? ui.CompactTable({
      label: 'Activity events', rows: events, key: row => row.id,
      columns: [
        { label: eventHeaders[0], cell: row => row.at ? h('time', { dateTime: row.at.toISOString() }, row.time) : row.time },
        { label: eventHeaders[1], cell: row => row.event },
        { label: eventHeaders[2], cell: row => row.subject },
        { label: eventHeaders[3], cell: row => row.notice
          ? h('span', null, row.outcome + ' ', h('span', { class: 'wk-badge wk-pending' }, row.notice)) : row.outcome },
      ],
    }) : null,
    cursor ? h('button', { type: 'button', disabled: options.pending, onClick: () => options.onMore(cursor) }, 'Load more activity') : null);
}
