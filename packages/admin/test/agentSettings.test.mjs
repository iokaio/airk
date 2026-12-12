// SPDX-License-Identifier: Apache-2.0
// The Admin agent settings page over a scripted service. The fake service is test code written from the
// documented behavior of agent_assist/settings.rs (revision check, per-key restore, restore all, section
// removal); it is not the Rust owner, so this proves the page's requests and presentation, not the service.
import assert from 'node:assert/strict';
import test from 'node:test';
import {readFile} from 'node:fs/promises';
import {fileURLToPath} from 'node:url';
import {build} from 'esbuild';
const root=fileURLToPath(new URL('../',import.meta.url));
const table=JSON.parse(await readFile(new URL('../../../fixtures/split/i3/admin_operations.json',import.meta.url),'utf8')).operations;
const bundle=await build({absWorkingDir:root,stdin:{contents:`export * from './src/settingsWorkspace';export {SettingsPage,groupsOf} from './src/settings';export {OPS,body} from './src/operations';`,resolveDir:root,sourcefile:'agent-settings-test.ts'},bundle:true,write:false,platform:'node',format:'esm',jsx:'automatic',jsxImportSource:'preact',plugins:[{name:'component-callback-seams',setup(plugin){
plugin.onResolve({filter:/^preact\/hooks$/},()=>({path:'hooks',namespace:'settings-test'}));
plugin.onLoad({filter:/^hooks$/,namespace:'settings-test'},()=>({contents:`export function useState(initial){return [initial,()=>{}];}export function useRef(initial){return {current:initial};}export function useEffect(){}export function useContext(){return true;}`}));
plugin.onResolve({filter:/^\.\/session$/},()=>({path:'session',namespace:'settings-test'}));
plugin.onLoad({filter:/^session$/,namespace:'settings-test'},()=>({contents:'export const currentSession=()=>({});export const onSessionChange=()=>()=>{};export const dropSession=()=>{};'}));
}}]});
const {createSettingsWorkspace,checkDraft,planChanges,profileSectionOf,settingsDocumentOf,SettingsPage,groupsOf,OPS,body}=await import(`data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].contents).toString('base64')}`);

