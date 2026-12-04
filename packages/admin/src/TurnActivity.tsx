// SPDX-License-Identifier: Apache-2.0
import { h, type ComponentChildren } from 'preact';
import { useEffect, useLayoutEffect, useRef, useState } from 'preact/hooks';
import type { BrowserTurnAddress } from '../../contracts-gen/i3';
import type { TrailPage } from '../../contracts-gen/workbench_reads';
import { recordedActivity, useActivityViewport, confirmedContext, turnActivityPage, type FrozenContext } from '../../ui/src/workbench/turnActivity';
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
  const block=useActivityViewport({useRef,useLayoutEffect},refresh,page,notice);
  return recordedActivity((tag,attrs,...children)=>h(tag,attrs,...children),{ref:block,refresh,controls,page,notice,sent});
}
