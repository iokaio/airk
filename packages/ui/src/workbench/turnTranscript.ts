// SPDX-License-Identifier: Apache-2.0
import type { WorkbenchTurnSnapshot, WorkbenchOwnerEvent } from '../../../contracts-gen/i3';

export type Transcript = {
  turn?: WorkbenchTurnSnapshot;
  /** The place of `turn` in the order in which its states were asked for or announced. */
  at: number;
  through: number;
  text: string;
  gap: boolean;
  permissions: Extract<WorkbenchOwnerEvent, { kind: 'permission_request' }>[];
};
export const emptyTranscript: Transcript = { at: 0, through: 0, text: '', gap: false, permissions: [] };
const MAX_DISPLAY_UNITS = 128 * 1024;

/** An ended turn does not begin again, and one whose process has stopped stays stopped. */
const ending = (turn?: WorkbenchTurnSnapshot) => turn?.phase !== 'terminal' ? 0
  : turn.stop_status === 'stopped' || turn.stop_status === 'not_started' ? 2 : 1;

/** Shows a state of the turn, unless what is on view is nearer to its end, or as near and from a later look. */
export function withTurn(transcript: Transcript, turn: WorkbenchTurnSnapshot, at = transcript.at): Transcript {
  const nearer = ending(turn) - ending(transcript.turn);
  if (nearer < 0 || nearer === 0 && at < transcript.at) return transcript;
  return { ...transcript, turn, at: Math.max(at, transcript.at),
    permissions: turn.phase === 'terminal' || turn.phase === 'uncertain' ? [] : transcript.permissions };
}

export function appendEvent(transcript: Transcript, event: WorkbenchOwnerEvent): Transcript {
  if (event.cursor.sequence <= transcript.through) return transcript;
  const next: Transcript = {
    ...transcript,
    through: event.cursor.sequence,
    gap: transcript.gap || event.cursor.sequence > transcript.through + 1,
  };
  if (event.kind === 'turn') return withTurn(next, event.turn);
  if (event.kind === 'output') {
    const text = next.text + event.text;
    next.text = text.slice(-MAX_DISPLAY_UNITS);
    next.gap ||= text.length > MAX_DISPLAY_UNITS;
  }
  if (event.kind === 'permission_request' || event.kind === 'permission_resolved') {
    next.permissions = next.permissions.filter(item => item.permission_id !== event.permission_id);
    if (event.kind === 'permission_request' && !ending(next.turn)) next.permissions.push(event);
  }
  return next;
}

/** Nothing of the turn runs any more. */
export function turnSettled(turn?: WorkbenchTurnSnapshot): boolean {
  return !!turn && (turn.phase === 'terminal' || turn.phase === 'uncertain')
    && (turn.stop_status === 'stopped' || turn.stop_status === 'not_started');
}