// ---- the fake service -------------------------------------------------------------------------------
const SPECS=[
 {key:'profile.active',group:'Settings',description:'The profile applied when a session names none.',kind:'text',default:'',max_length:64,global_only:true},
 {key:'trace.level',group:'Settings',description:'Hook trace log.',kind:'choice',default:'off',choices:['off','summary','full'],global_only:true},
 {key:'trace.label',group:'Settings',description:'A free-text label.',kind:'text',default:'',max_length:128,global_only:false},
 {key:'hooks.events.sessionStart',group:'Hooks',description:'Answer the session-start event.',kind:'boolean',default:true,global_only:false},
 {key:'hooks.deadlineMs.start',group:'Hook deadlines',description:'Session or sub-agent start deadline.',kind:'integer',default:5000,minimum:50,maximum:60000,global_only:false},
 {key:'model.blendWeight',group:'Local model',description:'The model share when order is blend.',kind:'number',default:0.5,minimum:0,maximum:1,global_only:false},
 {key:'model.order',group:'Local model',description:'replace or blend.',kind:'choice',default:'replace',choices:['replace','blend'],global_only:false},
 {key:'map.entryNames',group:'Session map',description:'File stems that mark an entry point.',kind:'words',default:['main','lib'],max_items:4,max_length:8,global_only:false},
];
function fakeService(){
 const state={revision:'0123456789abcdef',global:{},sections:{},problems:[],exists:true};
 const calls=[];
 const document=section=>{
  const stored=section===''?state.global:(state.sections[section]??{});
  return {schema:'airk.agent.settings/1',path:'C:/Users/example/AppData/Local/airk/agent-settings.json',exists:state.exists,revision:state.revision,section,digest:'fedcba9876543210',
   entries:SPECS.map(spec=>({...spec,value:spec.key in stored?stored[spec.key]:(section!==''&&!spec.global_only&&spec.key in state.global?state.global[spec.key]:spec.default),stored:spec.key in stored})),
   sections:Object.keys(state.sections).sort().map(name=>({name,kind:'profile',values:state.sections[name]})),problems:state.problems};
 };
 const ok=result=>({kind:'ok',status:200,envelope:{schema:'airk-admin/1',ok:true,operation:'x',result}});
 const refuse=code=>({kind:'failed',status:422,envelope:{schema:'airk-admin/1',ok:false,error:{code,class:'refused',retryable:false,native:{status:'failure',code}}}});
 const service={state,calls,document,bump(){state.revision='ffffffffffffffff';},
  replies:[],
  async run(operation,request){
   calls.push({operation,body:structuredClone(request)});
   if(service.replies.length)return service.replies.shift()(operation,request);
   if(operation==='agents.settings')return ok({status:'agent_settings',document:document(request.agent_settings.section)});
   assert.equal(operation,'agents.settings_apply');
   const apply=request.agent_settings_apply.request;
   if(apply.expected_revision!==state.revision)return refuse('settings_revision_changed');
   const section=apply.section??'';
   if(apply.remove_section)delete state.sections[section];
   else{
    const values=section===''?state.global:(state.sections[section]??={});
    if(apply.restore_all)for(const key of Object.keys(values))delete values[key];
    for(const change of apply.changes??[]){
     if(!SPECS.some(spec=>spec.key===change.key))return refuse('settings_unknown_key');
     if(Object.hasOwn(change,'value'))values[change.key]=change.value;else delete values[change.key];
    }
   }
   state.revision=`${(Number.parseInt(state.revision.slice(0,8),16)+1).toString(16).padStart(8,'0')}${state.revision.slice(8)}`;
   return ok({status:'agent_settings',document:document(section)});
  }};
 return service;
}
function workspace(service=fakeService()){
 let changes=0;
 const owner=createSettingsWorkspace({run:(operation,request)=>service.run(operation,request),changed:()=>{changes++;}});
 return {owner,service,changes:()=>changes};
}

// ---- reading vnodes ---------------------------------------------------------------------------------
function expand(node){
 if(node==null||typeof node==='boolean')return [];
 if(typeof node==='string'||typeof node==='number')return [String(node)];
 if(Array.isArray(node))return node.flatMap(expand);
 if(typeof node.type==='function')return expand(node.type({...node.props}));
 return [{tag:node.type,props:node.props,children:expand(node.props.children)}];
}
const text=tree=>(Array.isArray(tree)?tree:[tree]).map(node=>typeof node==='string'?node:text(node.children)).join('');
function all(tree,predicate,found=[]){for(const node of Array.isArray(tree)?tree:[tree]){if(typeof node==='string')continue;if(predicate(node))found.push(node);all(node.children,predicate,found);}return found;}
const page=(w)=>expand(SettingsPage({view:w.owner.view(),owner:w.owner}));
const button=(tree,label)=>{const found=all(tree,node=>node.tag==='button'&&text(node).trim()===label);assert.equal(found.length,1,`one button ${label}, found ${found.length}`);return found[0];};
const row=(tree,key)=>{const found=all(tree,node=>node.props?.['data-key']===key);assert.equal(found.length,1,`row ${key}`);return found[0];};
const control=(tree,key)=>all(row(tree,key),node=>['input','select'].includes(node.tag))[0];
const settle=()=>new Promise(resolve=>setImmediate(resolve));
const click=async node=>{assert.notEqual(node.props.disabled,true,'the button is enabled');node.props.onClick();await settle();};
const applies=service=>service.calls.filter(call=>call.operation==='agents.settings_apply');
const reads=service=>service.calls.filter(call=>call.operation==='agents.settings');

