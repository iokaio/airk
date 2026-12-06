// SPDX-License-Identifier: Apache-2.0
import { frozenAttachmentRows } from './roleReview';
import { snapshotNotice } from './disposition';
import type { BrowserPreview, BrowserTurnAddress, WorkbenchTurnSnapshot } from '../../../contracts-gen/i3';
import type { TrailEvent, TrailPage, WitnessKind } from '../../../contracts-gen/workbench_reads';

export function turnState(turn: WorkbenchTurnSnapshot): string {
  switch (turn.phase) {
    case 'admitted': return turn.receipt.adapter_id === 'agy' && !turn.vendor_session_id
      ? 'Starting Antigravity...' : 'Starting';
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
  const summary=contextSentSummary(attachment_utf8,receipt.included_item_ids.length);
  if (summary) return {...address, packetId: receipt.packet_id, digest: receipt.packet_sha256, summary};
}

export function contextSentSummary(attachment_utf8:string, count:number):string | undefined {
  const included = frozenAttachmentRows(attachment_utf8);
  if (included?.length !== count) return;
  const names = included.slice(0, 3).map(row =>
    row.title.length > 44 ? row.title.slice(0, 43) + '…' : row.title);
  return 'Sent with this turn · ' + count + (count === 1 ? ' item' : ' items')
    + (names.length ? ' · ' + names.join(', ') + (count > names.length ? ', …' : '') : '') + ' (from the packet receipt)';
}

export type FrozenContext = NonNullable<ReturnType<typeof freezeContext>>;

export function confirmedContext(packet: FrozenContext | undefined, address: BrowserTurnAddress,
    turn: WorkbenchTurnSnapshot, liveScope: string): string | undefined {
  const receipt = turn.receipt;
  if (!packet || receipt.read_scope_id !== liveScope || packet.click_id !== address.click_id
    || packet.conversation_id !== address.conversation_id || packet.owner_generation !== address.owner_generation
    || receipt.owner_id !== packet.owner_generation || receipt.click_id !== packet.click_id || receipt.conversation_id !== packet.conversation_id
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
    case 'mcp_read': {
      const files = event.citations.map(source => source.source_relative_path);
      const outcome = event.outcome?.kind === 'refused' ? ' · Refused' : '';
      return 'AIRK · ' + event.tool + outcome + (files.length ? ' · ' + files.join(', ') : '');
    }
    case 'agent_decision': {
      const decision = event.decision;
      const label = decision.stage === 'prompt' ? 'Permission requested (' + decision.choices.join(' / ') + ')'
        : decision.stage === 'resolved' ? (decision.answer ?? 'No answer') + ' · ' + decision.outcome
        : decision.reason.replaceAll('_', ' ');
      return 'Agent decision ' + event.decision_id + ' · ' + label;
    }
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
  for(const {row,disclosed_capture,snapshot_status} of page.events){
    if(!row || disclosed_capture!=='outline' || row.index_id!==address.index_id || row.session_id!==address.session_id) throw Error('Recording unavailable in the current scope.');
    if(row.turn_id!==turn.receipt.click_id)continue;
    const summary=describe(row), witness=witnessNames[row.witness.kind];
    if(!summary || !witness)throw Error('The trail returned an unrecognized activity.');
    const gaps = row.gaps.filter(gap=>gap.kind!=='revision_unavailable').map(gap=>gap.kind.replaceAll('_',' '));
    const snapshot = snapshotNotice(snapshot_status);
    if (snapshot) gaps.push(snapshot);
    rows.push({id:row.id,witness,summary,...(row.publication ? {revision:row.publication} : {}),gaps});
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

export function useActivityViewport(hooks: {
  useRef<T>(initial:T): {current:T};
  useLayoutEffect(effect:()=>void|(()=>void), dependencies:readonly unknown[]):void;
}, refresh:string, page:ReturnType<typeof turnActivityPage>|undefined, notice:string|undefined) {
  const {useRef,useLayoutEffect}=hooks;
  const block=useRef<HTMLElement|null>(null), follow=useRef(false);
  useLayoutEffect(() => {
    const body = block.current?.closest<HTMLElement>('.wk-agent-body');
    if (!body) return;
    follow.current = !refresh.startsWith('0/') || body.scrollHeight - body.clientHeight - body.scrollTop < 4;
    // A person scrolling back to read the conversation takes control immediately.
    const stopFollowing = () => { follow.current = false; };
    const inputs = ['wheel', 'touchmove', 'pointerdown', 'keydown'];
    for (const event of inputs) body.addEventListener(event, stopFollowing, { passive: true });
    return () => { for (const event of inputs) body.removeEventListener(event, stopFollowing); };
  }, [refresh]);
  useLayoutEffect(() => {
    const activity = block.current, body = activity?.closest<HTMLElement>('.wk-agent-body');
    if (!activity || !body || (!page && !notice)) return;
    const showActivity = () => {
      if (!follow.current) return;
      const trail = activity.getBoundingClientRect(), viewport = body.getBoundingClientRect();
      const distance = Math.min(Math.ceil(trail.bottom - viewport.bottom), Math.floor(trail.top - viewport.top));
      if (distance > 0) body.scrollTop += distance;
    };
    showActivity();
    const observer = new ResizeObserver(showActivity);
    observer.observe(body);
    observer.observe(activity.parentElement ?? activity);
    return () => observer.disconnect();
  }, [page, notice, refresh]);
  return block;
}

type ActivityElement<N> = (tag:string, props:Record<string,unknown>|null, ...children:(N|string|null)[])=>N;

export function recordedActivity<N>(h:ActivityElement<N>, options:{
  ref?:unknown; refresh:string; controls:N; page?:ReturnType<typeof turnActivityPage>; notice?:string; sent?:string;
}) {
  const {page,notice,sent}=options, pending=!page && !notice;
  const line=(id:string,witness:string,summary:string,revision?:string)=>h('li',{key:id},
    h('span',{class:'wk-witness','data-witness':witness},witness),
    h('span',{class:'wk-activity-summary',title:revision?summary+' · '+revision:summary},summary,
      revision?h('code',{class:'wk-event-revision',title:revision},' · '+revision.slice(0,12)):null));
  return h('section',{ref:options.ref,class:'wk-inline-activity','aria-label':'Recorded tool activity','aria-busy':pending,'data-turn-refresh':options.refresh},
    sent?h('p',{class:'wk-packet-summary','aria-label':'Sent packet receipt'},sent):null,
    h('header',null,h('span',{class:'wk-eyebrow'},'Recorded tool activity'),options.controls),
    ...(page?.notices ?? []).map((entry,n)=>h('small',{key:n},entry)),
    page?.rows.length ? h('ul',{'aria-label':'Recorded events'},
      ...page.rows.map(row=>line(row.id,row.witness,[row.summary,...row.gaps].join(' · '),row.revision)))
      : page ? h('p',null,'No recorded activity') : null,
    notice || pending?h('p',{role:'status'},notice || 'Reading recorded activity…'):null);
}
