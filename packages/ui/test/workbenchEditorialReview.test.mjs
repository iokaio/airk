// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
import test from 'node:test';

const { build } = createRequire(new URL('../../admin/package.json',import.meta.url))('esbuild');
const output = await build({entryPoints:[fileURLToPath(new URL('../src/workbench/editorialReview.ts',import.meta.url))],
  bundle:true,platform:'node',format:'esm',write:false});
const {blankReview,editorialComponents,reviewNote,reviewStatus} = await import('data:text/javascript;base64,'+Buffer.from(output.outputFiles[0].contents).toString('base64'));
const h=(tag,props,...children)=>({tag,props,children});
const {Review,ConversationMessage}=editorialComponents(h);

test('a recommendation retains both remedies and work, the named owner, the open approval and cited revision',()=>{
  const draft={...blankReview,subject:'Which contract applies?',firstTitle:'Use existing rule',firstText:'Filter marked rows.',
    firstWork:'Patch and retest.',secondTitle:'Change the rule',secondText:'Keep every row.',secondWork:'Update documentation.',
    owner:'Product owner',rationale:'Owner response pending.',revisions:'writer · hash A'};
  assert.equal(reviewNote('architecture',draft),[
    'Which contract applies?','Recommendation · Use existing rule','Filter marked rows.','Patch and retest.',
    'Alternative · Change the rule','Keep every row.','Update documentation.','Decision owner · Product owner','Owner response pending.','writer · hash A',
  ].join('\n\n'));
});

test('wording drafts show the current text, replacement and evidence note as separate blocks',()=>{
  const tree=Review({flow:'wording',step:'draft',draft:{...blankReview,firstText:'Every format',secondText:'The contract for this format',rationale:'Other formats remain open'}});
  const blocks=tree.children[2].children;
  assert.deepEqual(blocks.map(block=>block.children.slice(0,2).map(child=>child.children[0])),[
    ['Current wording','Every format'],['Proposed wording','The contract for this format']]);
  assert.equal(tree.children[3].children.at(-1).children[0],'Other formats remain open');
});

test('the reply log contains exactly the native output and labels the speaker separately',()=>{
  const [speaker,log]=ConversationMessage('assistant','Two\nlines of observed output','Agent A').children;
  assert.deepEqual(speaker.children,['Agent A · agent statement']);
  assert.equal(log.props.role,'log');
  assert.deepEqual(log.children,['Two\nlines of observed output']);
});

const activityBuild=await build({entryPoints:[fileURLToPath(new URL('../src/workbench/turnActivity.ts',import.meta.url))],
  bundle:true,platform:'node',format:'esm',write:false});
