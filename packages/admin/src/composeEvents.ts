// SPDX-License-Identifier: Apache-2.0
import type {
  BrowserTurnAddress, WorkbenchEventStreamRequest, WorkbenchOwnerEvent, WorkbenchStreamResync, WorkbenchTurnSnapshot,
} from '../../contracts-gen/i3';
import { fields } from '../../ui/src/workbench/search';
import { sendBrowserPost } from './api';
import { projectId } from './browserRoutes';
import { currentSession } from './session';

const identifies = (cursor: Record<string, unknown>, address: BrowserTurnAddress, owner: string) =>
  cursor.owner_id === owner && cursor.conversation_id === address.conversation_id && cursor.click_id === address.click_id;
const incarnation = (value: unknown) => typeof value === 'string' && /^[0-9a-f]{32}$/.test(value) && /[1-9a-f]/.test(value);
const statuses = ['admitted', 'acknowledged', 'streaming', 'waiting_for_approval', 'terminal', 'uncertain'];
const stopStatuses = ['not_started', 'running', 'stopping', 'stopped', 'stop_unconfirmed'];

export function snapshotOf(value: unknown, address: BrowserTurnAddress, expectedOwner?: string): WorkbenchTurnSnapshot | undefined {
  const row = fields(value), receipt = fields(row.receipt);
  if (!incarnation(receipt.owner_id) || !identifies(receipt, address, expectedOwner ?? String(receipt.owner_id))
      || !statuses.some(status => status === row.phase) || !stopStatuses.some(status => status === row.stop_status)) return undefined;
  if(row.recording_address != null) {
    const recording=fields(row.recording_address);
    if(typeof recording.index_id!=='string' || !/^idx_[0-9a-f]{32}$/.test(recording.index_id) || !incarnation(recording.session_id))return undefined;
  }
  return value as WorkbenchTurnSnapshot;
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

export type Transcript = {
  turn?: WorkbenchTurnSnapshot;
  through: number;
  text: string;
  gap: boolean;
  permissions: Extract<WorkbenchOwnerEvent, { kind: 'permission_request' }>[];
};
export const emptyTranscript: Transcript = { through: 0, text: '', gap: false, permissions: [] };
const MAX_DISPLAY_UNITS = 128 * 1024;

export function appendEvent(transcript: Transcript, event: WorkbenchOwnerEvent): Transcript {
  if (event.cursor.sequence <= transcript.through) return transcript;
  const next: Transcript = {
    ...transcript,
    through: event.cursor.sequence,
    gap: transcript.gap || event.cursor.sequence > transcript.through + 1,
  };
  if (event.kind === 'turn') {
    next.turn = event.turn;
    if (event.turn.phase === 'terminal' || event.turn.phase === 'uncertain') next.permissions = [];
  }
  if (event.kind === 'output') {
    const text = next.text + event.text;
    next.text = text.slice(-MAX_DISPLAY_UNITS);
    next.gap ||= text.length > MAX_DISPLAY_UNITS;
  }
  if (event.kind === 'permission_request' || event.kind === 'permission_resolved') {
    next.permissions = next.permissions.filter(item => item.permission_id !== event.permission_id);
    if (event.kind === 'permission_request') next.permissions.push(event);
  }
  return next;
}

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
