// SPDX-License-Identifier: Apache-2.0
import type { TrailEvent, TrailQueryOutcome, TrailStatus } from '../../../contracts-gen/workbench_reads';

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