const {activityProblems,joinTrailPages,turnState,turnActivityPage,confirmedContext,freezeContext,recordedActivity}=await import('data:text/javascript;base64,'+Buffer.from(activityBuild.outputFiles[0].contents).toString('base64'));
test('turn activity shows only its bound click and keeps the witness separate from the result',()=>{
  const turn={recording_address:{index_id:'index-a',session_id:'session-a'},receipt:{click_id:'click-a'}};
  const row={id:'event-a',index_id:'index-a',session_id:'session-a',turn_id:'click-a',gaps:[],witness:{kind:'typed_receipt'},
    event:{kind:'test_receipt',runner:'cargo',counts:{passed:6,failed:0,ignored:0}}};
  const wrap=row=>({disclosed_capture:'outline',row});
  const page={...turn.recording_address,disclosed_capture:'outline',status:'found',recording:'on',gaps:[],
    events:[wrap(row),wrap({...row,id:'foreign-event',turn_id:'another-click'})]};
  assert.deepEqual(turnActivityPage(turn,page).rows,[{id:'event-a',witness:'Typed receipt',summary:'cargo · 6 passed, 0 failed, 0 ignored',gaps:[]}]);
  const mcp = {...row,witness:{kind:'workbench_host'},event:{kind:'mcp_read',tool:'find_code',
    citations:[{source_relative_path:'docs/contract.md'}]}};
  assert.deepEqual(turnActivityPage(turn,{...page,events:[wrap(mcp)]}).rows,[
    {id:'event-a',witness:'Workbench',summary:'AIRK · find_code · docs/contract.md',files:'docs/contract.md',gaps:[]},
  ]);
  const refused = {...mcp,event:{kind:'mcp_read',tool:'invented_tool',citations:[],
    outcome:{kind:'refused',reason:'unknown_tool'}}};
  assert.deepEqual(turnActivityPage(turn,{...page,events:[wrap(refused)]}).rows,[
    {id:'event-a',witness:'Workbench',summary:'AIRK · invented_tool',gaps:[],problem:'Refused'},
  ]);
  const expired = {...mcp, id:'expired-decision', event:{kind:'agent_decision',decision_id:'decision-a',
    decision:{stage:'resolved',answer:null,outcome:'expired'}}};
  assert.deepEqual(turnActivityPage(turn,{...page,events:[wrap(refused),wrap(expired)]}).rows,[
    {id:'event-a',witness:'Workbench',summary:'AIRK · invented_tool',gaps:[],problem:'Refused'},
    {id:'expired-decision',witness:'Workbench',summary:'Agent decision decision-a · No answer · expired',gaps:[]},
  ]);
  const retained = {...page, events:[{...wrap(row), snapshot_status:'changed'}]};
  assert.deepEqual(turnActivityPage(turn,retained).rows,[{id:'event-a',witness:'Typed receipt',
    summary:'cargo · 6 passed, 0 failed, 0 ignored',gaps:['May be out of date']}]);
  const narrowed = { ...page, write_folder_outside_project: true, events: [page.events[1]],
    unavailable: [{ sequence: 3, turn_id: 'click-a', reason: 'out_of_scope' },
      { sequence: 5, turn_id: 'another-click', reason: 'missing' }] };
  assert.deepEqual(turnActivityPage(turn, narrowed), { rows: [], notices: [
    'Write folder is outside the indexed project', 'Activity 3 unavailable · out of scope',
  ] });
  assert.deepEqual(turnActivityPage(turn,{...page,recording:'off'}),{rows:[],notices:['Activity recording is off.']});
  assert.throws(()=>turnActivityPage({...turn,recording_address:undefined},page),/unavailable/);
  assert.throws(()=>turnActivityPage(turn,{...page,session_id:'forged'}),/unavailable/);
  assert.throws(()=>turnActivityPage(turn,{...page,events:[wrap({...row,index_id:'foreign-index'})]}),/unavailable/);
  assert.throws(()=>turnActivityPage(turn,{...page,events:[wrap({...row,turn_id:'another-click'})]}),/unavailable/);
  for(const [kind,label] of [['completed','Completed'],['cancelled','Stopped'],['failed','Failed'],['refused','Refused']]){
    assert.equal(turnState({phase:'terminal',terminal_kind:kind}),label);
  }
});

test('ACP turns show unconfirmed delivery after startup and before agent activity',()=>{
  for (const adapter_id of ['agy','grok','copilot']) {
    const turn={phase:'admitted',receipt:{adapter_id},vendor_session_id:null};
    assert.equal(turnState(turn),adapter_id==='agy'?'Starting Antigravity...':'Starting');
    const ready={...turn,vendor_session_id:'ready'};
    assert.equal(turnState(ready),'Waiting for agent · delivery unconfirmed');
    assert.equal(turnState({...ready,phase:'acknowledged'}),'Message received');
    assert.equal(turnState({...ready,phase:'terminal',terminal_kind:'refused'}),'Refused');
  }
});

test('decision chips require a complete review and preserve explicit open follow-ups',()=>{
  assert.equal(reviewStatus('wording','decision',false,false),undefined);
  assert.equal(reviewStatus('wording','draft',true,false),undefined);
  assert.equal(reviewStatus('architecture','decision',true,true),'Awaiting owner');
  assert.equal(reviewStatus('wording','decision',true,false),'Ready for editorial approval');
  assert.equal(reviewStatus('wording','decision',true,true),'Wording accepted');
  const draft={...blankReview,openIssue:'Archive'};
  assert.ok(reviewNote('wording',draft).includes('Open follow-up · Archive'));
  const card=Review({flow:'wording',step:'decision',draft});
  assert.ok(JSON.stringify(card).includes('Archive open'));
  assert.ok(!JSON.stringify(Review({flow:'wording',step:'decision',draft:blankReview})).includes('Archive open'));
});

