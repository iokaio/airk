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
    const actionDeadline=deadline;
    let reads=0,dispatches=0;const dispatchLog=[],pickerDiagnostics=[],mutationDiagnostics=[],readDiagnostics=[];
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
                const diagnostic=beginUiDiagnostic(readDiagnostics,{action:'document',native:[],rendered:[]});
                retainUiDiagnostic((diagnostic.connections??=[]),{target:{id:target.id,endpoint:target.webSocketDebuggerUrl},error:String(error),recheck});
                if(recheck.state==='absent')continue;
                throw error;
            }clients.set(target.id,client);}
            for(const context of client.contexts){try{if(await client.evaluate(context,predicate))return {value:await client.evaluate(context,expression),client,context,target};}
                catch(error){if(/CDP socket closed/.test(String(error))){client.close();clients.delete(target.id);break;}if(!/CDP timeout: Runtime.evaluate|Cannot find context|navigated or closed/.test(String(error)))throw error;}}
        }
    }
    const workbench=expression=>document('!!document.querySelector(".monaco-workbench")',expression,'page');
    const management=expression=>document("document.title==='AIRK Management (v2)' && !!document.querySelector('#readiness')",expression);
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
    const workbenchPredicate='!!document.querySelector(".monaco-workbench")';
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
                    for(const [name,predicate]of [['management',"document.title==='AIRK Management (v2)'"],['workbench',"!!document.querySelector('#evidenceDesk')"]]){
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
    return {dispatch,dispatchReceipts:()=>structuredClone(dispatchLog),diagnostics:()=>({picker:structuredClone(pickerDiagnostics),mutations:structuredClone(mutationDiagnostics),read_observations:structuredClone(readDiagnostics),reads,dispatches}),document,workbench,management,quickPick,confirm,until,close(){for(const client of clients.values())client.close();}};
}
module.exports={editorUi,until,privateEditorEnvironment,privateClientEnvironment,retainUiDiagnostic,beginUiDiagnostic,editorActionDeadline,editorRemainingBudget,clickDispatchExpression,retryUnclicked};