test('operation names are reviewed Admin rows, a read and a natural mutation',()=>{
 const find=name=>table.find(row=>row.operation===name);
 assert.deepEqual([OPS.agentsSettings,OPS.agentsSettingsApply],['agents.settings','agents.settings_apply']);
 assert.equal(find('agents.settings').effect,'read');assert.ok(find('agents.settings').surfaces.includes('admin'));
 assert.equal(find('agents.settings_apply').effect,'mutation');assert.equal(find('agents.settings_apply').idempotency,'natural');assert.ok(find('agents.settings_apply').surfaces.includes('admin'));
 assert.equal(find('agents.settings_apply').request_key,undefined,'natural rows are sent bare, not through a review token');
 assert.deepEqual(body.agentSettings('[profile:small]'),{agent_settings:{section:'[profile:small]'}});
 assert.deepEqual(body.agentSettingsApply({expected_revision:'r',section:'',restore_all:true}),{agent_settings_apply:{request:{expected_revision:'r',section:'',restore_all:true}}});
});

test('opening names the settings file and keeps exact diagnostics within Technical details',async()=>{
 const w=workspace();w.service.state.problems=[{section:'[profile:small]',key:'hooks.deadlineMs.start',code:'invalid_value',detail:'must be from 50 to 60000'},
 {section:'[repository:C:/Reports]',key:'hooks.events.sessionStart',code:'invalid_value',detail:'expected true or false'}];
 await w.owner.read('');
 assert.deepEqual(w.service.calls,[{operation:'agents.settings',body:{agent_settings:{section:''}}}]);
 const tree=page(w);
 assert.match(text(tree),/C:\/Users\/example\/AppData\/Local\/airk\/agent-settings.json/);
 const details=all(tree,node=>node.tag==='details'&&node.props.class==='airk-technical-details');
 assert.equal(details.length,1);
 for(const expected of ['fedcba9876543210','0123456789abcdef','[profile:small]','hooks.deadlineMs.start','invalid_value','must be from 50 to 60000'])assert.ok(text(details).includes(expected),expected);
 const alert=text(all(tree,node=>node.props?.role==='alert'));
 assert.match(alert,/AIRK could not use 2 saved settings/);
 assert.match(alert,/Session or sub-agent start deadline.*Profile small.*outside the allowed range.*50–60,000 ms/);
 assert.match(alert,/Answer the session-start event.*Repository C:\/Reports.*Choose On or Off/);
 assert.doesNotMatch(alert,/hooks\.deadlineMs|invalid_value/);
 assert.deepEqual(w.service.calls.filter(call=>call.operation!=='agents.settings'),[]);
});

test('every kind renders an input suited to it, groups keep document order, and the default and marker show',async()=>{
 const w=workspace();w.service.state.global['hooks.deadlineMs.start']=1000;await w.owner.read('');
 const tree=page(w);
 assert.deepEqual(groupsOf(w.owner.view().document.entries).map(group=>group.group),['Settings','Hooks','Hook deadlines','Local model','Session map']);
 assert.deepEqual(all(tree,node=>node.tag==='section'&&node.props?.class==='panel').map(node=>text(node.children[0])),['Settings file','Section','Changes','Settings','Hooks','Hook deadlines','Local model','Session map']);
 const boolean=control(tree,'hooks.events.sessionStart');assert.equal(boolean.props.type,'checkbox');assert.equal(boolean.props.checked,true);
 const integer=control(tree,'hooks.deadlineMs.start');assert.equal(integer.props.type,'number');assert.equal(integer.props.min,50);assert.equal(integer.props.max,60000);assert.equal(integer.props.step,1);assert.equal(integer.props.value,'1000');
 const number=control(tree,'model.blendWeight');assert.equal(number.props.type,'number');assert.equal(number.props.step,'any');assert.equal(number.props.min,0);assert.equal(number.props.max,1);
 const choice=control(tree,'model.order');assert.equal(choice.tag,'select');assert.deepEqual(all(choice,node=>node.tag==='option').map(node=>node.props.value),['replace','blend']);assert.equal(choice.props.value,'replace');
 const free=control(tree,'trace.label');assert.equal(free.props.type,'text');assert.equal(free.props.maxLength,128);
 const words=control(tree,'map.entryNames');assert.equal(words.props.type,'text');assert.equal(words.props.value,'main, lib');
 assert.ok(text(row(tree,'hooks.deadlineMs.start')).includes('Default: 5,000 ms'));assert.ok(text(row(tree,'hooks.deadlineMs.start')).includes('Changed'));
 assert.ok(!text(row(tree,'model.order')).includes('Changed'),'a key at its default carries no marker');
 assert.ok(text(row(tree,'map.entryNames')).includes('Default: main, lib'));
 assert.equal(button(row(tree,'hooks.deadlineMs.start'),'Restore Default').props.disabled,false);
 assert.equal(button(row(tree,'model.order'),'Restore Default').props.disabled,true,'enabled only when stored');
});