test('the packet summary requires the acknowledged click, exact frozen bytes, packet and live scope',()=>{
  const address={click_id:'click-a',conversation_id:'conv-a',owner_generation:'owner-a'};
  const source={origin:{index_id:'i',source_root_id:'r',source_relative_path:'docs/contract.docx',publication:{token:'revision'}},
    lines:null,text:'A frozen excerpt. This is not the title.'};
  const bytes=JSON.stringify({schema:'airk.workbench.attachment/1',items:[source]});
  const preview={...address,outcome:{status:'ready',attachment_utf8:bytes,receipt:{
    included_item_ids:['chosen'],omissions:[{item_id:'removed'}],packet_id:'p',packet_sha256:'bound-digest'}}};
  const packet=freezeContext(preview,address);
  const receipt={...address,owner_id:address.owner_generation,packet_id:'p',packet_sha256:'bound-digest',read_scope_id:'live'};
  const turn={receipt,phase:'terminal',terminal_kind:'completed'};
  const visible=(override={},scope='live',at=address)=>confirmedContext(packet,at,{...turn,...override},scope);
  assert.equal(visible(),'Sent with this turn · 1 item · contract.docx (from the packet receipt)');
  assert.equal(visible({phase:'acknowledged'}),'Sent with this turn · 1 item · contract.docx (from the packet receipt)');
  assert.equal(freezeContext({...preview,outcome:{status:'blocked'}},address),undefined);
  for(const phase of ['admitted','uncertain']) assert.equal(visible({phase}),undefined);
  for(const terminal_kind of ['refused','failed','cancelled']) assert.equal(visible({terminal_kind}),undefined);
  assert.equal(visible({},'narrowed'),undefined);
  for(const key of ['packet_id','packet_sha256','conversation_id','click_id','owner_id']){
    assert.equal(visible({receipt:{...receipt,[key]:'other'}}),undefined);
  }
  assert.equal(visible({},'live',{...address,owner_generation:'other'}),undefined);
  assert.equal(confirmedContext(undefined,address,turn,'live'),undefined);
  const nothing=freezeContext({...preview,outcome:{...preview.outcome,attachment_utf8:'',receipt:{
    ...preview.outcome.receipt,included_item_ids:[]}}},address);
  assert.equal(confirmedContext(nothing,address,turn,'live'),'Sent with this turn · 0 items (from the packet receipt)');
});

test('the sent packet receipt is outside recorded rows, including empty or withheld pages',()=>{
  const h=(tag,props,...children)=>({tag,props,children});
  const sent='Sent with this turn · 0 items (from the packet receipt)';
  const render=(rows,summary)=>recordedActivity(h,{refresh:'1',page:{rows,notices:[]},sent:summary});
  const empty=render([],sent);
  assert.equal(empty.children.find(node=>node?.props?.['aria-label']==='Sent packet receipt').children[0],sent);
  assert.ok(empty.children.some(node=>node?.children?.includes('No recorded activity')));
  assert.ok(!empty.children.some(node=>node?.tag==='ul'));
  const row={id:'a',witness:'Client reported',summary:'Command started',gaps:[]};
  const list=render([row],sent).children.find(node=>node?.tag==='ul');
  assert.equal(list.children.length,1);
  assert.ok(!JSON.stringify(list).includes(sent));
  assert.ok(!render([row],undefined).children.some(node=>node?.props?.['aria-label']==='Sent packet receipt'));
});

