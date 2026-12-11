// SPDX-License-Identifier: Apache-2.0
import type { Observation, TrailEvent, TrailPage, TrailQueryOutcome, TrailStatus } from '../../../contracts-gen/workbench_reads';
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

export function trailEventLabel(row: TrailEvent): string {
  const eventTitles: Record<TrailEvent['event']['kind'], string> = {
    command_launch: 'Command started', command_exit: 'Command finished', agent_statement: 'Agent reported',
    output_assertion: 'Output checked', file_action: 'File action observed', test_receipt: 'Test results',
    case_witness: 'Test case observed', mcp_read: 'Indexed evidence read', agent_decision: 'Agent decision',
    gap: 'Recording gap', workspace_change: 'File changed', workspace_change_coverage: 'Workspace changes checked',
  };
  const label = [String(row.sequence), eventTitles[row.event.kind]];
  if (row.event.kind === 'test_receipt') {
    const { counts, failing_names } = row.event;
    if (!counts) label.push('Test counts unavailable');
    if (counts) label.push(counts.passed + ' passed, ' + counts.failed + ' failed, ' + counts.ignored + ' ignored');
    if (failing_names.length) label.push(failing_names.join(', '));
  }
  return label.join(' · ');
}

const eventTitles: Record<Observation['kind'], string> = {
  command_launch: 'Command started', command_exit: 'Command finished', agent_statement: 'Agent statement',
  output_assertion: 'Output checked', file_action: 'File action observed', test_receipt: 'Test results',
  case_witness: 'Test case observed', mcp_read: 'Indexed evidence read', agent_decision: 'Agent decision',
  gap: 'Recording gap', workspace_change: 'File changed', workspace_change_coverage: 'Workspace changes checked',
};
const localTime = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'medium' });

function eventOutcome(event: Observation): string | undefined {
  switch (event.kind) {
    case 'command_exit': {
      const termination = event.termination;
      if (termination.kind === 'exit') return termination.code === 0 ? 'Exited successfully' : 'Exited with status ' + termination.code;
      if (termination.kind === 'signal') return 'Stopped by a signal';
      if (termination.kind === 'cancellation') return 'Cancelled';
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

export function renderTrailPage<N>(h: Parameters<typeof presentationComponents<N>>[0], page: TrailPage, options: {
  pending: boolean; onMore(cursor: string): void;
}): N {
  const ui = presentationComponents(h);
  const cursor = page.next_cursor;
  const events = page.events;
  const unavailable = page.unavailable?.length ?? 0;
  return h('div', null,
    page.status === 'found' ? h('p', null, events.length
      ? events.length + (events.length === 1 ? ' recorded event in this view.' : ' recorded events in this view.')
      : 'No recorded events in this view.') : null,
    page.write_folder_outside_project ? h('p', null, 'The agent worked outside the indexed project.') : null,
    unavailable ? h('p', null, (unavailable === 1 ? 'One activity is' : unavailable + ' activities are') + ' unavailable in the selected folders.') : null,
    page.gaps.length ? h('p', null, 'Some activity could not be recorded. See Technical details for the affected events.') : null,
    events.length ? ui.CompactTable({
      label: 'Activity events', rows: events, key: ({ row }) => row.id,
      columns: [
        { label: 'Time (local)', cell: ({ row }) => Number.isSafeInteger(row.observed_at_ms) && Math.abs(row.observed_at_ms) <= 8.64e15
          ? h('time', { dateTime: new Date(row.observed_at_ms).toISOString() }, localTime.format(row.observed_at_ms)) : 'Time unavailable' },
        { label: 'Event', cell: ({ row }) => eventTitles[row.event.kind] },
        { label: 'Outcome', cell: ({ row, snapshot_status }) => {
          const outcome = eventOutcome(row.event);
          const text = outcome ? (row.status === 'asserted' ? 'Reported: ' : '') + outcome : 'Outcome not recorded.';
          const notice = snapshotNotice(snapshot_status);
          return notice ? h('span', null, text + ' ', h('span', { class: 'wk-badge wk-pending' }, notice)) : text;
        } },
      ],
    }) : null,
    cursor ? h('button', { type: 'button', disabled: options.pending, onClick: () => options.onMore(cursor) }, 'Load more activity') : null);
}
