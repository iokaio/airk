// SPDX-License-Identifier: Apache-2.0
// Real UI automation for the explicitly launched private editor profiles only.
// The driver is a separate private editor process, not a fork of the host's VS Code role.
function privateEditorEnvironment(parent=process.env){
    const value={...parent,RUST_BACKTRACE:'1'};
    for(const key of Object.keys(value)){const name=key.toUpperCase();if(name.startsWith('VSCODE_')||name==='ELECTRON_RUN_AS_NODE'||name==='NODE_COMPILE_CACHE')delete value[key];}
    return value;
}
/** Child-only client/config homes. Existing OS UID and parent environment stay
 * unchanged; actual acceptance must not migrate an ambient user's MCP files. */
function privateClientEnvironment(parent,clientHome){
    const path=require('node:path');if(typeof clientHome!=='string'||!path.isAbsolute(clientHome))throw Error('Private client home must be absolute');
    return {...parent,HOME:clientHome,USERPROFILE:clientHome,CODEX_HOME:path.join(clientHome,'.codex'),CLAUDE_CONFIG_DIR:path.join(clientHome,'.claude'),XDG_CONFIG_HOME:path.join(clientHome,'.config'),APPDATA:path.join(clientHome,'AppData','Roaming'),LOCALAPPDATA:path.join(clientHome,'AppData','Local')};
}
function formFillExpressions(button,values){
    if(typeof button!=='string'||!button.length||button.length>256||!values||typeof values!=='object'||Array.isArray(values))throw new Error('Invalid exact private form inputs');
    const entries=Object.entries(values);
    if(!entries.length||entries.length>32||entries.some(([label,value])=>!label.length||label.length>256||!(typeof value==='boolean'||typeof value==='string'&&value.length<=4096)))throw new Error('Private form input bound/type exceeded');
    const lookup=`const buttons=[...document.querySelectorAll('button')].filter(b=>b.textContent.trim()===${JSON.stringify(button)});const form=buttons.length===1?buttons[0].closest('form'):null;if(!form)return false;const fields=Object.entries(${JSON.stringify(values)}).map(([label,value])=>{const labels=[...form.querySelectorAll('label')].filter(n=>[...n.childNodes].filter(c=>c.nodeType===Node.TEXT_NODE).map(c=>c.textContent).join('').trim()===label);return {value,node:labels.length===1?labels[0].querySelector('input,select'):null};});if(fields.some(({node,value})=>!node||(typeof value==='boolean')!==(node.type==='checkbox')))return false;`;
    return {ready:`(()=>{${lookup}return true;})()`,
        apply:`(()=>{${lookup}for(const {node,value}of fields){const proto=node.tagName==='SELECT'?HTMLSelectElement.prototype:HTMLInputElement.prototype;Object.getOwnPropertyDescriptor(proto,node.type==='checkbox'?'checked':'value').set.call(node,value);node.dispatchEvent(new Event(node.tagName==='SELECT'||node.type==='checkbox'?'change':'input',{bubbles:true}));}return true;})()`,
        readback:`(()=>{${lookup}return fields.every(({node,value})=>(node.type==='checkbox'?node.checked:node.value)===value);})()`};
}
/** Match complete checkbox groups by reviewed native names before changing any field. */
function checkboxFillExpressions(button,groups){
    if(typeof button!=='string'||!button||!Array.isArray(groups)||!groups.length||groups.length>2||groups.some(group=>typeof group.legend!=='string'||!Array.isArray(group.names)||group.names.length>32||new Set(group.names).size!==group.names.length||group.names.some(name=>typeof name!=='string'||!name||name.length>256)))throw new Error('Invalid exact checkbox selection');
    const lookup=`const buttons=[...document.querySelectorAll('button')].filter(b=>b.textContent.trim()===${JSON.stringify(button)});const form=buttons.length===1?buttons[0].closest('form'):null;if(!form)return false;const rows=[];for(const group of ${JSON.stringify(groups)}){const fields=[...form.querySelectorAll('fieldset')].filter(f=>f.querySelector('legend')?.textContent.trim()===group.legend);if(fields.length!==1||fields[0].disabled)return false;const labels=[...fields[0].querySelectorAll('label')].map(label=>({name:(label.querySelector('strong')?.textContent??label.textContent).trim(),node:label.querySelector('input[type="checkbox"]')}));if(labels.some(row=>!row.node||row.node.disabled)||group.names.some(name=>labels.filter(row=>row.name===name).length!==1))return false;rows.push(...labels.map(row=>({...row,value:group.names.includes(row.name)})));}`;
    return {ready:`(()=>{${lookup}return true;})()`,apply:`(()=>{${lookup}for(const {node,value}of rows){Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'checked').set.call(node,value);node.dispatchEvent(new Event('change',{bubbles:true}));}return true;})()`,readback:`(()=>{${lookup}return rows.every(({node,value})=>node.checked===value);})()`};
}
// Search scope publishes the real command result and then reads choices again.
function scopeCommandResult(messages, status) {
    const outcome = status ? messages.find(reply => reply.ok === true && reply.data?.status === status) : undefined;
    if (status && !outcome) return;
    const view = messages.slice(outcome ? messages.indexOf(outcome) + 1 : 0)
        .findLast(reply => reply.ok === true && reply.data?.searchScope)?.data;
    if (view) return { view, ...(outcome ? { outcome: outcome.data } : {}) };
}