test('unavailable revisions appear once and known publications remain on their own activity rows',()=>{
  const turn={recording_address:{index_id:'index-a',session_id:'session-a'},receipt:{click_id:'click-a'}};
  const row={index_id:'index-a',session_id:'session-a',turn_id:'click-a',witness:{kind:'workbench_host'},
    event:{kind:'command_launch'},publication:null,gaps:[{kind:'revision_unavailable'},{kind:'capture_truncated'}]};
  const event=(id,publication=null)=>({disclosed_capture:'outline',row:{...row,id,publication}});
  const page={...turn.recording_address,disclosed_capture:'outline',status:'found',recording:'on',gaps:[],
    events:[event('a'),event('b')]};
  const absent=turnActivityPage(turn,page);
  assert.deepEqual(absent.notices,['Revision unavailable for this turn']);
  assert.deepEqual(absent.rows.map(item=>item.gaps),[['capture truncated'],['capture truncated']]);
  const mixed=turnActivityPage(turn,{...page,events:[event('a','revision-123456'),event('b')]});
  assert.equal(mixed.rows[0].revision,'revision-123456');
  assert.deepEqual(mixed.notices,['Some revisions are unavailable']);
});

test('joined trail pages keep every event once, and a running turn may have none yet', () => {
  const address = { index_id: 'index-a', session_id: 'session-a' };
  const turn = { phase: 'streaming', recording_address: address, receipt: { click_id: 'click-a' } };
  const event = (id, turn_id, value) => ({ disclosed_capture: 'outline', row: { ...address, id, turn_id, gaps: [], publication: 'revision-1', witness: { kind: 'workbench_host' }, event: value } });
  const page = (events, gaps = []) => ({ ...address, disclosed_capture: 'outline', status: 'found', recording: 'on', gaps, events, next_cursor: 'more' });
  const earlier = page([event('a', 'click-0', { kind: 'command_launch' })], [{ kind: 'queue_dropped' }]);
  assert.deepEqual(turnActivityPage(turn, joinTrailPages(turn, [earlier])), { rows: [], notices: ['queue dropped'] });
  assert.throws(() => turnActivityPage({ ...turn, phase: 'terminal' }, joinTrailPages({ ...turn, phase: 'terminal' }, [earlier])), /Recording unavailable for this turn/);

  const later = page([
    event('b', 'click-a', { kind: 'command_exit', termination: { kind: 'exit', code: 0 } }),
    event('c', 'click-a', { kind: 'command_exit', termination: { kind: 'exit', code: 2 } }),
    event('d', 'click-a', { kind: 'command_exit', termination: { kind: 'timeout' } }),
    event('e', 'click-a', { kind: 'command_exit', termination: { kind: 'cancellation' } }),
    event('f', 'click-a', { kind: 'output_assertion', outcome: 'failed', output: { source_relative_path: 'out.csv' } }),
    event('g', 'click-a', { kind: 'test_receipt', runner: 'cargo', counts: { passed: 1, failed: 3, ignored: 0 } }),
    event('h', 'click-a', { kind: 'mcp_read', tool: 'airk_search', citations: [], outcome: { kind: 'refused' } }),
  ], [{ kind: 'queue_dropped' }]);
  const joined = turnActivityPage(turn, joinTrailPages(turn, [earlier, later]));
  assert.deepEqual(joined.notices, ['queue dropped']);
  assert.deepEqual(joined.rows.map(row => [row.id, row.problem]),
    [['b', undefined], ['c', 'Failed'], ['d', 'Failed'], ['e', undefined], ['f', 'Failed'], ['g', 'Failed'], ['h', 'Refused']]);
  assert.equal(activityProblems(joined.rows), '1 refused · 4 failed');
  assert.equal(activityProblems(joined.rows.slice(0, 1)), '');
  assert.throws(() => joinTrailPages(turn, [earlier, { ...later, session_id: 'session-b' }]), /Recording unavailable/);
});

test('turn activity refuses a private case witness attributed to its click', () => {
  const recording_address = { index_id: 'index-a', session_id: 'session-a' };
  const turn = { recording_address, receipt: { click_id: 'click-a' } };
  const row = {
    ...recording_address, id: 'case-a', turn_id: 'click-a', gaps: [],
    witness: { kind: 'workbench_host' }, event: { kind: 'case_witness' },
  };
  const page = {
    ...recording_address, disclosed_capture: 'outline', status: 'found', recording: 'on', gaps: [],
    events: [{ row, disclosed_capture: 'outline' }],
  };
  assert.throws(() => turnActivityPage(turn, page), {
    message: 'The trail returned an unrecognized activity.',
  });
});


