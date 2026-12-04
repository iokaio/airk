// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import * as path from 'node:path';
import test from 'node:test';
import type { AirkctlToolSession } from '../airkctl/tools';
import { parseWebviewMessage } from '../workbench/contracts';
import { WindowProjectTree } from '../workbench/evidencePanel';

test('Workbench actions admit only reviewed fields, screens and opaque handles', () => {
    const id='ab'.repeat(16);
    for (const message of [{type:'tree.overview'},{type:'tree.refresh'},{type:'tree.expand',id,more:true},
        {type:'tree.search',id,query:'date'},{type:'management.open',screen:'indexes'},
        {type:'search',kind:'passages',query:'date'},{type:'open',id,target:'source'}]) {
        assert.deepEqual(parseWebviewMessage(message),message);
        assert.equal(parseWebviewMessage({...message,index_ids:['foreign']}),undefined);
    }
    for (const message of [{type:'tree.expand',id,more:1},{type:'tree.search',id:'../file',query:'x'},
        {type:'tree.search',id,query:' '},{type:'management.open',screen:'arbitrary.command'},
        {type:'search',query:'x',kind:'unknown'},{type:'open',id,target:'disk'}]) {
        assert.equal(parseWebviewMessage(message),undefined);
    }
});

test('tree pages keep exact continuations, member cutoffs and the issuing live revision', async () => {
    const project='prj_'+'1'.repeat(32), index='idx_'+'2'.repeat(32), root='src_'+'3'.repeat(32);
    const identity='4'.repeat(64);
    let revision=5, requests=0;
    let answer: (args:Record<string,unknown>)=>Record<string,unknown>;
    const selection=()=>({selection:{owner:'window',catalog_revision:revision,scope_identity:identity},
        index_ids:[index],project_ids:[project]});
    const tree=new WindowProjectTree({
        scope:()=>({scope_identity:identity,window_scope_selection:{namespace:'neutral',index_ids:[index],project_ids:[project],expected_catalog_revision:revision}}),
        names:()=>({revision,projects:[{id:project,name:'Project'}],indexes:[]}),changed() {},
        transport:()=>({close(){},async request(_method:string, params:{arguments:Record<string,unknown>}){
            requests++;
            return {content:[],structuredContent:answer(params.arguments)};
        }}) as unknown as AirkctlToolSession,
    });
    const catalog=(items:unknown[],view:string)=>({schema:'airk.query-scope/1',view,selection:selection(),items});
    const p=tree.snapshot()!.nodes[0];
    const indexRow={index_id:index,name:'Manuscript',membership:{membership:{index_id:index,project_id:project}}};
    answer=args=>{
        assert.equal(args.include_watch,true);
        return {...catalog([{...indexRow,watch_state:'paused'}],'indexes'),truncated:true,cursor:'next-project-page'};
    };
    await tree.expand(p.id,false);
    assert.equal(p.more,true);
    assert.equal(p.partial,true);
    answer=args=>{assert.equal(args.include_watch,true);assert.equal(args.cursor,'next-project-page');return {...catalog([],'indexes'),truncated:true,continuation_unavailable:'size'};};
    await tree.expand(p.id,true);
    assert.equal(p.more,false);
    assert.equal(p.status,'Partial · continuation unavailable');
    const i=p.children![0];
    assert.equal(i.watchLabel,'Watch paused');
    answer=args=>{
        assert.equal(Object.hasOwn(args,'include_watch'),false);
        return catalog([{project_id:project,index_id:index,source_root_id:root,original_root:path.resolve('/fixture'),aliases:[]}],'sources');
    };
    await tree.expand(i.id,false);
    const source=i.children![0];
    answer=()=>({schema:'airk.combined-read/1',selection:selection(),ranking:[],
        publication_vector:{members:[{index_id:index,publication:{token:'publication'}}]},
        members:[{index_id:index,outcome:'complete',result:{structuredContent:{page:{cursor:'native-member-only'}}}}]});
    await tree.expand(source.id,false);
    assert.equal(source.partial,true);
    assert.equal(source.more,false,'a member-only token never resumes the combined operation');
    assert.equal(source.status,'Partial · continuation unavailable');
    revision++;
    const current=tree.snapshot()!.nodes[0];
    assert.notEqual(current.id,p.id);
    await assert.rejects(tree.expand(source.id,true),/no longer current/);
    assert.equal(requests,4);
    for (const watch_state of [undefined, null, 'unexpected', 'constructor']) {
        answer=()=>catalog([{...indexRow,watch_state}],'indexes');
        await tree.expand(current.id,false);
        assert.equal(current.children,undefined);
        assert.match(current.problem ?? '',/no recognized watch state/);
    }
    const watchStates = [
        ['watching', 'Watching'], ['paused', 'Watch paused'],
        ['not_watching', 'Not watching'], ['unavailable', 'Watch unavailable'],
    ];
    for (const [watch_state,label] of watchStates) {
        const projectNode=tree.snapshot()!.nodes[0];
        answer=()=>catalog([{...indexRow,watch_state}],'indexes');
        await tree.expand(projectNode.id,false);
        assert.equal(projectNode.children?.[0].watchLabel,label);
        revision++;
    }
    const pending=tree.snapshot()!.nodes[0];
    answer=()=>{const result=catalog([],'indexes'); revision++; return result;};
    await tree.expand(pending.id,false);
    assert.equal(pending.children,undefined,'a late page must never become visible');
    assert.equal(tree.snapshot()!.nodes[0].children,undefined);
});
