// SPDX-License-Identifier: Apache-2.0
const {test}=require('node:test'),assert=require('node:assert/strict'),vm=require('node:vm'),fs=require('node:fs'),path=require('node:path');
const {privateEditorEnvironment,privateClientEnvironment,retainUiDiagnostic,beginUiDiagnostic,editorActionDeadline,editorRemainingBudget}=require('../editor-ui.cjs');
const {clickDispatchExpression,retryUnclicked}=require('../editor-ui.cjs');
const {editorUi}=require('../editor-ui.cjs');

function cdpHandshakeFixture(t,{recheck='gone',enableFailure=false,largeCause=false,clock}={}){
    const target={id:'owned-fixture-target',type:'iframe',url:'vscode-webview://fixture/?extensionId=iokaio.airk',
        webSocketDebuggerUrl:'ws://127.0.0.1:32145/devtools/page/owned-fixture-target'};
    const nested=Object.assign(new Error(largeCause?'handshake '+ 'x'.repeat(10000):'handshake failed'),
        {cause:Object.assign(new Error('socket reset'),{code:'ECONNRESET'})});
    const sockets=[],fetches=[];
    class Socket extends EventTarget{
        static CONNECTING=0;static OPEN=1;static CLOSING=2;static CLOSED=3;
        constructor(url){
            super();this.url=url;this.readyState=Socket.CONNECTING;this.closeCalls=0;sockets.push(this);
            queueMicrotask(()=>{
                if(enableFailure){this.readyState=Socket.OPEN;this.dispatchEvent(new Event('open'));return;}
                const event=new Event('error');
                Object.defineProperties(event,{error:{value:nested},[Symbol.toStringTag]:{value:'ErrorEvent'}});
                this.dispatchEvent(event);
            });
        }
        close(){this.closeCalls++;this.readyState=Socket.CLOSED;this.dispatchEvent(new Event('close'));}
        send(text){
            const request=JSON.parse(text);
            assert.equal(request.method,'Runtime.enable','No UI evaluation may follow refused CDP initialization');
            queueMicrotask(()=>{const event=new Event('message');Object.defineProperty(event,'data',{
                value:JSON.stringify({id:request.id,error:{code:-32000,message:'Runtime.enable refused'}})});this.dispatchEvent(event);});
        }
    }
    const original=Object.getOwnPropertyDescriptor(globalThis,'WebSocket');
    Object.defineProperty(globalThis,'WebSocket',{configurable:true,writable:true,value:Socket});
    t.after(()=>Object.defineProperty(globalThis,'WebSocket',original));
    t.mock.method(globalThis,'fetch',async(url,options)=>{
        fetches.push({url,signal:options.signal});assert.equal(url,'http://127.0.0.1:32145/json/list');
        if(fetches.length===1){if(clock)clock.value+=120001;return {json:async()=>[target]};}
        if(recheck==='failed')throw Object.assign(new Error('fresh listing unavailable'),{cause:{code:'ECONNRESET'}});
        return {ok:recheck!=='http_error',status:recheck==='http_error'?503:200,
            json:async()=>recheck==='malformed'?{targets:[]}:recheck==='live'?[target]:[]};
    });
    return {target,nested,sockets,fetches};
}

test('public document discovery treats only a freshly confirmed vanished handshake target as unavailable',async t=>{
    const f=cdpHandshakeFixture(t),ui=await editorUi(32145,Date.now()+30000);t.after(()=>ui.close());
    assert.equal(await ui.document('true','true'),undefined);
    assert.equal(f.fetches.length,2,'Target absence needs a fresh read-only observation');
    assert.equal(f.sockets.length,1);assert.equal(f.sockets[0].closeCalls,1);
    assert.equal(ui.diagnostics().reads,2,'The confirming list consumes the existing observation budget');
    assert.equal(ui.diagnostics().dispatches,0);assert.deepEqual(ui.dispatchReceipts(),[]);
});