const runBuild=await build({entryPoints:[fileURLToPath(new URL('../src/workbench/runReview.ts',import.meta.url))],bundle:true,platform:'node',format:'esm',write:false});
const {logAttribution,worksheetCheck,worksheetPassages,reportRoot,activityExcerpt}=await import('data:text/javascript;base64,'+Buffer.from(runBuild.outputFiles[0].contents).toString('base64'));
test('an indexed log needs a client report naming the same path and file digest together for client attribution',()=>{
  const file='reviews/test-run.txt', digest='a'.repeat(64);
  const log={sourceHash:digest,evidence:{origin:{index_id:'i',source_root_id:'r',source_relative_path:file}}};
  const withText=text=>logAttribution(log,{text,root:{index:'i',root:'r'}});
  assert.equal(withText('Run log: '+file+' · SHA-256 '+digest),'Client reported');
  for(const text of [file,digest,file+'\nAnother file · '+digest,'old/'+file+' '+digest,file+' '+digest+'0',
    'I did not run this log: '+file+' · SHA-256 '+digest, 'Run log: '+file+' · SHA-256 '+digest+' was supplied by another process']){
    assert.equal(withText(text),'Indexed source');
  }
  assert.equal(logAttribution({...log,sourceHash:undefined},{text:file+' '+digest}),'Indexed source');
  assert.equal(logAttribution(log),'Indexed source');
  assert.equal(logAttribution(log,{text:file+' '+digest,root:{index:'other',root:'r'}}),'Indexed source');
});
test('finding a sentinel can prove inclusion, while a selected passage cannot prove its absence from the output',()=>{
  const text=['BLUE HARBOR appears.','AMBER LANTERN appears.'];
  assert.equal(worksheetCheck(text,'BLUE HARBOR','present').state,'Passed');
  assert.equal(worksheetCheck(text,'AMBER LANTERN','absent').state,'Failed');
  for(const expectation of ['present','absent'])assert.equal(worksheetCheck(text,'OTHER',expectation).state,'Unverified');
  assert.equal(worksheetCheck(text,'','present').state,'Unverified');
});


test('a report names a root only for a single matching live working directory',()=>{
  const member={id:'i',roots:[{id:'r',path:'C:\\Fixture',missing:false}]};
  assert.deepEqual(reportRoot([member],'c:/fixture'),{index:'i',root:'r'});
  assert.equal(reportRoot([member,{...member,id:'j'}],'C:/Fixture'),undefined);
  assert.equal(reportRoot([member],'C:/Elsewhere'),undefined);
});
test('worksheet excerpts keep the same indexed root, file and publication',()=>{
  const origin={index_id:'i',source_root_id:'root',source_relative_path:'output.docx',publication:{token:'old'}};
  const item=(change={},removed=false)=>({evidence:{origin:{...origin,...change},removed}});
  const first=item(),second=item();
  assert.deepEqual(worksheetPassages(first,[first,second,item({publication:{token:'new'}}),item({source_root_id:'other'}),
    item({index_id:'other'}),item({source_relative_path:'other.docx'}),item({},true)]),[first,second]);
});

test('recorded activity keeps the actual command, exit, reported read and missing observations in view',()=>{
  const log=['# Earlier run','Command: export sample.','Exit status: 0.','Client reported a read of out/sample.docx.',
    'Agent statement: The strings match.','Sentinel observations attached: none.'];
  assert.equal(activityExcerpt(log.join('\n')),[log[1],log[2],log[3],log[5]].join('\n'));
  assert.equal(activityExcerpt('Unstructured log\nwith two lines'),'Unstructured log\nwith two lines');
});
test('an assistant digest keeps its complete mixed-case value available for inspection',()=>{
  const digest='aBc12345'.repeat(8), sentence='Checked '+digest+'; keep the record.';
  const [,content]=ConversationMessage('assistant',sentence,'Agent A').children;
  assert.deepEqual(content.children,['Checked ',{tag:'code',props:{title:digest,tabIndex:0},children:['aBc12345aBc1…']},'; keep the record.']);
  assert.equal(ConversationMessage('user',sentence,'').children[1].children[0],sentence);
});