test('a hostile description and key render as text with visible escapes, never as markup',async()=>{
 const w=workspace();await w.owner.read('');
 w.owner.view().document.entries[0].description='<img src=x onerror=alert(1)>\u202e';
 const tree=page(w);
 assert.equal(all(tree,node=>node.tag==='img').length,0);
 assert.ok(text(tree).includes('<img src=x onerror=alert(1)>'));assert.ok(text(tree).includes('<U+202E>'));
});

test('Restore Default sends exactly one change without a value, against the revision read',async()=>{
 const w=workspace();w.service.state.global['hooks.deadlineMs.start']=1000;w.service.state.global['model.order']='blend';await w.owner.read('');
 w.service.calls.length=0;
 await click(button(row(page(w),'hooks.deadlineMs.start'),'Restore Default'));
 const sent=applies(w.service);assert.equal(sent.length,1);
 assert.deepEqual(sent[0].body,{agent_settings_apply:{request:{expected_revision:'0123456789abcdef',section:'',changes:[{key:'hooks.deadlineMs.start'}]}}});
 assert.equal(Object.hasOwn(sent[0].body.agent_settings_apply.request.changes[0],'value'),false);
 assert.equal(w.owner.view().document.entries.find(entry=>entry.key==='hooks.deadlineMs.start').stored,false,'the page shows the re-read');
 assert.equal(w.owner.view().document.entries.find(entry=>entry.key==='model.order').stored,true,'other values are untouched');
 assert.equal(reads(w.service).length,1,'one re-read after the apply');
 assert.ok(text(page(w)).includes('Restored the default for this setting. Session or sub-agent start deadline.'));
});

test('Apply changes sends one apply with every changed key and the revision read; unchanged and invalid edits are not sent',async()=>{
 const w=workspace();await w.owner.read('');w.service.calls.length=0;
 w.owner.edit('hooks.events.sessionStart',false);
 w.owner.edit('hooks.deadlineMs.start','7000');
 w.owner.edit('model.blendWeight','0.25');
 w.owner.edit('model.order','blend');
 w.owner.edit('trace.label','run 7');
 w.owner.edit('map.entryNames','main, lib,  app ,');
 w.owner.edit('hooks.deadlineMs.start','7000');
 w.owner.edit('trace.level','full'); // global-only keys are editable in the global part
 assert.deepEqual(w.service.calls,[],'edits are local until Apply');
 assert.ok(text(page(w)).includes('7 unsaved changes.'));
 await click(button(page(w),'Apply changes'));
 const sent=applies(w.service);assert.equal(sent.length,1);
 const request=sent[0].body.agent_settings_apply.request;
 assert.equal(request.expected_revision,'0123456789abcdef');assert.equal(request.section,'');
 assert.deepEqual(Object.fromEntries(request.changes.map(change=>[change.key,change.value])),{
  'hooks.events.sessionStart':false,'hooks.deadlineMs.start':7000,'model.blendWeight':0.25,'model.order':'blend','trace.label':'run 7','map.entryNames':['main','lib','app'],'trace.level':'full'});
 assert.equal(request.changes.length,7);
 assert.equal(w.owner.view().plan.changes.length,0,'edits are used up by a successful apply');
 assert.ok(text(page(w)).includes('Applied 7 changes.'));
 assert.equal(reads(w.service).length,1);
});

