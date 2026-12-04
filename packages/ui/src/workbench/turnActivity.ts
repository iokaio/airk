// SPDX-License-Identifier: Apache-2.0
import { frozenAttachmentRows } from './roleReview';
import type { BrowserPreview, BrowserTurnAddress, WorkbenchTurnSnapshot } from '../../../contracts-gen/i3';
import type { TrailEvent, TrailPage, WitnessKind } from '../../../contracts-gen/workbench_reads';

export function turnState(turn: WorkbenchTurnSnapshot): string {
  switch (turn.phase) {
    case 'admitted': return 'Starting';
    case 'acknowledged': return 'Message received';
    case 'streaming': return 'Responding';
    case 'waiting_for_approval': return 'Waiting for permission';
    case 'uncertain': return 'Delivery unconfirmed';
    case 'terminal': return turn.terminal_kind ? {completed:'Completed',cancelled:'Stopped',failed:'Failed',refused:'Refused'}[turn.terminal_kind] : 'Turn ended';
  }
}

// The caller has verified the native digest over the exact preview bytes. Keep only
// receipt identities and display labels in this short-lived, per-click projection.
export function freezeContext(preview: BrowserPreview, address: BrowserTurnAddress) {
  if (preview.outcome.status !== 'ready' || preview.click_id !== address.click_id
    || preview.owner_generation !== address.owner_generation) return;
  const {receipt, attachment_utf8} = preview.outcome;
  const count = receipt.included_item_ids.length;
  const included = frozenAttachmentRows(attachment_utf8);
  const names = included?.length === count ? included.slice(0, 3).map(row =>
    row.title.length > 44 ? row.title.slice(0, 43) + '…' : row.title) : [];
  const summary = 'Context sent · ' + count + (count === 1 ? ' item' : ' items')
    + (names.length ? ' · ' + names.join(', ') + (count > names.length ? ', …' : '') : '');
  return {...address, packetId: receipt.packet_id, digest: receipt.packet_sha256, summary};
}

export type FrozenContext = NonNullable<ReturnType<typeof freezeContext>>;

export function confirmedContext(packet: FrozenContext | undefined, address: BrowserTurnAddress,
    turn: WorkbenchTurnSnapshot, liveScope: string): string | undefined {
  const receipt = turn.receipt;
  if (!packet || receipt.read_scope_id !== liveScope || packet.click_id !== address.click_id
    || packet.conversation_id !== address.conversation_id || packet.owner_generation !== address.owner_generation
    || receipt.click_id !== packet.click_id || receipt.conversation_id !== packet.conversation_id
    || receipt.packet_id !== packet.packetId || receipt.packet_sha256 !== packet.digest) return;
  if (turn.phase === 'acknowledged' || turn.phase === 'streaming' || turn.phase === 'waiting_for_approval'
    || (turn.phase === 'terminal' && turn.terminal_kind === 'completed')) return packet.summary;
}

const witnessNames: Record<WitnessKind,string> = {
  workbench_host:'Workbench',client_hook:'Client reported',client_stream:'Client reported',agent:'Agent statement',typed_receipt:'Typed receipt',
};

function describe(row:TrailEvent):string {
  const event=row.event;
  switch(event.kind){
    case 'command_launch':return 'Command started';
    case 'command_exit':return event.termination.kind==='exit'?'Command exited with code '+event.termination.code:'Command ended · '+event.termination.kind;
    case 'file_action':return {read:'Read',edit:'Edited',search:'Searched'}[event.action]+' · '+event.source.source_relative_path;
    case 'agent_statement':return 'Agent statement recorded';
    case 'output_assertion':return 'Output check '+event.outcome+' · '+event.output.source_relative_path;
    case 'test_receipt':return event.runner+' · '+(event.counts?event.counts.passed+' passed, '+event.counts.failed+' failed, '+event.counts.ignored+' ignored':event.completion);
    case 'gap':return 'Some activity could not be recorded';
    case 'case_witness':throw Error('The trail returned an unrecognized activity.');
  }
}

export type ActivityRow = {id:string;witness:string;summary:string;gaps:string[];revision?:string};
export function turnActivityPage(turn:WorkbenchTurnSnapshot,page:TrailPage): {rows:ActivityRow[];notices:string[]} {
  const address=turn.recording_address;
  if(!address || page.index_id!==address.index_id || page.session_id!==address.session_id || page.disclosed_capture!=='outline'
    || !Array.isArray(page.events) || !Array.isArray(page.gaps) || !['found','empty','recording_off','unsupported_client','not_indexed','no_session'].includes(page.status)) {
    throw Error('Recording unavailable in the current scope.');
  }
  if(page.recording==='off' || page.status==='recording_off') return {rows:[],notices:['Activity recording is off.']};
  const rows:ActivityRow[]=[];
  for(const {row,disclosed_capture} of page.events){
    if(!row || disclosed_capture!=='outline' || row.index_id!==address.index_id || row.session_id!==address.session_id) throw Error('Recording unavailable in the current scope.');
    if(row.turn_id!==turn.receipt.click_id)continue;
    const summary=describe(row), witness=witnessNames[row.witness.kind];
    if(!summary || !witness)throw Error('The trail returned an unrecognized activity.');
    rows.push({id:row.id,witness,summary,...(row.publication ? {revision:row.publication} : {}),
      gaps:row.gaps.filter(gap=>gap.kind!=='revision_unavailable').map(gap=>gap.kind.replaceAll('_',' '))});
  }
  const notices=page.gaps.filter(gap=>gap.kind!=='revision_unavailable').map(gap=>gap.kind.replaceAll('_',' '));
  if (rows.length && rows.every(row => !row.revision)) notices.unshift('Revision unavailable for this turn');
  else if (rows.some(row => !row.revision) || page.gaps.some(gap => gap.kind === 'revision_unavailable')) {
    notices.push('Some revisions are unavailable');
  }
  if (address.write_folder_outside_project || page.write_folder_outside_project) {
    notices.push('Write folder is outside the indexed project');
  }
  const unavailable = (page.unavailable ?? []).filter(item => item.turn_id === turn.receipt.click_id);
  for (const item of unavailable) {
    notices.push('Activity ' + item.sequence + ' unavailable · ' + item.reason.replaceAll('_', ' '));
  }
  if (page.next_cursor) notices.push('More recorded activity available in Run activity.');
  if (page.status === 'not_indexed' || page.status === 'no_session'
    || (page.events.length && !rows.length && !unavailable.length)) {
    throw Error('Recording unavailable for this turn.');
  }
  return {rows,notices};
}