test('public document discovery keeps a live-target handshake failure fatal with its nested ErrorEvent cause',async t=>{
    const f=cdpHandshakeFixture(t,{recheck:'live'}),ui=await editorUi(32145,Date.now()+30000);t.after(()=>ui.close());
    const error=await ui.document('true','true').then(()=>assert.fail('A still-listed target must not be treated as absent'),error=>error);
    assert.ok(error instanceof Error,'The DOM ErrorEvent must become an informative Error');
    assert.match(error.message,/handshake failed/);assert.match(error.message,/ECONNRESET/);
    assert.equal(error.cause,f.nested,'Original nested failure remains available for private diagnostics');
    assert.equal(f.fetches.length,2);assert.equal(f.sockets.length,1);assert.equal(f.sockets[0].closeCalls,1);
    assert.equal(ui.diagnostics().dispatches,0);
});

for(const recheck of ['failed','malformed'])test(`public document discovery never infers target absence from a ${recheck} fresh listing`,async t=>{
    const f=cdpHandshakeFixture(t,{recheck}),ui=await editorUi(32145,Date.now()+30000);t.after(()=>ui.close());
    await assert.rejects(ui.document('true','true'));
    assert.equal(f.fetches.length,2);assert.equal(f.sockets.length,1);assert.equal(f.sockets[0].closeCalls,1);
    assert.equal(ui.diagnostics().dispatches,0);
});

test('public document discovery bounds unwrapped handshake diagnostics and closes its failed socket',async t=>{
    const f=cdpHandshakeFixture(t,{recheck:'live',largeCause:true}),ui=await editorUi(32145,Date.now()+30000);t.after(()=>ui.close());
    const error=await ui.document('true','true').then(()=>assert.fail('Handshake failure must stay fatal'),error=>error);
    assert.ok(error instanceof Error);assert.ok(error.message.length<=4096);
    assert.equal(error.cause,f.nested);assert.equal(f.sockets[0].closeCalls,1);
    assert.equal(ui.diagnostics().dispatches,0);
});

test('public document discovery closes an owned socket when Runtime.enable rejects after opening',async t=>{
    const f=cdpHandshakeFixture(t,{recheck:'live',enableFailure:true}),ui=await editorUi(32145,Date.now()+30000);t.after(()=>ui.close());
    await assert.rejects(ui.document('true','true'),/Runtime.enable refused/);
    assert.equal(f.sockets.length,1);assert.equal(f.sockets[0].closeCalls,1);
    assert.equal(ui.diagnostics().dispatches,0);
});

test('public initial CDP connection cannot outlive its existing action deadline',async t=>{
    const clock={value:1000};t.mock.method(Date,'now',()=>clock.value);
    const f=cdpHandshakeFixture(t,{clock}),ui=await editorUi(32145,clock.value+120000);t.after(()=>ui.close());
    await assert.rejects(ui.document('true','true'),/deadline exhausted/);
    assert.equal(f.sockets.length,0,'An expired action must fail before creating a WebSocket');
    assert.equal(ui.diagnostics().dispatches,0);
});

test('initial CDP target discovery refuses a WebSocket outside its owned local endpoint before connecting',async t=>{
    const f=cdpHandshakeFixture(t),ui=await editorUi(32145,Date.now()+30000);t.after(()=>ui.close());
    f.target.webSocketDebuggerUrl='ws://example.com:32145/devtools/page/owned-fixture-target';
    await assert.rejects(ui.document('true','true'),/owned local discovery/);
    assert.equal(f.fetches.length,1);assert.equal(f.sockets.length,0);assert.equal(ui.diagnostics().dispatches,0);
});

test('failed HTTP target recheck cannot prove disappearance and retains bounded original and recheck diagnostics',async t=>{
    const f=cdpHandshakeFixture(t,{recheck:'http_error'}),ui=await editorUi(32145,Date.now()+30000);t.after(()=>ui.close());
    await assert.rejects(ui.document('true','true'),/handshake failed/);
    assert.equal(f.fetches.length,2);assert.equal(f.sockets[0].closeCalls,1);
    const diagnostic=ui.diagnostics().read_observations[0].connections[0].value;
    assert.equal(diagnostic.target.id,f.target.id);assert.match(diagnostic.error,/ECONNRESET/);
    assert.equal(diagnostic.recheck.state,'unconfirmed');assert.match(diagnostic.recheck.error,/HTTP 503/);
    assert.equal(ui.diagnostics().dispatches,0);
});