test('an edit equal to the value in force is no change, and Discard drops local edits without any request',async()=>{
 const w=workspace();await w.owner.read('');w.service.calls.length=0;
 w.owner.edit('hooks.deadlineMs.start','5000');
 assert.equal(w.owner.view().plan.changes.length,0);assert.equal(button(page(w),'Apply changes').props.disabled,true);
 w.owner.edit('model.order','blend');assert.equal(w.owner.view().plan.changes.length,1);
 button(page(w),'Discard edits').props.onClick();
 assert.equal(w.owner.view().plan.changes.length,0);assert.deepEqual(w.service.calls,[]);
});

test('out-of-range and malformed edits are invalid in the browser first, shown per field, and never sent',async()=>{
 const w=workspace();await w.owner.read('');w.service.calls.length=0;
 w.owner.edit('hooks.deadlineMs.start','49');w.owner.edit('model.blendWeight','1.5');w.owner.edit('trace.label','x'.repeat(129));w.owner.edit('map.entryNames','a b, c');w.owner.edit('model.order','sideways');
 const view=w.owner.view();
 assert.deepEqual(view.plan.invalid.map(entry=>entry.key).sort(),['hooks.deadlineMs.start','map.entryNames','model.blendWeight','model.order','trace.label']);
 const tree=page(w);
 assert.equal(button(tree,'Apply changes').props.disabled,true);
 assert.ok(text(row(tree,'hooks.deadlineMs.start')).includes('Invalid: must be from 50 to 60000'));
 assert.ok(text(row(tree,'model.blendWeight')).includes('Invalid: must be from 0 to 1'));
 assert.equal(control(tree,'hooks.deadlineMs.start').props['aria-invalid'],true);
 const invalid=text(all(tree,node=>node.tag==='ul'&&node.props.role==='alert'));
 for(const label of ['Session or sub-agent start deadline','The model share','File stems','A free-text label']) assert.ok(invalid.includes(label),label);
 assert.doesNotMatch(invalid,/trace\.label|hooks\.deadlineMs/);
 await w.owner.apply();
 assert.deepEqual(w.service.calls,[],'nothing is sent while any edit is invalid');
 w.owner.discard();
});

test('checkDraft covers every kind and boundary',()=>{
 const entry=(extra)=>({key:'k',group:'g',description:'',default:null,value:null,stored:false,global_only:false,...extra});
 const integer=entry({kind:'integer',minimum:50,maximum:60000});
 for(const [input,ok] of [['50',true],['60000',true],['49',false],['60001',false],['5e3',false],['12.5',false],['',false],['abc',false],[' 70 ',true],['9007199254740993',false]])assert.equal(checkDraft(integer,input).ok,ok,`integer ${input}`);
 assert.equal(checkDraft(integer,'70').value,70);
 const number=entry({kind:'number',minimum:0,maximum:1});
 for(const [input,ok] of [['0',true],['1',true],['0.5',true],['.5',true],['1.0000001',false],['-0.1',false],['NaN',false],['Infinity',false],['0x10',false],['',false]])assert.equal(checkDraft(number,input).ok,ok,`number ${input}`);
 const choice=entry({kind:'choice',choices:['a','b']});
 assert.equal(checkDraft(choice,'a').ok,true);assert.equal(checkDraft(choice,'c').ok,false);
 const free=entry({kind:'text',max_length:4});
 assert.equal(checkDraft(free,'abcd').ok,true);assert.equal(checkDraft(free,'abcde').ok,false);assert.equal(checkDraft(free,'ab\u0007').ok,false);assert.equal(checkDraft(free,'\u00e9\u00e9\u00e9').ok,false,'the limit is in bytes');assert.equal(checkDraft(free,'\u00e9\u00e9').ok,true);
 const words=entry({kind:'words',max_items:2,max_length:3});
 assert.deepEqual(checkDraft(words,'a, b').value,['a','b']);assert.deepEqual(checkDraft(words,'').value,[]);assert.equal(checkDraft(words,'a,b,c').ok,false);assert.equal(checkDraft(words,'abcd').ok,false);assert.equal(checkDraft(words,'a b').ok,false);
 assert.equal(checkDraft(entry({kind:'boolean'}),true).ok,true);
 assert.equal(checkDraft(entry({kind:'mystery'}),'x').ok,false);
});

