// SPDX-License-Identifier: Apache-2.0
import type { ComponentChildren } from 'preact';
import { useEffect, useLayoutEffect, useRef, useState } from 'preact/hooks';
import type { BrowserTurnAddress } from '../../contracts-gen/i3';
import type { TrailPage } from '../../contracts-gen/workbench_reads';
import { confirmedContext, turnActivityPage, type FrozenContext } from '../../ui/src/workbench/turnActivity';
import { callProject } from './api';
import { composerApi } from './composerApi';
import { body } from './operations';
import { browserResult, composerIndexes, projectSelection } from './projectSpace';
import type { KnownSpace } from './recordBrowser';
import { searchBody } from './SearchScreen';
import { currentSession } from './session';

export function TurnActivity({project,address,refresh,controls,packet}:{
  project:KnownSpace; address:BrowserTurnAddress; refresh:string; controls:ComponentChildren; packet?:FrozenContext;
}){
  const block = useRef<HTMLElement>(null);
  const follow = useRef(false);
  const [sent,setSent] = useState<string>();
  const [page,setPage]=useState<ReturnType<typeof turnActivityPage>>();
  const [notice,setNotice]=useState('');
  const sequence=useRef(0);
  useEffect(()=>{
    const ticket=++sequence.current, session=currentSession();
    const current=()=>sequence.current===ticket && session===currentSession();
    setPage(undefined);setSent(undefined);setNotice('');
    void (async()=>{
      const api=composerApi(project.id,callProject);
      const {turn}=await api.read(address);
      if(!current())return;
      const recording=turn.recording_address;
      const members=composerIndexes(project);
      const selection=projectSelection(project,members.map(member=>member.id).sort());
      const liveScope=await api.scopeIdentity(selection);
      if(liveScope!==turn.receipt.read_scope_id)throw Error('The turn belongs to a different scope.');
      if(!current())return;
      if(!recording){
        setSent(confirmedContext(packet,address,turn,liveScope));
        setNotice('Recording is off or unavailable in the current scope.');return;
      }
      if(!members.some(member=>member.id===recording.index_id))throw Error('Recording unavailable in the current scope.');
      const method=body.searchCall('trail_query',{session:recording.session_id,recording_index:recording.index_id,capture:'outline'},'full');
      const response=searchBody(browserResult(await callProject(project.id,'search.call',{selection,method})));
      if(!current())return;
      if(response.schema!=='airk.workbench.trail-query/1')throw Error('The trail read was unavailable.');
      const projected=turnActivityPage(turn,response.result as TrailPage);
      if(await api.scopeIdentity(selection)!==turn.receipt.read_scope_id)throw Error('The turn scope changed.');
      if(!current())return;
      const latest=(await api.read(address)).turn;
      if(!current())return;
      if(latest.receipt.read_scope_id!==turn.receipt.read_scope_id || latest.recording_address?.index_id!==recording.index_id || latest.recording_address?.session_id!==recording.session_id){
        setNotice('Recording is off or unavailable in the current scope.');return;
      }
      setSent(confirmedContext(packet,address,latest,liveScope));
      setPage(projected);setNotice(projected.rows.length || projected.notices.length?'':'No recorded activity for this turn.');
    })().catch(error=>{if(current())setNotice(error instanceof Error?error.message:'Recording unavailable.');});
    return ()=>{sequence.current++;};
  // The composer mounts a fresh read for each scope, turn and explicit status refresh.
  },[]);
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
  const pending=!page && !notice;
  const line = (id:string, witness:string, summary:string, revision?:string) =>
    <li key={id}><span class="wk-witness" data-witness={witness}>{witness}</span>
      <span class="wk-activity-summary" title={revision ? summary+' · '+revision : summary}>{summary}{revision && <code class="wk-event-revision" title={revision}> · {revision.slice(0,12)}</code>}</span></li>;
  return <section ref={block} class="wk-inline-activity" aria-label="Recorded tool activity" aria-busy={pending} data-turn-refresh={refresh}>
    <header><span class="wk-eyebrow">Tool activity</span>{controls}</header>
    {page?.notices.map((entry,n)=><small key={n}>{entry}</small>)}
    <ul>{sent && line('context-sent','Workbench',sent)}
      {page?.rows.map(row=>line(row.id,row.witness,[row.summary,...row.gaps].join(' · '),row.revision))}</ul>
    {(notice || pending) && <p role="status">{notice || 'Reading recorded activity…'}</p>}
  </section>;
}