test('cached CDP client remains usable for subsequent reads within the suite deadline',async t=>{
    let clock=1000;t.mock.method(Date,'now',()=>clock);
    const sockets=[],calls=[],target={id:'cached-target',type:'iframe',url:'vscode-webview://fixture/?extensionId=iokaio.airk',
        webSocketDebuggerUrl:'ws://127.0.0.1:32145/devtools/page/cached-target'};
    class Socket extends EventTarget{
        static OPEN=1;static CLOSED=3;
        constructor(){super();this.readyState=0;sockets.push(this);queueMicrotask(()=>{this.readyState=1;this.dispatchEvent(new Event('open'));});}
        close(){this.readyState=3;this.dispatchEvent(new Event('close'));}
        send(text){
            const request=JSON.parse(text);calls.push(request);
            const emit=value=>{const event=new Event('message');Object.defineProperty(event,'data',{value:JSON.stringify(value)});this.dispatchEvent(event);};
            queueMicrotask(()=>{
                if(request.method==='Runtime.enable')emit({method:'Runtime.executionContextCreated',params:{context:{id:1}}});
                const value=request.params?.expression?.includes('writeControls:')?{text:'scoped',writeControls:0}:true;
                emit({id:request.id,result:request.method==='Runtime.enable'?{}:{result:{value}}});
            });
        }
    }
    const original=Object.getOwnPropertyDescriptor(globalThis,'WebSocket');
    Object.defineProperty(globalThis,'WebSocket',{configurable:true,writable:true,value:Socket});
    t.after(()=>Object.defineProperty(globalThis,'WebSocket',original));
    t.mock.method(globalThis,'fetch',async()=>({ok:true,json:async()=>[target]}));
    const ui=await editorUi(32145,clock+600000);t.after(()=>ui.close());
    for(const sequence of [1,2]){
        const result=(await ui.document('true','({text:"scoped",writeControls:0})')).value;
        assert.deepEqual(result,{text:'scoped',writeControls:0});
        clock+=120001;
    }
    assert.equal(sockets.length,1,'The second action must reuse its existing live CDP connection');
    assert.equal(calls.filter(call=>call.method==='Runtime.enable').length,1);
    assert.equal(ui.diagnostics().dispatches,0,'Both actions remain read-only');
});