test('Restore All Defaults needs a confirm step, then sends restore_all with no changes',async()=>{
 const w=workspace();w.service.state.global['model.order']='blend';await w.owner.read('');w.service.calls.length=0;
 w.owner.edit('trace.label','keep?');
 button(page(w),'Restore All Defaults').props.onClick();
 assert.deepEqual(w.service.calls,[],'asking sends nothing');
 let tree=page(w);assert.ok(text(tree).includes('Restore every value of the global part to its default?'));
 button(tree,'Cancel').props.onClick();assert.deepEqual(w.service.calls,[]);assert.equal(w.owner.view().review,null);
 button(page(w),'Restore All Defaults').props.onClick();
 await click(button(page(w),'Confirm restore all'));
 const sent=applies(w.service);assert.equal(sent.length,1);
 assert.deepEqual(sent[0].body,{agent_settings_apply:{request:{expected_revision:'0123456789abcdef',section:'',restore_all:true}}});
 assert.equal(Object.hasOwn(sent[0].body.agent_settings_apply.request,'changes'),false);
 assert.deepEqual(w.service.state.global,{});
 assert.equal(w.owner.view().plan.changes.length,0,'restore all discards unsaved edits');
 assert.ok(text(page(w)).includes('Restored every value of the global part to its default.'));
});

test('a stale revision is reported as a changed file, the page re-reads and keeps the edits to review',async()=>{
 const w=workspace();await w.owner.read('');
 w.owner.edit('model.order','blend');
 w.service.bump(); // someone edited the file by hand after the read
 w.service.calls.length=0;
 await click(button(page(w),'Apply changes'));
 assert.deepEqual(w.service.calls.map(call=>call.operation),['agents.settings_apply','agents.settings'],'the apply is refused once, then the file is read again');
 const view=w.owner.view();
 assert.equal(view.notice.tone,'warn');assert.ok(view.notice.text.includes('changed'));assert.ok(view.notice.text.includes('read again'));
 assert.equal(view.document.revision,'ffffffffffffffff');
 assert.equal(view.plan.changes.length,1,'the edit is still pending');
 assert.ok(text(page(w)).includes('The settings file changed after it was read'));
 // Applying again uses the new revision and succeeds.
 w.service.calls.length=0;await w.owner.apply();
 assert.equal(applies(w.service)[0].body.agent_settings_apply.request.expected_revision,'ffffffffffffffff');
 assert.equal(w.owner.view().notice.tone,'ok');
});

test('other refusals are explained, edits stay, and the file is read again',async()=>{
 for(const code of ['settings_invalid_value','settings_unknown_key','settings_global_only','settings_section_invalid','settings_write_failed','settings_file_unreadable','agent_settings_unavailable']){
  const w=workspace();await w.owner.read('');w.owner.edit('model.order','blend');
  w.service.replies.push(()=>({kind:'failed',status:422,envelope:{schema:'airk-admin/1',ok:false,error:{code,class:'refused',retryable:false,native:{status:'failure',code}}}}));
  await w.owner.apply();
  const view=w.owner.view();assert.equal(view.notice.tone,'error',code);assert.ok(view.notice.text.length>20,code);assert.equal(view.plan.changes.length,1,code);
  assert.equal(reads(w.service).length,2,'read, apply refused, read again');
 }
});

