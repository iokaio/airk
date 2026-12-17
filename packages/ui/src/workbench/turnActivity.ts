// SPDX-License-Identifier: Apache-2.0
import { presentationComponents } from '../presentation';
import { indexedVersion } from './search';
import { frozenAttachmentRows } from './roleReview';
import { snapshotNotice } from './disposition';
import type { BrowserPreview, BrowserTurnAddress, WorkbenchTurnSnapshot } from '../../../contracts-gen/i3';
import type { TrailEvent, TrailPage, WitnessKind } from '../../../contracts-gen/workbench_reads';

export function turnState(turn: WorkbenchTurnSnapshot): string {
  switch (turn.phase) {
    case 'admitted': {
      const adapter = turn.receipt.adapter_id;
      if (turn.vendor_session_id && (adapter === 'copilot' || adapter === 'grok' || adapter === 'agy')) {
        return 'Waiting for the first reply';
      }
      return adapter === 'agy' ? 'Starting Antigravity...' : 'Starting';
    }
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

// Decision 88. The wording matches the Rust owner (airk-core workspace_change.rs).
type WorkspaceChangeEvent = Extract<TrailEvent['event'], {kind:'workspace_change'}>;
type WorkspaceCoverageEvent = Extract<TrailEvent['event'], {kind:'workspace_change_coverage'}>;
const changeLabels = {added:'Added',modified:'Modified',removed:'Removed'} as const;
const beforeReasons = {changed_before_hashed:'changed before it could be hashed',budget:'hashing budget reached',unreadable:'could not be read'} as const;
const coverageReasons = {time:'time budget reached',files:'file budget reached',bytes:'hashing budget reached',rows:'row limit reached',
  unreadable:'some files could not be read',drain_unconfirmed:'agent process exit not confirmed',baseline_unavailable:'no snapshot before the turn',
  settlement_missing:'no snapshot after the turn',write_folder_outside_project:'write folder is outside the project'} as const;

export function workspaceChangeSummary(event:WorkspaceChangeEvent, writeFolder?:string|null):string {
  const folder = writeFolder || '';
  const path = folder && event.path.startsWith(folder + '/') ? event.path.slice(folder.length + 1) : event.path;
  let line = 'Changed during this turn · ' + changeLabels[event.change] + ' · ' + path;
  if (event.sensitive) return line + ' · contents withheld';
  if (event.lines) line += ' · +' + event.lines.added + ' −' + event.lines.removed;
  const short = (digest:string) => digest.slice(0, 8);
  if (event.before_sha256 && event.after_sha256) return line + ' · ' + short(event.before_sha256) + ' → ' + short(event.after_sha256);
  if (event.before_sha256) return line + ' · was ' + short(event.before_sha256);
  if (event.before_unavailable) line += ' · before: ' + beforeReasons[event.before_unavailable];
  if (event.after_sha256) line += ' · now ' + short(event.after_sha256);
  return line;
}

export function workspaceCoverageSummary(event:WorkspaceCoverageEvent):string {
  const c = event.counts;
  const counts = c.added + ' added, ' + c.modified + ' modified, ' + c.removed + ' removed';
  const observed = 'Only the write folder was observed.';
  if (event.complete) return 'File changes: ' + counts + '. ' + observed;
  const unlisted = c.unlisted > 0 ? ' ' + c.unlisted + ' not listed.' : '';
  return 'File changes: ' + counts + '.' + unlisted + ' ' + observed + ' Partial: some changes may be missing. Reasons: '
    + event.limits.map(limit => coverageReasons[limit]).join('; ') + '.';
}

function describe(row:TrailEvent, writeFolder?:string|null):string {
  const event=row.event;
  switch(event.kind){
    case 'workspace_change':return workspaceChangeSummary(event, writeFolder);
    case 'workspace_change_coverage':return workspaceCoverageSummary(event);
    case 'command_launch':return 'Command started';
    case 'command_exit':
      if (event.termination.kind === 'exit') return 'Command exited with code ' + event.termination.code;
      if (event.termination.kind === 'cancellation') return 'Command interrupted';
      return 'Command ended · ' + event.termination.kind;
    case 'file_action':return {read:'Read',edit:'Edited',search:'Searched'}[event.action]+' · '+event.source.source_relative_path;
    case 'agent_statement':return 'Agent statement recorded';
    case 'mcp_read': {
      const files = event.citations.map(source => source.source_relative_path);
      return 'AIRK · ' + event.tool + (files.length ? ' · ' + files.join(', ') : '');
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

function filesOf(event:TrailEvent['event']):string {
  return event.kind==='mcp_read'?event.citations.map(source=>source.source_relative_path).join(', '):event.kind==='file_action'?event.source.source_relative_path:'';
}

/** Whether the event itself was refused or failed. */
function problemOf(event:TrailEvent['event']):ActivityRow['problem'] {
  switch(event.kind){
    case 'mcp_read':return event.outcome?.kind==='refused'?'Refused':undefined;
    case 'command_exit':{
      const {termination}=event;
      return termination.kind==='exit'?(termination.code?'Failed':undefined):termination.kind==='signal'||termination.kind==='timeout'?'Failed':undefined;
    }
    case 'output_assertion':return event.outcome==='failed'?'Failed':undefined;
    case 'test_receipt':return event.counts?.failed?'Failed':undefined;
    default:return undefined;
  }
}

export type ActivityRow = {id:string;witness:string;summary:string;gaps:string[];revision?:string;problem?:'Refused'|'Failed';/** The files that end the summary. */files?:string};

/** How many of the events were refused or failed, in words. Empty when none was. */
export function activityProblems(rows:readonly ActivityRow[]):string {
  return (['Refused','Failed'] as const).map(problem=>({problem,count:rows.filter(row=>row.problem===problem).length}))
    .filter(row=>row.count).map(row=>row.count+' '+row.problem.toLowerCase()).join(' · ');
}

/** One page from the pages of a trail, oldest first. A running turn may have no event yet while earlier turns have some. */
export function joinTrailPages(turn:WorkbenchTurnSnapshot,pages:readonly TrailPage[]):TrailPage {
  const last=pages[pages.length-1], gaps=new Map(pages.flatMap(page=>page.gaps ?? []).map(gap=>[JSON.stringify(gap),gap]));
  if(pages.some(page=>page.index_id!==last.index_id || page.session_id!==last.session_id)) throw Error('Recording unavailable in the current scope.');
  const events=pages.flatMap(page=>page.events ?? []);
  return {...last,gaps:[...gaps.values()],unavailable:pages.flatMap(page=>page.unavailable ?? []),next_cursor:null,
    status:events.length?'found':last.status,
    write_folder_outside_project:pages.some(page=>page.write_folder_outside_project),
    events:turn.phase==='terminal'?events:events.filter(item=>item.row?.turn_id===turn.receipt.click_id)};
}

export function turnActivityPage(turn:WorkbenchTurnSnapshot,page:TrailPage): {rows:ActivityRow[];notices:string[]} {
  const address=turn.recording_address;
  if(!address || page.index_id!==address.index_id || page.session_id!==address.session_id || page.disclosed_capture!=='outline'
    || !Array.isArray(page.events) || !Array.isArray(page.gaps) || !['found','empty','recording_off','unsupported_client','not_indexed','no_session'].includes(page.status)) {
    throw Error('Recording unavailable in the current scope.');
  }
  if(page.recording==='off' || page.status==='recording_off') return {rows:[],notices:['Activity recording is off.']};
  const rows:ActivityRow[]=[];
  const writeFolder = page.events.map(item => item.row?.event)
    .find((event): event is WorkspaceCoverageEvent => event?.kind === 'workspace_change_coverage')?.write_folder;
  for(const {row,disclosed_capture,snapshot_status} of page.events){
    if(!row || disclosed_capture!=='outline' || row.index_id!==address.index_id || row.session_id!==address.session_id) throw Error('Recording unavailable in the current scope.');
    if(row.turn_id!==turn.receipt.click_id)continue;
    const summary=describe(row, writeFolder), witness=witnessNames[row.witness.kind];
    if(!summary || !witness)throw Error('The trail returned an unrecognized activity.');
    const gaps = row.gaps.filter(gap=>gap.kind!=='revision_unavailable').map(gap=>gap.kind.replaceAll('_',' '));
    const snapshot = snapshotNotice(snapshot_status);
    if (snapshot) gaps.push(snapshot);
    const problem=problemOf(row.event), files=filesOf(row.event);
    rows.push({id:row.id,witness,summary,...(files ? {files} : {}),...(problem ? {problem} : {}),...(row.publication ? {revision:row.publication} : {}),gaps});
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
  if (page.next_cursor) notices.push('More recorded activity is on the Activity page.');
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
    h('span',{class:'wk-activity-summary'},summary,
      revision ? h('span',{class:'wk-event-revision'},' · ' + indexedVersion(revision)) : null),
    revision ? presentationComponents(h).TechnicalDetails({ value: { revision }, filename: 'airk-activity-revision.json' }) : null);
  return h('section',{ref:options.ref,class:'wk-inline-activity','aria-label':'Recorded tool activity','aria-busy':pending,'data-turn-refresh':options.refresh},
    sent?h('p',{class:'wk-packet-summary','aria-label':'Sent packet receipt'},sent):null,
    h('header',null,h('span',{class:'wk-eyebrow'},'Recorded tool activity'),options.controls),
    ...(page?.notices ?? []).map((entry,n)=>h('small',{key:n},entry)),
    page?.rows.length ? h('ul',{'aria-label':'Recorded events'},
      ...page.rows.map(row=>line(row.id,row.witness,[row.summary,row.problem,...row.gaps].filter(Boolean).join(' · '),row.revision)))
      : page ? h('p',null,'No recorded activity') : null,
    notice || pending?h('p',{role:'status'},notice || 'Reading recorded activity…'):null);
}
