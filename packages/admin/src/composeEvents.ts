// SPDX-License-Identifier: Apache-2.0
import type {
  BrowserTurnAddress, WorkbenchEventStreamRequest, WorkbenchOwnerEvent, WorkbenchStreamResync, WorkbenchTurnSnapshot,
} from '../../contracts-gen/i3';
import { fields } from '../../ui/src/workbench/search';
import { textBytes } from '../../ui/src/workbench/composeDraft';
import { sendBrowserPost } from './api';
import { projectId } from './browserRoutes';
import { currentSession } from './session';

const identifies = (cursor: Record<string, unknown>, address: BrowserTurnAddress, owner: string) =>
  cursor.owner_id === owner && cursor.conversation_id === address.conversation_id && cursor.click_id === address.click_id;
const incarnation = (value: unknown) => typeof value === 'string' && /^[0-9a-f]{32}$/.test(value) && /[1-9a-f]/.test(value);
const statuses = ['admitted', 'acknowledged', 'streaming', 'waiting_for_approval', 'terminal', 'uncertain'];
const stopStatuses = ['not_started', 'running', 'stopping', 'stopped', 'stop_unconfirmed'];
const failureReasons = ['folder_trust', 'permission', 'sign_in', 'usage_limit', 'configuration', 'agent_error', 'exit_without_diagnostic'];

export function snapshotOf(value: unknown, address: BrowserTurnAddress, expectedOwner?: string): WorkbenchTurnSnapshot | undefined {
  const row = fields(value), receipt = fields(row.receipt);
  if (!incarnation(receipt.owner_id) || !identifies(receipt, address, expectedOwner ?? String(receipt.owner_id))
      || !statuses.some(status => status === row.phase) || !stopStatuses.some(status => status === row.stop_status)) return undefined;
  if(row.recording_address != null) {
    const recording=fields(row.recording_address);
    if(typeof recording.index_id!=='string' || !/^idx_[0-9a-f]{32}$/.test(recording.index_id) || !incarnation(recording.session_id))return undefined;
  }
  if (row.agent_failure != null) {
    const failure = fields(row.agent_failure);
    if (!failureReasons.some(reason => reason === failure.reason)
      || typeof failure.message !== 'string' || typeof failure.recovery !== 'string'
      || (failure.code !== undefined && typeof failure.code !== 'string')
      || (failure.steps !== undefined && (!Array.isArray(failure.steps) || !failure.steps.every(step => typeof step === 'string')))
      || (failure.command !== undefined && typeof failure.command !== 'string')) return undefined;
  }
  return value as WorkbenchTurnSnapshot;
}

function proposedChange(value: unknown): boolean {
  const review = fields(value);
  if (!Array.isArray(review.sections)
      || !Number.isSafeInteger(review.total_bytes) || !Number.isSafeInteger(review.shown_bytes)) return false;
  const files = review.files == null ? undefined : fields(review.files);
  let fileCount = 0;
  if (files) {
    if (!Array.isArray(files.paths) || files.paths.length < 2 || files.paths.length > 128
        || !files.paths.every(path => typeof path === 'string' && path.length > 0)
        || (files.refusal != null && typeof files.refusal !== 'string')) return false;
    fileCount = files.paths.length;
    if (review.sections.length > fileCount) return false;
  } else if (!review.sections.length || review.sections.length > 2) return false;
  let shown = 0;
  const sections = new Set();
  for (const value of review.sections) {
    const { label, text, file_index } = fields(value);
    if (typeof label !== 'string' || !['before', 'after', 'content', 'patch'].includes(label)
        || typeof text !== 'string') return false;
    if (files ? (label !== 'patch' || typeof file_index !== 'number' || !Number.isSafeInteger(file_index)
        || file_index < 0 || file_index >= fileCount) : file_index != null) return false;
    const key = file_index ?? label;
    if (sections.has(key)) return false;
    sections.add(key);
    shown += textBytes(text);
  }
  return shown === review.shown_bytes && shown <= 64 * 1024 && shown <= Number(review.total_bytes);
}