test('a lost apply answer is reported as unknown and the page reads the file again',async()=>{
 const w=workspace();await w.owner.read('');w.owner.edit('model.order','blend');
 w.service.replies.push(()=>({kind:'transport',status:null,message:'transport_err_123'}));
 await w.owner.apply();
 assert.doesNotMatch(w.owner.view().notice.text,/transport_err_123/);
 assert.ok(w.owner.view().notice.text.includes('unknown'));assert.equal(w.owner.view().notice.tone,'error');
 assert.equal(reads(w.service).length,2);
});

test('selecting a section re-reads with that section and drops edits made in the other part',async()=>{
 const w=workspace();w.service.state.sections['[profile:small]']={'model.order':'blend'};await w.owner.read('');
 w.owner.edit('trace.label','x');w.service.calls.length=0;
 await w.owner.select('[profile:small]');
 assert.deepEqual(w.service.calls,[{operation:'agents.settings',body:{agent_settings:{section:'[profile:small]'}}}]);
 assert.equal(w.owner.view().document.section,'[profile:small]');assert.equal(w.owner.view().plan.changes.length,0);
 const select=all(page(w),node=>node.tag==='select'&&node.props.value==='[profile:small]')[0];
 assert.deepEqual(all(select,node=>node.tag==='option').map(node=>node.props.value),['','[profile:small]']);
 assert.ok(text(row(page(w),'model.order')).includes('Set in this section'));
});

test('a new profile name just selects its section; the first change creates it',async()=>{
 const w=workspace();await w.owner.read('');w.service.calls.length=0;
 w.owner.profileInput('bad name');assert.equal(w.owner.view().profileInvalid,true);
 assert.equal(button(page(w),'Use profile').props.disabled,true);await w.owner.useProfile();assert.deepEqual(w.service.calls,[]);
 assert.equal(profileSectionOf('a.b_c-1'),'[profile:a.b_c-1]');assert.equal(profileSectionOf(''),null);assert.equal(profileSectionOf('x'.repeat(65)),null);assert.equal(profileSectionOf('a]'),null);
 w.owner.profileInput('fast');
 await click(button(page(w),'Use profile'));
 assert.deepEqual(w.service.calls,[{operation:'agents.settings',body:{agent_settings:{section:'[profile:fast]'}}}],'selecting sends only a read');
 assert.equal(w.owner.view().document.section,'[profile:fast]');
 let tree=page(w);assert.ok(text(tree).includes('This section is not in the file yet'));
 assert.equal(button(tree,'Remove section').props.disabled,true,'there is nothing to remove yet');
 w.owner.edit('model.order','blend');w.service.calls.length=0;await w.owner.apply();
 assert.equal(applies(w.service)[0].body.agent_settings_apply.request.section,'[profile:fast]');
 assert.deepEqual(Object.keys(w.service.state.sections),['[profile:fast]']);
 assert.equal(button(page(w),'Remove section').props.disabled,false);
});

test('Remove section needs a confirm step, sends remove_section, then shows the global part',async()=>{
 const w=workspace();w.service.state.sections['[profile:small]']={'model.order':'blend'};await w.owner.read('');await w.owner.select('[profile:small]');w.service.calls.length=0;
 button(page(w),'Remove section').props.onClick();assert.deepEqual(w.service.calls,[]);
 assert.ok(text(page(w)).includes('Remove the section [profile:small]'));
 await click(button(page(w),'Confirm remove section'));
 assert.deepEqual(applies(w.service)[0].body,{agent_settings_apply:{request:{expected_revision:'0123456789abcdef',section:'[profile:small]',remove_section:true}}});
 assert.deepEqual(w.service.state.sections,{});
 assert.equal(w.owner.view().document.section,'');assert.deepEqual(reads(w.service).map(call=>call.body.agent_settings.section),['']);
 assert.equal(all(page(w),node=>node.tag==='button'&&text(node)==='Remove section').length,0,'the global part cannot be removed');
});