test('typed click refuses synchronously before click and captures only bounded control metadata',()=>{
    let clicks=0;const button={disabled:true,click(){clicks++;}},document={visibilityState:'visible',querySelectorAll:()=>[button]};
    const expression=clickDispatchExpression('button');
    const refused=vm.runInNewContext(expression,{button,document});
    assert.equal(refused.dispatched,false);assert.equal(refused.reason,'target_unavailable');assert.equal(clicks,0);
    assert.deepEqual(JSON.parse(JSON.stringify(refused.diagnostic)),{visibility:'visible',button_count:1,target_present:true,target_disabled:true});
    button.disabled=false;assert.equal(vm.runInNewContext(expression,{button,document}).dispatched,true);assert.equal(clicks,1);
});
test('known no-click retries rediscover readiness with increasing waits and dispatch one click',async()=>{
    let time=0,reads=0,attempts=0,clicks=0;const waits=[];
    const result=await retryUnclicked(async()=>++reads,async target=>{assert.equal(target,++attempts);if(attempts<3)return {dispatched:false,reason:'target_unavailable'};clicks++;return {dispatched:true};},
        {deadline:10000,now:()=>time,wallNow:()=>time,pause:async ms=>{waits.push(ms);time+=ms;}});
    assert.deepEqual(result,{dispatched:true});assert.equal(clicks,1);assert.equal(reads,3);assert.deepEqual(waits,[100,200]);
});
test('known no-click exhaustion has seven attempts and cannot dispatch after its original deadline',async()=>{
    let time=0,attempts=0;const waits=[],refused={dispatched:false,reason:'target_unavailable'};
    const options={deadline:10000,now:()=>time,wallNow:()=>time,pause:async ms=>{waits.push(ms);time+=ms;}};
    await assert.rejects(retryUnclicked(async()=>true,async()=>{attempts++;return refused;},options),/budget exhausted/);
    assert.equal(attempts,7);assert.deepEqual(waits,[100,200,400,600,700,800]);assert.equal(time,2800);
    time=0;attempts=0;let reads=0;
    await assert.rejects(retryUnclicked(async()=>{if(++reads===2)time=3000;return true;},async()=>{attempts++;return refused;},options),/deadline exhausted/);
    assert.equal(attempts,1);assert.equal(reads,2);
    time=10000;reads=0;
    await assert.rejects(retryUnclicked(async()=>{reads++;},async()=>{throw Error('must not dispatch');},options),/deadline exhausted/);assert.equal(reads,0);
});
test('unknown click values and CDP failures are never replayed',async()=>{
    for(const value of [undefined,null,false,true,{}, {dispatched:false}, {dispatched:false,reason:'other'}, {dispatched:true,extra:true}, {dispatched:false,reason:'target_unavailable',extra:true}]){
        let attempts=0,reads=0;
        await assert.rejects(retryUnclicked(async()=>{reads++;},async()=>{attempts++;return value;},{deadline:10000,now:()=>0,wallNow:()=>0,pause:async()=>{throw Error('must not wait');}}),/Unknown UI dispatch outcome/);
        assert.equal(attempts,1);assert.equal(reads,1);
    }
    const failure=Error('CDP context disappeared');let attempts=0;
    await assert.rejects(retryUnclicked(async()=>true,async()=>{attempts++;throw failure;},{deadline:10000,now:()=>0,wallNow:()=>0}),error=>error===failure);assert.equal(attempts,1);
});
test('child environment isolates inherited editor role/cache/IPC without changing host or explicit fixture scope',()=>{
    const parent={PATH:'owned-tools',AIRK_EDITOR_SCENARIOS:'same',AIRK_PRIVATE_CENSUS_BASE:'fictional-private',VSCODE_CWD:'normal-code',VSCODE_NODE_COMPILE_CACHE_ROOT:'normal-cache',VSCODE_CODE_CACHE_PATH:'normal-user-cache',VSCODE_ESM_ENTRYPOINT:'extensionHostProcess',VSCODE_IPC_HOOK_CLI:'normal-hook',vscode_fake_cache:'case-variant',ELECTRON_RUN_AS_NODE:'1',NODE_COMPILE_CACHE:'normal-node-cache'};
    const before={...parent},child=privateEditorEnvironment(parent);
    assert.deepEqual(parent,before);assert.ok(!Object.keys(child).some(key=>key.toUpperCase().startsWith('VSCODE_')));
    assert.equal(child.ELECTRON_RUN_AS_NODE,undefined);assert.equal(child.NODE_COMPILE_CACHE,undefined);
    assert.equal(child.PATH,parent.PATH);assert.equal(child.AIRK_EDITOR_SCENARIOS,'same');assert.equal(child.AIRK_PRIVATE_CENSUS_BASE,'fictional-private');
    assert.equal({...child,ELECTRON_RUN_AS_NODE:'1'}.ELECTRON_RUN_AS_NODE,'1','explicit CLI role remains possible per canonical caller');
});

