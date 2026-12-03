// SPDX-License-Identifier: Apache-2.0
import type { TrailEvent, TrailQueryOutcome, TrailStatus } from '../../../contracts-gen/workbench_reads';

const messages: Record<TrailStatus, string> = {
  found: 'Retained trail observations',
  empty: 'No retained observations match this read.',
  recording_off: 'Activity recording is off.',
  unsupported_client: 'This client does not support trail recording.',
  not_indexed: 'This index is unavailable.',
  no_session: 'No admitted Workbench session was found.',
};

export function trailReadStatus(result: TrailQueryOutcome): string {
  return 'status' in result ? messages[result.status] : result.reason.replaceAll('_', ' ');
}

export function trailEventLabel(row: TrailEvent): string {
  const label = [String(row.sequence), row.status, row.witness.kind.replaceAll('_', ' '), row.event.kind.replaceAll('_', ' ')];
  if (row.event.kind === 'test_receipt') {
    const { runner, completion, capture_state, counts, failing_names } = row.event;
    label.push(runner, completion.replaceAll('_', ' '), 'capture ' + capture_state);
    if (counts) label.push(counts.passed + ' passed, ' + counts.failed + ' failed, ' + counts.ignored + ' ignored');
    if (failing_names.length) label.push(failing_names.join(', '));
  }
  return label.join(' · ');
}