test('global-only keys are read-only with a note while a section is selected, and are not sent',async()=>{
 const w=workspace();w.service.state.sections['[profile:small]']={};await w.owner.read('');
 assert.equal(control(page(w),'trace.level').props.disabled,false);
 await w.owner.select('[profile:small]');
 const tree=page(w);
 for(const key of ['profile.active','trace.level']){
  assert.equal(control(tree,key).props.disabled,true,key);assert.ok(text(row(tree,key)).includes('Global only'),key);assert.ok(text(row(tree,key)).includes('Select Global to change it.'),key);
  assert.equal(button(row(tree,key),'Restore Default').props.disabled,true,key);
 }
 assert.equal(control(tree,'model.order').props.disabled,false);
 w.owner.edit('trace.level','full');w.service.calls.length=0;
 assert.equal(w.owner.view().plan.changes.length,0,'a global-only draft never becomes a change in a section');
 await w.owner.restoreDefault('trace.level');assert.deepEqual(w.service.calls,[]);
});

test('Restore Default does nothing for a key the file does not hold, and busy pages refuse a second action',async()=>{
 const w=workspace();await w.owner.read('');w.service.calls.length=0;
 await w.owner.restoreDefault('model.order');assert.deepEqual(w.service.calls,[]);
 w.owner.edit('model.order','blend');
 const first=w.owner.apply(),second=w.owner.apply();
 await Promise.all([first,second]);
 assert.equal(applies(w.service).length,1,'a second apply while one is in flight is not sent');
});

test('the newest read wins when an older one answers late, and a failed read keeps the last document',async()=>{
 const w=workspace();await w.owner.read('');
 let release;const slow=new Promise(resolve=>{release=resolve;});
 w.service.replies.push(async()=>{await slow;return {kind:'ok',status:200,envelope:{schema:'airk-admin/1',ok:true,operation:'x',result:{status:'agent_settings',document:{...w.service.document(''),digest:'stale000stale000'}}}};});
 const older=w.owner.read('');const newer=w.owner.read('');await newer;release();await older;
 assert.equal(w.owner.view().document.digest,'fedcba9876543210');
 w.service.replies.push(()=>({kind:'failed',status:503,envelope:{schema:'airk-admin/1',ok:false,error:{code:'agent_settings_unavailable',class:'unavailable',retryable:false}}}));
 await w.owner.read('');
 const view=w.owner.view();assert.ok(view.readProblem.includes('no settings store'));assert.equal(view.document.digest,'fedcba9876543210');
 assert.ok(text(page(w)).includes('no settings store'));
});

test('the complete native results stay available in collapsed JSON blocks',async()=>{
 const w=workspace();await w.owner.read('');w.owner.edit('model.order','blend');await w.owner.apply();
 const tree=page(w);
 const blocks=all(tree,node=>node.tag==='details'&&node.props.class==='airk-technical-details');
 assert.deepEqual(blocks.map(node=>text(node.children[0])),['Technical details','Technical details']);
 assert.ok(blocks.every(node=>node.props.open===undefined),'collapsed');
 assert.ok(all(blocks,node=>node.tag==='pre'&&text(node).includes('"document"')).length>=1);
});

test('settingsDocumentOf accepts only a complete document',()=>{
 const service=fakeService();
 const wrap=result=>({kind:'ok',status:200,envelope:{schema:'airk-admin/1',ok:true,operation:'x',result}});
 assert.ok(settingsDocumentOf(wrap({status:'agent_settings',document:service.document('')})));
 assert.equal(settingsDocumentOf(wrap({status:'agent_settings'})),null);
 assert.equal(settingsDocumentOf(wrap({document:{...service.document(''),entries:'no'}})),null);
 assert.equal(settingsDocumentOf({kind:'transport',status:null,message:'x'}),null);
 assert.ok(planChanges(service.document(''),{}).changes.length===0);
});