function clearedSearchScope(value){
    const scope=value?.searchScope;
    return value?.outcome?.status==='search_scope_cleared'&&
        Array.isArray(scope?.selectedIndexIds)&&scope.selectedIndexIds.length===0&&
        Array.isArray(scope?.selectedProjectIds)&&scope.selectedProjectIds.length===0;
}
function appliedReviewMatches(value,review){
    const same=require('node:util').isDeepStrictEqual;
    const request=review?.request,receipt=value?.outcome?.receipt;
    if(!request||!receipt||value.outcome.status!=='catalog_applied'||!same(value.submittedReview,review))return false;
    if(receipt.schema!==1||receipt.caller!==request.caller||!same(receipt.key,request.key)||receipt.request_digest!==review.requestDigest||receipt.catalog_revision!==request.expected_catalog_revision+1)return false;
    if(receipt.authority_fence_required===true){const full=value.outcome.fenced_receipt;if(!full?.proof||!same(full.request,request)||full.preview_digest!==review.previewDigest)return false;}
    return true;
}
function catalogApplyValidator(){
    const {ServiceClient}=require('../packages/vscode/out/serviceClient.js');
    return new ServiceClient({request:async()=>{throw Error('Receipt validation must never dispatch native work');}});
}
async function observeReviewedApply(review,actions,{deadline,maxReceipts=64,now=Date.now,pause=ms=>new Promise(resolve=>setTimeout(resolve,ms)),validator=catalogApplyValidator()}={}){
    const same=require('node:util').isDeepStrictEqual,request=review?.request;
    if(!request||!Number.isSafeInteger(deadline)||now()>=deadline||!Number.isSafeInteger(maxReceipts)||maxReceipts<1||maxReceipts>64)throw Error('Exact Apply review/deadline unavailable');
    const observations=[];let bytes=0;
    const bounded=()=>{if(now()>=deadline)throw Error('Accepted Apply receipt observation deadline exhausted');};
    const copyBounded=response=>{bytes+=Buffer.byteLength(JSON.stringify(response));if(bytes>524288)throw Error('Accepted Apply receipt evidence byte budget exhausted');return structuredClone(response);};
    const retain=response=>{const copy=copyBounded(response);observations.push(copy);actions.record?.(copy);};
    await actions.apply(); // Exactly one mutation dispatch, including unknown transport failures.
    let initial;
    for(let count=0;count<128;count++){
        bounded();const view=await actions.read();bounded();
        if(view.busy){await pause(Math.min(250,deadline-now()));continue;}
        if(appliedReviewMatches(view,review)){if(view.namespace!==request.key.namespace)throw Error('Crossed Apply namespace');validator.validateCatalogReceipt(view.outcome,request,review.requestDigest,review.previewDigest);return view;}
        if(!view.error){await pause(Math.min(250,deadline-now()));continue;}
        const raw=view.outcome;
        if(!/^(?:AIRK service: )?catalog_apply_outcome_unknown$/.test(view.error)||raw?.status!=='catalog_outcome_unknown'||raw.code!=='catalog_apply_outcome_unknown'||raw.caller!==request.caller||!same(raw.key,request.key)||raw.request_digest!==review.requestDigest||!same(view.submittedReview,review)||view.namespace!==request.key.namespace||raw.observation?.kind!=='authority_fence'||raw.observation.fence?.state!=='pending')throw Error('Unqualified or crossed Apply outcome: '+view.error);
        const pending={status:'catalog_receipt',receipt:null,fence:raw.observation.fence};
        if(validator.validateCatalogObservation(pending,request,review.requestDigest,review.previewDigest))throw Error('Unknown Apply unexpectedly described terminal work');
        initial=copyBounded(view);copyBounded(review);actions.record?.({initial});retain(raw);break;
    }
    if(!initial)throw Error('Apply did not produce a bounded exact outcome');
    let previous=initial.outcome;
    for(let count=0;count<maxReceipts;count++){
        bounded();const view=await actions.check();bounded();
        if(view.error||view.busy||view.namespace!==request.key.namespace||!Array.isArray(view.outcome?.receipts)||view.outcome.receipts.length!==1)throw Error('Exact accepted Apply receipt observation unavailable');
        const response=view.outcome.receipts[0];retain(response);
        if(response.status!=='catalog_receipt'||response.receipt==null&&response.fence?.state!=='pending')throw Error('Missing or expired accepted Apply receipt');
        const complete=validator.validateCatalogObservation(response,request,review.requestDigest,review.previewDigest);
        validator.validateCatalogFenceContinuity(previous,response);previous=response;
        if(complete)return {...view,applyObservation:{review:structuredClone(review),initial,observations,terminal:response,mutation_dispatches:1,receipt_reads:count+1}};
        await pause(Math.min(500,deadline-now()));
    }
    throw Error('Accepted Apply receipt observation request budget exhausted');
}
async function openUsageAdministration(request,actions){
    // The native combined selection opens a picker even for one selected Index.
    // Bind the explicit choice to the exact fixture Index ID, never a row order.
    if(!/^idx_[a-f0-9]{32}$/.test(request.index??'')||typeof request.collection!=='string'||!request.collection.length||request.collection.length>4096)throw new Error('Invalid exact usage administration selection');
    await actions.open();
    await actions.choose(request.index,'Choose an index for administration');
    return actions.observe();
}
// Keep the first and three most recent distinct bounded DOM observations.
function retainUiDiagnostic(samples,value){
    let observed;
    try{const bytes=Buffer.byteLength(JSON.stringify(value));observed=bytes<=65536?structuredClone(value):{observation_unavailable:'DOM snapshot exceeded64KiB',observed_bytes:bytes,truncated:true};}
    catch(error){observed={observation_unavailable:String(error).slice(0,4096)};}
    if(samples.length&&JSON.stringify(samples.at(-1).value)===JSON.stringify(observed))return;
    if(samples.length===4)samples.splice(1,1);
    samples.push({observed_unix_ms:Date.now(),value:observed});
}
function beginUiDiagnostic(entries,value){
    if(entries.length===8)entries.splice(1,1);
    const diagnostic=structuredClone(value);entries.push(diagnostic);return diagnostic;
}
function editorActionDeadline(scenarioDeadline,now=Date.now()){return Math.min(scenarioDeadline,now+120000);}
function editorRemainingBudget(deadline,maximum,now=Date.now()){
    const left=Math.min(maximum,deadline-now);if(left<=0)throw new Error('Editor UI action/scenario deadline exhausted');return left;
}
const delay=ms=>new Promise(resolve=>setTimeout(resolve,ms));
async function until(action,label,timeout=180000){const end=Date.now()+timeout;while(Date.now()<end){const value=await action();if(value)return value;await delay(120);}throw new Error(`Editor UI timeout: ${label}`);}
const pollUntil=until;
function clickDispatchExpression(find){
    // Only this synchronous branch certifies that click() was never invoked.
    // Capture control metadata, never document text or native credential fields.
    return `(()=>{const b=${find};if(!b||b.disabled)return {dispatched:false,reason:'target_unavailable',diagnostic:{visibility:document.visibilityState,button_count:document.querySelectorAll('button').length,target_present:!!b,target_disabled:b?b.disabled:null}};b.click();return {dispatched:true};})()`;
}
const knownUnclicked=result=>result&&result.dispatched===false&&result.reason==='target_unavailable'&&!Object.keys(result).some(key=>!['dispatched','reason','diagnostic'].includes(key));
async function retryUnclicked(discover,evaluate,{deadline,now=()=>performance.now(),wallNow=Date.now,pause=delay}={}){
    const check=()=>{if(wallNow()>=deadline)throw Error('Editor UI action/scenario deadline exhausted');};
    check();let target=await discover(),until=now()+3000;const waits=[100,200,400,600,700,800];
    for(let attempt=0;;attempt++){
        check();if(now()>=until)throw Error('Known no-click retry deadline exhausted');
        const result=await evaluate(target);
        if(result&&result.dispatched===true&&Object.keys(result).length===1)return result;
        if(!knownUnclicked(result))throw Error('Unknown UI dispatch outcome; no replay');
        if(attempt===waits.length)throw Error('Known no-click retry budget exhausted');
        const wait=waits[attempt];check();
        if(now()+wait>=until||wallNow()+wait>=deadline)throw Error('Known no-click retry deadline exhausted');
        await pause(wait);check();if(now()>=until)throw Error('Known no-click retry deadline exhausted');
        target=await discover(Math.min(until-now(),deadline-wallNow()));
    }
}
function connectionError(event,target,phase){
    if(event?.cdpConnectionFailure===true)return event;
    const cause=event?.error??event,parts=[],seen=new Set();let current=cause;
    for(let depth=0;current&&depth<4&&!seen.has(current);depth++){
        seen.add(current);
        if(typeof current.code==='string')parts.push(current.code.slice(0,128));
        parts.push(String(current.message??current).slice(0,2048));current=current.cause;
    }
    const failure=new Error(('CDP '+phase+' failed for target '+String(target.id).slice(0,256)+': '+parts.join('; ')).slice(0,4096),{cause});
    Object.defineProperty(failure,'cdpConnectionFailure',{value:true});return failure;
}
async function connect(target,getDeadline){
    const budget=max=>{const left=Math.min(max,getDeadline()-Date.now());if(left<=0)throw new Error('Shared editor scenario deadline exhausted');return left;};
    const openingBudget=budget(10000); // Check before creating an owned socket.
    const socket=new WebSocket(target.webSocketDebuggerUrl),contexts=new Set(),pending=new Map();
    let sequence=0,ended=false,established=false,phase='WebSocket opening',rejectOpening,clearOpening=()=>{};
    const finish=(error,closeSocket=true)=>{
        if(ended)return;ended=true;contexts.clear();clearOpening();
        rejectOpening?.(error);rejectOpening=undefined;
        for(const item of pending.values()){clearTimeout(item.timer);item.reject(error);}pending.clear();
        socket.removeEventListener('error',onError);socket.removeEventListener('close',onClose);socket.removeEventListener('message',onMessage);
        if(closeSocket&&socket.readyState!==WebSocket.CLOSED){try{socket.close();}catch(closeError){error.socket_cleanup_error=String(closeError).slice(0,4096);}}
    };
    const onClose=()=>finish(new Error('CDP socket closed'),false);
    const onError=event=>{
        const error=connectionError(event,target,phase);
        finish(established?new Error(('CDP socket closed: '+error.message).slice(0,4096),{cause:error}):error);
    };
    const onMessage=event=>{try{
        if(String(event.data).length>8388608)throw new Error('CDP frame bound exceeded');
        const value=JSON.parse(event.data);
        if(value.method==='Runtime.executionContextCreated')contexts.add(value.params.context.id);
        if(value.method==='Runtime.executionContextDestroyed')contexts.delete(value.params.executionContextId);
        if(value.method==='Runtime.executionContextsCleared')contexts.clear();
        const request=pending.get(value.id);if(request){pending.delete(value.id);clearTimeout(request.timer);value.error?request.reject(new Error(JSON.stringify(value.error))):request.resolve(value.result);}
    }catch(error){finish(error);}};
    socket.addEventListener('error',onError);socket.addEventListener('close',onClose);socket.addEventListener('message',onMessage);
    const call=(method,params={})=>new Promise((resolve,reject)=>{
        if(ended||socket.readyState!==WebSocket.OPEN){reject(new Error('CDP socket closed'));return;}
        if(pending.size>=16){reject(new Error('CDP pending bound exhausted'));return;}
        const id=++sequence,timer=setTimeout(()=>{pending.delete(id);reject(new Error(`CDP timeout: ${method}`));},budget(method==='Runtime.evaluate'?2000:15000));
        pending.set(id,{resolve,reject,timer});
        try{socket.send(JSON.stringify({id,method,params}));}catch(error){finish(error);}
    });
    try{
        await new Promise((resolve,reject)=>{
            rejectOpening=reject;
            const opened=()=>{clearOpening();rejectOpening=undefined;resolve();};
            const timer=setTimeout(()=>finish(new Error('CDP connection timeout')),openingBudget);
            clearOpening=()=>{clearTimeout(timer);socket.removeEventListener('open',opened);};
            socket.addEventListener('open',opened,{once:true});
        });
        phase='Runtime.enable';await call('Runtime.enable');established=true;
        return {contexts,call,get closed(){return ended||socket.readyState!==WebSocket.OPEN;},close:()=>finish(new Error('CDP socket closed')),
            async evaluate(contextId,expression){const result=await call('Runtime.evaluate',{contextId,expression,returnByValue:true});if(result.exceptionDetails)throw new Error('CDP expression failed: '+JSON.stringify(result.exceptionDetails));return result.result?.value;}};
    }catch(error){finish(error);throw connectionError(error,target,phase);}
}
async function editorUi(port,deadline=Date.now()+600000){
    const clients=new Map();
    let actionDeadline=deadline;
    let reads=0,dispatches=0;const dispatchLog=[],pickerDiagnostics=[],mutationDiagnostics=[],readDiagnostics=[];let activeReadDiagnostic;
    const budget=max=>editorRemainingBudget(actionDeadline,max);
    const boundedUntil=(action,label,timeout=180000)=>pollUntil(action,label,budget(timeout));
    const until=boundedUntil;
    async function targetList(){
        if(++reads>12000)throw new Error('Private editor DOM observation budget exhausted');
        const response=await fetch(`http://127.0.0.1:${port}/json/list`,{signal:AbortSignal.timeout(budget(10000)),redirect:'error'});
        if(response.ok===false)throw new Error('CDP target listing HTTP '+response.status);
        const targets=await response.json();
        if(!Array.isArray(targets)||targets.some(target=>!target||typeof target.id!=='string'||!target.id)
            ||new Set(targets.map(target=>target.id)).size!==targets.length)throw new Error('CDP target listing is malformed');
        return targets;
    }
    async function document(predicate,expression,type='iframe'){
        if(/\.click\(|\.dispatchEvent\(|\.set\.call\(|\.value\s*=(?!=)|\.checked\s*=(?!=)/.test(expression))throw new Error('Mutating expression requires captured-context dispatch');
        let targets;
        // The DevTools listing can refuse or reset a connection transiently; callers retry through until().
        try{targets=await targetList();}
        catch(error){if(/ECONNREFUSED|ECONNRESET|UND_ERR_SOCKET|UND_ERR_CONNECT_TIMEOUT/.test(String(error?.cause?.code??'')))return;throw error;}
        for(const target of targets.filter(value=>value.type===type&&typeof value.url==='string'&&(type==='page'?value.url.includes('workbench'):value.url.includes('extensionId=iokaio.airk')))){
            const endpoint=new URL(target.webSocketDebuggerUrl);
            if(endpoint.protocol!=='ws:'||endpoint.hostname!=='127.0.0.1'||Number(endpoint.port||80)!==port||endpoint.username||endpoint.password
                ||endpoint.search||endpoint.hash||endpoint.pathname!=='/devtools/page/'+encodeURIComponent(target.id))throw new Error('CDP target endpoint differs from owned local discovery');
            let client=clients.get(target.id);if(client?.closed){clients.delete(target.id);client=undefined;}
            if(!client){try{client=await connect(target,()=>actionDeadline);}catch(error){
                let recheck;
                try{const fresh=await targetList();recheck={state:fresh.some(value=>value.id===target.id||value.webSocketDebuggerUrl===target.webSocketDebuggerUrl)?'listed':'absent',target_count:fresh.length,
                    target_roster_sha256:require('node:crypto').createHash('sha256').update(JSON.stringify(fresh.map(value=>({id:value.id,endpoint:value.webSocketDebuggerUrl??null})))).digest('hex')};}
                catch(recheckError){recheck={state:'unconfirmed',error:String(recheckError).slice(0,4096)};}
                const diagnostic=activeReadDiagnostic??beginUiDiagnostic(readDiagnostics,{action:'document',native:[],rendered:[]});
                retainUiDiagnostic((diagnostic.connections??=[]),{target:{id:target.id,endpoint:target.webSocketDebuggerUrl},error:String(error),recheck});
                if(recheck.state==='absent')continue;
                throw error;
            }clients.set(target.id,client);}
            for(const context of client.contexts){try{if(await client.evaluate(context,predicate))return {value:await client.evaluate(context,expression),client,context,target};}
                catch(error){if(/CDP socket closed/.test(String(error))){client.close();clients.delete(target.id);break;}if(!/CDP timeout: Runtime.evaluate|Cannot find context|navigated or closed/.test(String(error)))throw error;}}
        }
    }
    const workbench=expression=>document('!!document.querySelector(".monaco-workbench")',expression,'page');
    // AIRK Explorer › Management drives the same native controller the Service Console used.
    const service=expression=>document("!!document.querySelector('.airk-explorer')",expression);
    async function dispatch(predicate,ready,expression,type='iframe',knownClick=false){
        const diagnostic=beginUiDiagnostic(mutationDiagnostics,{next_dispatch:dispatches+1,type,ready_sha256:require('node:crypto').createHash('sha256').update(ready).digest('hex'),samples:[]});
        const discover=timeout=>until(async()=>{
            const found=await document(predicate,ready,type);
            if(found?.value)return found;
            // Read-only diagnostics never dispatch or retry a mutation. Retain
            // bounded first/latest rendered states when an exact control vanishes.
            if(found){try{retainUiDiagnostic(diagnostic.samples,await found.client.evaluate(found.context,"({title:document.title,visibility:document.visibilityState,text:document.body.innerText.slice(0,32768),text_truncated:document.body.innerText.length>32768,buttons:[...document.querySelectorAll('button')].slice(0,64).map(b=>({text:b.textContent.trim().slice(0,160),disabled:b.disabled})),buttons_truncated:document.querySelectorAll('button').length>64})"));}catch(error){retainUiDiagnostic(diagnostic.samples,{observation_unavailable:String(error).slice(0,4096)});}}
            return undefined;
        },'exact mutation target',timeout??180000);
        if(knownClick){
            if(dispatches>=1024)throw Error('UI mutation dispatch budget exhausted');
            let attempts=0;
            await retryUnclicked(discover,async target=>{
                const receipt={attempt:++attempts,context:target.context,target:target.target.id,started:Date.now(),expression_sha256:require('node:crypto').createHash('sha256').update(expression).digest('hex'),mutation_dispatches:'unknown'};dispatchLog.push(receipt);
                try{
                    const value=await target.client.evaluate(target.context,expression);
                    receipt.result_kind=value===null?'null':typeof value;
                    if(knownUnclicked(value)){
                        receipt.mutation_dispatches=0;
                        receipt.refusal={dispatched:false,reason:'target_unavailable'};
                        retainUiDiagnostic(diagnostic.samples,value.diagnostic??{observation_unavailable:'No synchronous control diagnostic'});
                    }else if(value&&value.dispatched===true&&Object.keys(value).length===1){
                        receipt.dispatch=++dispatches;receipt.mutation_dispatches=1;receipt.completed=Date.now();
                        if(dispatches>1024)throw Error('UI mutation dispatch budget exhausted');
                    }else receipt.error='Unknown UI dispatch outcome; no replay';
                    return value;
                }catch(error){receipt.error=String(error);throw error;}
            },{deadline:actionDeadline});
            return {...dispatchLog.at(-1),no_click_attempts:attempts-1};
        }
        const target=await discover();
        const number=++dispatches;
        if(number>1024)throw new Error('UI mutation dispatch budget exhausted');
        const receipt={dispatch:number,context:target.context,target:target.target.id,started:Date.now(),expression_sha256:require('node:crypto').createHash('sha256').update(expression).digest('hex')};dispatchLog.push(receipt);
        // Never put this evaluation inside document's context-discovery retry loop.
        try{const value=await target.client.evaluate(target.context,expression);if(value!==true)throw new Error('Unknown UI dispatch outcome; no replay: '+number);receipt.completed=Date.now();return {...receipt};}
        catch(error){receipt.error=String(error);throw error;}
    }
    const explorerPredicate="!!document.querySelector('.airk-explorer')",workbenchPredicate='!!document.querySelector(".monaco-workbench")';
    const clickButton=label=>`(()=>{const b=[...document.querySelectorAll('button')].find(n=>n.textContent.trim()===${JSON.stringify(label)});if(!b||b.disabled)return false;b.click();return true;})()`;
    async function quickPick(label,title){
        const diagnostic={title,label,samples:[],views:[]};
        if(pickerDiagnostics.length===8)pickerDiagnostics.splice(1,1);
        pickerDiagnostics.push(diagnostic);
        const body="({title:document.title,visibility:document.visibilityState,text:document.body.innerText.slice(0,16384),text_truncated:document.body.innerText.length>16384})";
        let sampledViews=false,sampledError=false;
        const row=await until(async()=>{
            const result=await workbench(`(()=>{const visible=n=>!!n.getBoundingClientRect().height,clip=(n,max)=>({text:n.innerText.slice(0,max),truncated:n.innerText.length>max});
                const all=[...document.querySelectorAll('.quick-input-widget')],widget=all[0];
                const rows=widget&&visible(widget)&&widget.innerText.includes(${JSON.stringify(title)})?[...widget.querySelectorAll('.monaco-list-row')].filter(row=>visible(row)&&row.innerText.includes(${JSON.stringify(label)})):[];
                const r=rows.length===1?rows[0].getBoundingClientRect():null;
                const notices=[...document.querySelectorAll('.notifications-toasts .notification-list-item,.notifications-center .notification-list-item')].filter(visible),dialogs=[...document.querySelectorAll('.monaco-dialog-box')].filter(visible);
                return {coordinates:r?{x:r.x+r.width/2,y:r.y+r.height/2}:null,diagnostic:{title:document.title,body:clip(document.body,8192),widget_count:all.length,widgets_truncated:all.length>8,widgets:all.slice(0,8).map(w=>{const rows=[...w.querySelectorAll('.monaco-list-row')].filter(visible);return {visible:visible(w),title:w.querySelector('.quick-input-title')?.innerText??null,text:clip(w,4096),row_count:rows.length,rows_truncated:rows.length>16,rows:rows.slice(0,16).map(n=>({text:clip(n,256),focused:n.classList.contains('focused'),aria_label:n.getAttribute('aria-label')}))};}),notification_count:notices.length,notifications_truncated:notices.length>8,notifications:notices.slice(0,8).map(n=>clip(n,1024)),dialog_count:dialogs.length,dialogs_truncated:dialogs.length>4,dialogs:dialogs.slice(0,4).map(n=>clip(n,2048))}};})()`);
            if(result?.value?.diagnostic){
                retainUiDiagnostic(diagnostic.samples,result.value.diagnostic);
                if(!result.value.coordinates&&(!sampledViews||(!sampledError&&result.value.diagnostic.notification_count>0))){
                    const reason=sampledViews?'visible notification after picker nonmatch':'first picker nonmatch';sampledViews=true;sampledError=result.value.diagnostic.notification_count>0;
                    for(const [name,predicate]of [['usage',"document.visibilityState==='visible'&&!!document.querySelector('[data-usage]')"],['explorer',"!!document.querySelector('.airk-explorer')"]]){
                        try{const value=(await document(predicate,body))?.value;diagnostic.views.push({name,reason,value:value??null});}
                        catch(error){diagnostic.views.push({name,reason,observation_unavailable:String(error).slice(0,4096)});}
                    }
                }
            }
            return result?.value?.coordinates?{...result,value:result.value.coordinates}:undefined;
        },`quick pick ${title}: ${label}`);
        await row.client.call('Input.dispatchMouseEvent',{type:'mousePressed',...row.value,button:'left',clickCount:1});
        await row.client.call('Input.dispatchMouseEvent',{type:'mouseReleased',...row.value,button:'left',clickCount:1});
        await delay(budget(100));
        const stillPicking=await workbench(`(()=>{const w=document.querySelector('.quick-input-widget');return !!w?.getBoundingClientRect().height&&w.innerText.includes(${JSON.stringify(title)})&&[...w.querySelectorAll('.monaco-list-row.focused')].some(row=>row.innerText.includes(${JSON.stringify(label)}));})()`);
        if(stillPicking?.value)throw new Error('Quick pick click has an unknown outcome; no fallback dispatch');
    }
    async function confirm(label,required){
        const find=`(()=>{const dialogs=[...document.querySelectorAll('.monaco-dialog-box')].filter(n=>n.getBoundingClientRect().height);if(dialogs.length!==1)return;const dialog=dialogs[0];if(!${JSON.stringify(required)}.every(value=>dialog.innerText.includes(value)))return;const buttons=[...dialog.querySelectorAll('button,.monaco-button')].filter(n=>n.textContent.replace(/&/g,'').trim()===${JSON.stringify(label)});return buttons.length===1?buttons[0]:null;})()`;
        return dispatch(workbenchPredicate,`!!${find}`,`(()=>{const button=${find};if(!button)return false;button.click();return true;})()`,'page');
    }
    // Waits inspect the DOM only. Dispatch a mutating click exactly once: an
    // unknown CDP/native outcome must never resubmit Apply on a polling loop.
    async function click(label,card){
        const find=`(()=>{const roots=${card?`[...document.querySelectorAll('article')].filter(a=>[...a.children].some(n=>/^H[23]$/.test(n.tagName)&&n.textContent.trim()===${JSON.stringify(card)}))`:`[document]`};const b=roots.flatMap(a=>[...a.querySelectorAll('button')]).filter(b=>b.textContent.trim()===${JSON.stringify(label)});return b.length===1&&!b[0].disabled?b[0]:null;})()`;
        return dispatch(explorerPredicate,`!!${find}`,clickDispatchExpression(find),'iframe',true);
    }
    async function fill(button,values){
        const expressions=formFillExpressions(button,values);
        // All exact fields must exist before any setter; a captured-context
        // outcome is still dispatched once and is never automatically replayed.
        await dispatch(explorerPredicate,expressions.ready,expressions.apply);
        await until(async()=>{const found=await service(expressions.readback);return found?.value===true?true:undefined;},'exact private form values before submit');
    }
    async function checkboxes(button,groups){
        const expressions=checkboxFillExpressions(button,groups);
        await dispatch(explorerPredicate,expressions.ready,expressions.apply);
        await until(async()=>(await service(expressions.readback))?.value===true,'exact checkbox readback before submit');
    }
    async function openDetails(summary){
        const find=`[...document.querySelectorAll('details')].filter(d=>d.querySelector('summary')?.textContent.trim()===${JSON.stringify(summary)})`;
        await dispatch(explorerPredicate,`${find}.length===1`,`(()=>{const rows=${find};if(rows.length!==1)return false;rows[0].open=true;return true;})()`);
    }
    async function catalog(){
        const diagnostic=activeReadDiagnostic??beginUiDiagnostic(readDiagnostics,{action:'catalog',native:[],rendered:[]});
        return until(async()=>{const value=(await service("(()=>{const d=[...document.querySelectorAll('details')].find(d=>d.querySelector('summary')?.textContent==='Complete response');if(!d)return;try{return JSON.parse(d.querySelector('pre').textContent);}catch{return;}})()"))?.value;
            // Retain each bounded native response independently of rendered
            // text so diagnostic overhead cannot erase an otherwise valid reply.
            retainUiDiagnostic(diagnostic.native,value??{observation_unavailable:'Complete response not rendered'});
            try{
                const rendered=(await service("({title:document.title,visibility:document.visibilityState,text:document.body.innerText.slice(0,32768),text_truncated:document.body.innerText.length>32768,notices:[...document.querySelectorAll('.notice')].slice(0,8).map(n=>n.innerText.slice(0,2048))})"))?.value;
                retainUiDiagnostic(diagnostic.rendered,rendered??{observation_unavailable:'AIRK document not available'});
            }catch(error){retainUiDiagnostic(diagnostic.rendered,{observation_unavailable:String(error).slice(0,4096)});}
            return value||undefined;},'complete native catalog details');
    }
    async function settled(predicate,previous){
        return until(async()=>{const value=await catalog();if(value.error){if(previous&&value.error===previous.error&&value.generation===previous.generation)return undefined;throw new Error(value.error);}return !value.busy&&predicate(value)?value:undefined;},'native catalog outcome');
    }
    async function afterClick(label,predicate){
        const previous=await catalog();await click(label);
        // Native previews replace their reviewed object without advancing the
        // catalog generation. Require a distinct settled snapshot in either case.
        return settled(value=>JSON.stringify(value)!==JSON.stringify(previous)&&predicate(value));
    }
    async function inspect(kind,id){
        const label=kind==='project'?'Open index set':'Open index';
        const query=`(()=>{const cards=[...document.querySelectorAll('article')].filter(a=>[...a.children].some(n=>n.tagName==='DETAILS'&&n.querySelector('code')?.textContent===${JSON.stringify(id)}));const b=cards.flatMap(a=>[...a.querySelectorAll('button')].filter(n=>n.textContent.trim()===${JSON.stringify(label)}));return b.length===1&&!b[0].disabled?b[0]:null;})()`;
        await dispatch(explorerPredicate,`!!${query}`,`(()=>{const b=${query};if(!b)return false;b.click();return true;})()`);
        return settled(v=>v.detail?.detail?.item?.value?.id===id);
    }
    async function selectWindowScope(request) {
        const state = 'window.__airkSuiteScopeReplies';
        const panel = `[...document.querySelectorAll('.indexing-screen article')].find(a=>a.querySelector('h2')?.textContent==='Search scope')`;
        const refreshEnabled = `[...(${panel})?.querySelectorAll('button')??[]]
            .some(button=>button.textContent==='Refresh choices'&&!button.disabled)`;
        await until(async () => (await service(`!!(${panel})`))?.value, 'the Search scope panel');
        const attached = await service(`(()=>{
            const replies=[];
            const listener=({data})=>{
                if(data?.v!==1||data.type!=='result'||!/^w[0-9]+$/.test(data.requestId))return;
                replies.push(data);
                if(replies.length>16)replies.shift();
            };
            window.addEventListener('message',listener);
            ${state}={replies,listener};
            return true;
        })()`);
        if (!attached?.value) throw Error('Search scope renderer is unavailable');
        const diagnostic = activeReadDiagnostic;
        async function perform(label, status) {
            // Wait for automatic choice hydration before starting a new action's observation.
            await until(async () => (await service(refreshEnabled))?.value, 'Search scope ready for ' + label);
            const reset = await service(`${state}&&(${state}.replies.length=0,true)`);
            if (!reset?.value) throw Error('Search scope renderer changed before ' + label);
            await click(label, 'Search scope');
            return until(async () => {
                const observed = (await service(`({replies:${state}?.replies,settled:${refreshEnabled},
                    error:document.querySelector('.indexing-screen [role="alert"]')?.innerText})`))?.value;
                if (!observed?.replies) throw Error('Search scope renderer changed after ' + label);
                if (!observed.settled) return;
                const result = scopeCommandResult(observed.replies, status);
                if (result) {
                    retainUiDiagnostic(diagnostic.native, result);
                    return result;
                }
                const refusal = observed.replies.find(reply => reply.ok === false);
                if (refusal || observed.error) {
                    const failure = refusal?.error ?? observed.error;
                    retainUiDiagnostic(diagnostic.native, failure);
                    throw Error('Search scope ' + label + ' failed: ' + JSON.stringify(failure));
                }
            }, 'the Search scope result after ' + label);
        }
        try {
            const { view } = await perform('Refresh choices');
            const target = view.searchScope.projects.filter(project => project.name === request.setName);
            if (target.length !== 1 || target[0].id !== request.project) throw Error('The exact fixture index set is missing from Search scope');
            if (view.searchScope.active) {
                const cleared = await perform('Clear search scope', 'scope_released');
                const scope = cleared.view.searchScope;
                if (scope.active || scope.selectedIndexIds.length || scope.selectedProjectIds.length) {
                    throw Error('Search scope retained a selection after Clear');
                }
            }
            await checkboxes('Apply selection',[{legend:'Indexes',names:[]},{legend:'Index sets',names:[request.setName]}]);
            const selected = await perform('Apply selection', 'scope');
            const scope = selected.view.searchScope;
            if (!scope.active || scope.outOfDate || scope.selectedIndexIds.length ||
                scope.selectedProjectIds.length !== 1 || scope.selectedProjectIds[0] !== request.project) {
                throw Error('The applied Search scope does not match the exact fixture index set');
            }
            return selected;
        } finally {
            await service(`(()=>{if(${state}){window.removeEventListener('message',${state}.listener);delete ${state};}})()`);
        }
    }
    async function indexing(request){
        const previous=actionDeadline,previousDiagnostic=activeReadDiagnostic;actionDeadline=editorActionDeadline(deadline);
        const diagnostic=activeReadDiagnostic=beginUiDiagnostic(readDiagnostics,{action:request.action,sequence:request.sequence,native:[],rendered:[]});
        try{return await indexingAction(request);}catch(error){diagnostic.failure=String(error).slice(0,4096);throw error;}
        finally{actionDeadline=previous;activeReadDiagnostic=previousDiagnostic;}
    }
    async function indexingAction(request){
        if(['workbenchRead','workbenchCopy'].includes(request.action)){
            const predicate='document.visibilityState===\'visible\'&&!!document.querySelector(\'textarea[aria-label="Request indexed evidence"]\')';
            const observe=async expression=>(await document(predicate,expression))?.value;
            const diagnostic=activeReadDiagnostic??beginUiDiagnostic(readDiagnostics,{action:request.action,sequence:request.sequence,native:[],rendered:[]});
            return require('./native-editor-workbench.cjs').workbenchAction(request,{
                observe,mutate:(ready,apply)=>dispatch(predicate,ready,apply),
                record:observation=>retainUiDiagnostic(diagnostic.native,observation),
                settle:async()=>{
                    const target=await document(predicate,'true');
                    if(!target)throw Error('Visible Workbench context disappeared after dispatch');
                    const result=await target.client.call('Runtime.evaluate',{contextId:target.context,expression:'new Promise(resolve=>requestAnimationFrame(()=>resolve(true)))',awaitPromise:true,returnByValue:true});
                    if(result.exceptionDetails||result.result?.value!==true)throw Error('Workbench render observation incomplete');
                },
                wait:(expression,label)=>until(async()=>await observe(expression)||undefined,label),
                waitValue:(action,label)=>until(action,label)
            });
        }
        if(request.action==='providerStart'||request.action==='providerStop'){
            if(request.action==='providerStop'&&!/^[a-f0-9]{32}$/.test(request.worker??''))throw new Error('Exact observed model generation required');
            await click('Check status now');
            const started=Date.now();
            const receipt=await click(request.action==='providerStart'?'Start inference helper':'Stop this inference helper');
            const confirmation=request.action==='providerStop'?await confirm('Continue',['Stop in-service model generation',request.worker]):undefined;
            return {started,dispatch:receipt,confirmation,worker:request.worker,mutation_dispatches:1};
        }
        if(request.action==='serviceStop'){
            await click('Check status now');
            const before=await until(async()=>{const found=await service("(()=>{const b=[...document.querySelectorAll('button')].find(n=>n.textContent.trim()==='Stop service');return b&&!b.disabled?{text:document.body.innerText}:false;})()");return found?.value;},'healthy owned fixture Stop control');
            const captureExpression="(()=>{const text=document.querySelector('[data-testid=\"captured-native-lifecycle\"] pre')?.textContent;if(!text)return;return JSON.parse(text);})()";
            const previous=(await service(captureExpression))?.value,started=Date.now();
            const receipt=await click('Stop service'),confirmation=await confirm('Continue',['Stop AIRK on','Instance','native work will drain']);
            const capture=await until(async()=>{const value=(await service(captureExpression))?.value;return value&&value.capturedAt>=started&&value.response?.record?.id!==previous?.response?.record?.id?value:undefined;},'new complete captured native lifecycle response');
            return {preStop:before,dispatch:receipt,confirmation,started,previous_capture:previous??null,capture,requested_binding:{installDir:request.installDir,runtimeSha256:request.runtimeSha256,namespace:request.namespace}};
        }
        if(request.action==='restricted'){
            const result=await until(async()=>(await service("(()=>{if(!document.body.innerText.includes('Restricted Mode'))return;const labels=['Review new index','Apply reviewed index setup','Create index set','Apply selection','Save index set'];return {blocked:![...document.querySelectorAll('button')].some(b=>!b.disabled&&labels.includes(b.textContent.trim())),text:document.body.innerText};})()"))?.value,'actual Restricted Mode view');
            if(!result.blocked)throw new Error('Restricted Mode exposed a native mutation');
            await click('Manage Workspace Trust');return result;
        }
        if(request.action.startsWith('usage')){
            const scoped="document.visibilityState==='visible'&&document.body.innerText.includes('Usage requires Index administration')";
            const admin="document.visibilityState==='visible'&&document.body.innerText.includes('Entire Index history and shared data-root totals')&&document.body.innerText.includes("+JSON.stringify(request.collection??'')+")&&!!document.querySelector('[data-usage=clear]')";
            const report=(predicate,expression)=>document(predicate,expression);
            const reportClick=async(predicate,action)=>{
                const selector=action==='json'?'#open-json':'[data-usage="'+action+'"]';
                return dispatch(predicate,`!!document.querySelector(${JSON.stringify(selector)})&&!document.querySelector(${JSON.stringify(selector)}).disabled`,`(()=>{const b=document.querySelector(${JSON.stringify(selector)});if(!b||b.disabled)return false;b.click();return true;})()`);
            };
            if(request.action==='usageScoped'){
                const result=await until(async()=>(await report(scoped,"({text:document.body.innerText,writeControls:document.querySelectorAll('[data-usage=clear],[data-usage=recording],[data-usage=import]').length})"))?.value,'scoped usage unavailable');
                if(result.writeControls!==0)throw new Error('Scoped Usage exposed administration without explicit choice');return result;
            }
            if(request.action==='usageAdmin')return openUsageAdministration(request,{open:()=>reportClick(scoped,'openIndexAdministration'),choose:quickPick,observe:async()=>{
                try{return await until(async()=>(await report(admin,'({text:document.body.innerText})'))?.value,'explicit broad Index administration',Math.max(1000,budget(180000)-15000));}
                catch(error){
                    // Retain what the editor actually showed instead of a bare timeout.
                    const seen={};
                    for(const [name,predicate]of [['usage',"!!document.querySelector('[data-usage]')"],['usage_visible',"document.visibilityState==='visible'&&!!document.querySelector('[data-usage]')"]]){
                        try{seen[name]=(await report(predicate,"({title:document.title,visibility:document.visibilityState,text:document.body.innerText.slice(0,4096),controls:[...document.querySelectorAll('[data-usage]')].map(n=>n.getAttribute('data-usage')).slice(0,32)})"))?.value??null;}catch(failure){seen[name]={observation_unavailable:String(failure).slice(0,1024)};}
                    }
                    try{seen.workbench=(await workbench("({notifications:[...document.querySelectorAll('.notifications-toasts .notification-list-item,.notifications-center .notification-list-item')].map(n=>n.innerText.slice(0,1024)).slice(0,8),tabs:[...document.querySelectorAll('.tab .label-name')].map(n=>n.innerText.slice(0,256)).slice(0,16),quick:[...document.querySelectorAll('.quick-input-widget')].map(n=>({visible:!!n.getBoundingClientRect().height,text:n.innerText.slice(0,512)})).slice(0,4)})"))?.value??null;}catch(failure){seen.workbench={observation_unavailable:String(failure).slice(0,1024)};}
                    throw new Error(`${error.message}; observed ${JSON.stringify(seen).slice(0,12000)}`);
                }
            }});
            if(request.action==='usageJson'){await reportClick(admin,'json');return {requested:true};}
            if(request.action==='usageClear'){
                await reportClick(admin,'clear');await confirm('Clear history',['Clear all usage history',request.name,'source files and index stay intact']);
                return until(async()=>(await report(admin,"document.body.innerText.includes('No usage recorded yet.')?{cleared:true,text:document.body.innerText}:false"))?.value,'selected entire-Index usage clear');
            }
        }
        switch(request.action){
            case 'connect':
            case 'startService':{
                const receipt=await click(request.action==='startService'?'Start service':'Connect / reconnect');
                const observation=await until(async()=>{
                    const value=(await service("(()=>{const root=document.querySelector('.manage');const text=root?.querySelector('p.muted')?.textContent;const buttons=[...document.querySelectorAll('button')];const connect=buttons.find(b=>b.textContent.trim()==='Connect / reconnect'),stop=buttons.find(b=>b.textContent.trim()==='Stop service');return text?.includes('· connected')&&connect&&!connect.disabled&&stop&&!stop.disabled?{connected:true,text,service:[...document.querySelectorAll('article')].find(a=>a.querySelector('h2')?.textContent==='Service')?.innerText}:undefined;})()"))?.value;
                    return value;
                },'authenticated service connection after explicit action');
                return {...observation,dispatch:receipt};
            }
            case 'page':return afterClick(request.kind==='projects'?'Refresh index sets':'Refresh indexes',v=>!!v.page);
            case 'inspect':return inspect(request.kind,request.id);
            case 'setupDraft':
                await openDetails('Set up a new index');
                for(let count=Number((await service("[...document.querySelectorAll('form')].find(f=>[...f.querySelectorAll('button')].some(b=>b.textContent==='Review new index'))?.querySelectorAll('fieldset').length??0"))?.value);count>0;count--)await click('Remove additional source '+count);
                if(request.additional){await click('Add source location');}
                await fill('Review new index',{'Index name':request.name,'Primary source location':request.source,'New index storage folder':request.storage,'New collection name':request.collection,'Enable native watching after setup':false,...(request.additional?{'Alias':request.additional.alias,'Source location':request.additional.path}:{})});
                return afterClick('Review new index',v=>!!v.setupReview);
            case 'setupApply':return afterClick('Apply reviewed index setup',v=>v.outcome?.status==='catalog_index_setup_applied');
            case 'setCreate':
                await openDetails('Create an index set');await fill('Create index set',{'Index set name':request.name});
                await checkboxes('Create index set',[{legend:'Include indexes',names:[request.indexName]}]);
                return afterClick('Create index set',v=>v.outcome?.status==='index_set_saved'&&v.detail?.detail?.item?.value?.id===v.outcome.id);
            case 'windowScopeSelect':return selectWindowScope(request);
            case 'scopeSelect':{
                await afterClick('Refresh choices',v=>!!v.searchScope);
                // Each explicit selection gets its actual new native grant. Retained
                // transport assertions keep their original immutable selector.
                const select=async(names,predicate)=>{await checkboxes('Apply selection',[{legend:'Indexes',names:[]},{legend:'Index sets',names}]);return afterClick('Apply selection',predicate);};
                const before=await catalog();if(before.searchScope.active)await select([],clearedSearchScope);
                return select([request.setName],v=>v.searchScope?.active&&v.outcome?.status==='search_scope_selected'&&v.outcome.selected.project_ids.length===1&&v.outcome.selected.project_ids[0]===request.project);
            }
            case 'sources':await click('Sources and exclusions');return afterClick('Read Sources',v=>!!v.sources);
            case 'blockDraft':{
                await fill('Prepare permanent-block review',{'Source root':request.root,'Block':'exact','Path relative to the selected root':request.path});
                const previous=JSON.stringify(await catalog());await click('Prepare permanent-block review');let advanced=false;
                // This prepares a read-only review. Return its complete native
                // refusal so the driver can distinguish known non-admission
                // from an unknown Apply; never click Prepare or Apply again here.
                return until(async()=>{const value=await catalog();advanced||=JSON.stringify(value)!==previous;
                    return advanced&&!value.busy&&(value.error||value.review?.request?.operation?.operation==='change_index_policy')?value:undefined;
                },'new native permanent-block review or complete refusal');
            }
            case 'deleteSetDraft':return afterClick('Delete index set',v=>v.review?.request?.operation?.operation==='delete_project');
            case 'renameDraft':await click('Index settings');await openDetails('Rename index');await fill('Preview rename',{'New name':request.name});return afterClick('Preview rename',v=>!!v.review);
            case 'apply':{
                const before=await catalog();if(!before.review)throw new Error('No exact current review before Apply');
                return observeReviewedApply(before.review,{apply:()=>click('Apply reviewed changes'),read:catalog,record:value=>{(activeReadDiagnostic.acceptedApplyObservations??=[]).push(value);},check:async()=>{
                    const previous=await catalog();await click('Check native receipts');
                    return settled(v=>v.generation>previous.generation&&Array.isArray(v.outcome?.receipts),previous);
                }},{deadline:actionDeadline});
            }
            case 'read':return catalog();
            case 'reconcile':{const previous=await catalog();await click('Check native receipts');return settled(v=>v.generation>previous.generation&&Array.isArray(v.outcome?.receipts),previous);}
            case 'staleApply':{
                const original=await catalog(),receipt=await click('Apply reviewed changes');
                const value=await until(async()=>{const v=await catalog();return !v.busy&&(v.error||v.outcome)?v:undefined;},'stale native preview refusal');
                return {...value,ui_dispatch:receipt,original_review:original.review,dispatch_count:1};
            }
            default:throw new Error('Unknown bounded Indexing action');
        }
    }
    async function responseMode(mode){
        await click('Choose terse / full responses');
        await quickPick(mode==='full'?'Full':'Terse (default)','');
        await until(async()=>(await service(`document.body.innerText.includes(${JSON.stringify('MCP response mode: '+mode)})`))?.value,`response mode ${mode}`);
    }
    async function approveRepair(project){
        const ready=`(()=>{const b=[...document.querySelectorAll('button')].find(n=>n.textContent.trim()==='Approve this exact preview');const rows=[...document.querySelectorAll('tr')].filter(r=>r.cells[0]?.textContent===${JSON.stringify(project)});return !!b&&!b.disabled&&rows.length===1&&rows[0].innerText.includes('rebuild');})()`;
        await dispatch(explorerPredicate,ready,clickButton('Approve this exact preview'));
        await confirm('Continue',['Execute this exact native repair preview']);
        await until(async()=>(await service(`(()=>{
            const phase=[...document.querySelectorAll('dt')].find(node=>node.textContent==='Phase'&&node.parentElement.querySelector('dt')?.textContent==='Plan');
            return phase?.nextElementSibling?.textContent==='finished';})()`))?.value,'native repair completion');
        await click('Refresh cached plan rows');
        const result=await until(async()=>(await service(`(()=>{
            const rows=[...document.querySelectorAll('tr')].filter(row=>row.cells[0]?.textContent===${JSON.stringify(project)});
            return rows.length===1&&['succeeded','failed','stale','skipped','canceled'].includes(rows[0].cells[1].textContent)?{phase:rows[0].cells[1].textContent,receipt:rows[0].innerText}:false;})()`))?.value,'native repair final receipt');
        if(result.phase!=='succeeded')throw new Error(`Native editor repair failed: ${result.receipt}`);
    }
    return {dispatch,dispatchReceipts:()=>structuredClone(dispatchLog),diagnostics:()=>({picker:structuredClone(pickerDiagnostics),mutations:structuredClone(mutationDiagnostics),read_observations:structuredClone(readDiagnostics),reads,dispatches}),document,workbench,service,quickPick,confirm,indexing,catalog,click,approveRepair,responseMode,until,close(){for(const client of clients.values())client.close();}};
}
module.exports={editorUi,until,formFillExpressions,checkboxFillExpressions,scopeCommandResult,clearedSearchScope,appliedReviewMatches,observeReviewedApply,privateEditorEnvironment,privateClientEnvironment,openUsageAdministration,retainUiDiagnostic,beginUiDiagnostic,editorActionDeadline,editorRemainingBudget,clickDispatchExpression,retryUnclicked};