test('bounded UI diagnostics preserve first and latest distinct observations without changing raw snapshots',()=>{
    const samples=[],first={widgets:[{visible:false,rows:[]}],notifications:[]};retainUiDiagnostic(samples,first);
    for(let i=0;i<8;i++)retainUiDiagnostic(samples,{widgets:[{title:'actual picker',rows:[{text:'idx_'+i}]}]});
    assert.equal(samples.length,4);assert.deepEqual(samples[0].value,first);assert.equal(samples.at(-1).value.widgets[0].rows[0].text,'idx_7');
    const count=samples.length;retainUiDiagnostic(samples,structuredClone(samples.at(-1).value));assert.equal(samples.length,count);
    samples[0].value.widgets[0].visible=true;assert.equal(first.widgets[0].visible,false,'Retained evidence is an independent raw snapshot');
});
test('oversized DOM diagnostic explicitly discloses unavailable observation within the fixed bound',()=>{
    const samples=[];retainUiDiagnostic(samples,{text:'x'.repeat(65537)});
    assert.equal(samples[0].value.truncated,true);assert.ok(samples[0].value.observed_bytes>65536);assert.match(samples[0].value.observation_unavailable,/64KiB/);
    assert.ok(Buffer.byteLength(JSON.stringify(samples))<1024);
});


test('one UI action deadline precedes the driver receipt deadline and nested waits cannot renew it',()=>{
    const started=10000,scenario=started+600000,deadline=editorActionDeadline(scenario,started);
    assert.equal(deadline,started+120000);assert.ok(deadline<started+150000);
    assert.equal(editorRemainingBudget(deadline,180000,started),120000);
    assert.equal(editorRemainingBudget(deadline,180000,started+119000),1000,'nested catalog wait shares original deadline');
    assert.throws(()=>editorRemainingBudget(deadline,180000,deadline),/deadline exhausted/);
    assert.equal(editorActionDeadline(started+30000,started),started+30000,'scenario bound can only shorten an action');
    assert.equal(editorRemainingBudget(deadline,2000,started),2000,'CDP call ceiling remains bounded');
});

test('action diagnostics preserve first/latest independent native and rendered samples within fixed memory bounds',()=>{
    const actions=[],original={action:'page',sequence:1,native:[],rendered:[]};
    const first=beginUiDiagnostic(actions,original);
    for(let index=0;index<20;index++){
        const entry=beginUiDiagnostic(actions,{action:'page',sequence:index+2,native:[],rendered:[]});
        for(let sample=0;sample<10;sample++){
            retainUiDiagnostic(entry.native,{generation:sample,retained_native:'x'.repeat(40000)});
            retainUiDiagnostic(entry.rendered,{text:'y'.repeat(32768),notice:'actual local failure '+sample});
        }
        assert.equal(entry.native.length,4);assert.equal(entry.rendered.length,4);assert.equal(entry.native.at(-1).value.generation,9);
    }
    assert.equal(actions.length,8);assert.equal(actions[0],first);assert.equal(actions.at(-1).sequence,21);
    assert.deepEqual(original.native,[]);assert.deepEqual(original.rendered,[]);
    assert.ok(Buffer.byteLength(JSON.stringify(actions))<8*8*65536+8192);
});

test('actual editor client homes are isolated only in child environment copies',()=>{
    const parent={HOME:'ambient-home',USERPROFILE:'ambient-user',CODEX_HOME:'ambient-codex',CLAUDE_CONFIG_DIR:'ambient-claude',APPDATA:'ambient-appdata',PATH:'retain',OTHER:'retain'},before={...parent},owned=path.resolve('owned-fixture','client-home');
    const child=privateClientEnvironment(parent,owned);assert.deepEqual(parent,before);
    assert.equal(child.HOME,owned);assert.equal(child.USERPROFILE,owned);assert.equal(child.CODEX_HOME,path.join(owned,'.codex'));assert.equal(child.CLAUDE_CONFIG_DIR,path.join(owned,'.claude'));
    assert.equal(child.APPDATA,path.join(owned,'AppData','Roaming'));assert.equal(child.XDG_CONFIG_HOME,path.join(owned,'.config'));assert.equal(child.PATH,parent.PATH);assert.equal(child.OTHER,parent.OTHER);
    assert.throws(()=>privateClientEnvironment(parent,'relative-home'));
});