export function ownerEvent(value: unknown, address: BrowserTurnAddress, owner: string): WorkbenchOwnerEvent | undefined {
  const event = fields(value), cursor = fields(event.cursor);
  if (!identifies(cursor, address, owner) || !Number.isSafeInteger(cursor.sequence) || Number(cursor.sequence) < 1) return undefined;
  switch (event.kind) {
    case 'turn':
      if (!snapshotOf(event.turn, address, owner)) return undefined;
      break;
    case 'output':
      if (typeof event.text !== 'string') return undefined;
      break;
    case 'permission_request':
      if (!incarnation(event.permission_id) || typeof event.action !== 'string'
          || (event.target_path !== null && typeof event.target_path !== 'string')
          || (event.outside_write_root !== null && typeof event.outside_write_root !== 'boolean')
          || (event.review != null && !proposedChange(event.review))
          || !Array.isArray(event.options)
          || !event.options.every(value => {
            const option = fields(value);
            return typeof option.choice_id === 'string' && typeof option.label === 'string';
          })) return undefined;
      break;
    case 'permission_resolved':
      if (!incarnation(event.permission_id)) return undefined;
      break;
    case 'child':
      break;
    default:
      return undefined;
  }
  return value as WorkbenchOwnerEvent;
}

export { appendEvent, emptyTranscript, turnSettled, withTurn, type Transcript } from '../../ui/src/workbench/turnTranscript';

const resyncReasons: readonly WorkbenchStreamResync[] = [
  'overflow', 'cursor_unavailable', 'native_gap', 'scope_ended', 'owner_ended',
  'session_expired', 'session_ended', 'service_restarted',
];

export class WorkbenchStreamGap extends Error {
  constructor(readonly reason: WorkbenchStreamResync) {
    super(`Live replies paused (${reason}). Check the current turn status.`);
  }
}

export async function streamTurn(
  project: string,
  address: BrowserTurnAddress,
  owner: string,
  signal: AbortSignal,
  event: (item: WorkbenchOwnerEvent) => boolean,
  checkpoint: (snapshot: WorkbenchTurnSnapshot) => boolean,
): Promise<void> {
  const session = currentSession();
  if (!projectId(project) || session?.kind !== 'browser' || session.space !== project) throw Error('The project view has changed.');
  const request: WorkbenchEventStreamRequest = {
    workbench: { scope: { kind: 'turn', conversation_id: address.conversation_id, click_id: address.click_id }, start_at: 'retained' },
  };
  const response = await sendBrowserPost('/admin/api/v1/spaces/' + project + '/events', request, signal);
  if (!response.ok || !response.body || !response.headers.get('content-type')?.startsWith('application/x-ndjson')) {
    throw Error('Live replies are unavailable. Check the current turn status.');
  }
  const reader = response.body.pipeThrough(new TextDecoderStream('utf-8', { fatal: true })).getReader();
  let pending = '';
  try {
    while (!signal.aborted && currentSession() === session) {
      const { value, done } = await reader.read();
      if (done || signal.aborted || currentSession() !== session) return;
      pending += value;
      let newline: number;
      while ((newline = pending.indexOf('\n')) >= 0) {
        if (newline > 512 * 1024) throw Error('A reply exceeded the stream limit.');
        const line = fields(JSON.parse(pending.slice(0, newline)));
        pending = pending.slice(newline + 1);
        if (line.kind === 'closing') return;
        if (line.kind === 'resync') {
          const reason = resyncReasons.find(value => value === line.reason);
          if (!reason) throw Error('The service returned an invalid stream recovery reason.');
          throw new WorkbenchStreamGap(reason);
        }
        if (line.kind === 'checkpoint') {
          const snapshot = fields(line.snapshot);
          const turn = snapshot.kind === 'turn' ? snapshotOf(snapshot.turn, address, owner) : undefined;
          if (!turn) throw Error('The service returned another turn on this stream.');
          if (!checkpoint(turn)) return;
        }
        if (line.kind === 'event') {
          const native = fields(line.event);
          const received = native.kind === 'owner' ? ownerEvent(native.event, address, owner) : undefined;
          if (!received) throw Error('The service returned another turn on this stream.');
          if (!event(received)) return;
        }
      }
      if (pending.length > 512 * 1024) throw Error('A reply exceeded the stream limit.');
    }
  } finally {
    try { await reader.cancel(); } catch { /* The stream may already have ended. */ }
    reader.releaseLock();
  }
}
