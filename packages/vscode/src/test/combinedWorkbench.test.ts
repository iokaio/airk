// SPDX-License-Identifier: Apache-2.0
import { strict as assert } from 'node:assert';
import { test } from 'node:test';
import * as path from 'node:path';
import { comparePublicationVector } from '../publications';

import { combinedReadDetails, evidenceRows, object, type Value } from '../evidenceRows';
import { readResultBody } from '../nativeMetadataCodec';

const project=(n:number)=>'prj_'+n.toString(16).padStart(2,'0').repeat(16);
const index=(n:number)=>'idx_'+n.toString(16).padStart(2,'0').repeat(16);
const source=(n:number)=>'src_'+n.toString(16).padStart(2,'0').repeat(16);
const hash='11'.repeat(32),origin={owner:'window',scope_identity:'04'.repeat(32),catalog_revision:7};
const publication=(n:number)=>({collection:'fixture',incarnation:'12'.repeat(16),generation:n,revision:hash,token:`airk-r1:${'12'.repeat(16)}:${n}:${hash}`});
function combined():Value {
    const hit={citation:{path:'same.md',content_hash:hash,start_line:1,end_line:1,location:{Lines:{start:1,end:1}}},text:'original excerpt',truncated:false};
    const native={publication:publication(1),hits:[hit],execution:{version:1,requested_mode:'default',served_mode:'lexical',incomplete:true,incomplete_reason:'helper_unavailable'},future_observation:{retained:true}};
    const members=[1,2].map(n=>({index_id:index(n),allocation:{limit:1,max_bytes:1024},outcome:'complete',result:{content:[{type:'text',text:JSON.stringify(native)}],structuredContent:structuredClone(native),isError:false}}));
    return {schema:'airk.combined-read/1',selection:{project_ids:[project(1),project(2)],index_ids:[index(1),index(2)],selection:structuredClone(origin),member_availability:'report',identity:'23'.repeat(32)},rank_policy:'airk.rank-fusion.rrf-equal/1',members,
        publication_vector:{authority:hash,observed_from_unix_ms:1,observed_to_unix_ms:2,members:[1,2].map(n=>({index_id:index(n),publication:publication(1)}))},
        ranking:[1,2].map((n,i)=>({result_pointer:`/members/${i}/result/structuredContent/hits/0`,index_id:index(n),local_rank:0,rank_contribution:1/61,
            origin:{index_id:index(n),source_root_id:source(n),source_relative_path:'same.md',project_ids:[project(n)],publication:publication(1)}})),partial:false,truncated:false};
}

test('publication vectors compare only the same authority and member set and disclose mixed order',()=>{
    const observation=(a:number,b:number)=>({authority:'trusted-host',vector:{authority:hash,members:[{index_id:index(1),publication:publication(a)},{index_id:index(2),publication:publication(b)}]}});
    assert.equal(comparePublicationVector(observation(1,1),observation(2,2)),'older');assert.equal(comparePublicationVector(observation(2,2),observation(1,1)),'newer');
    assert.equal(comparePublicationVector(observation(1,2),observation(2,1)),'mixed');assert.equal(comparePublicationVector(observation(1,1),observation(1,1)),'equal');
    const other=observation(1,1);other.vector.members[1].index_id=index(3);assert.equal(comparePublicationVector(observation(1,1),other),'different');
    const missing=observation(1,1);(missing.vector.members[1] as unknown as Value).publication=null;assert.equal(comparePublicationVector(observation(1,1),missing),'unknown');
    const changed=observation(1,1);changed.vector.authority='13'.repeat(32);assert.equal(comparePublicationVector(observation(1,1),changed),'different');
});

test('combined file rows preserve the native virtual path separately from the source-relative origin',()=>{
    const result=combined(),member=(result.members as Value[])[0];
    readResultBody(member.result).paths=['@external/same.rs'];
    result.ranking=[{result_pointer:'/members/0/result/structuredContent/paths/0',index_id:index(1),local_rank:0,rank_contribution:1/61,
        origin:{index_id:index(1),source_root_id:source(1),project_ids:[project(1)],source_relative_path:'same.rs',publication:publication(1)}}];
    const rows=evidenceRows(result);assert.equal(rows.length,1);assert.equal(rows[0].path,'@external/same.rs');
    assert.equal(object(rows[0].origin).source_relative_path,'same.rs');
});

test('all seventy-two canonical step reports retain later combined evidence and final member checks',()=>{
    const result=combined(),steps=Array.from({length:72},(_,i)=>({id:'step-'+i,tool:'search',status:i===71?'complete':'failed',result:i===71?result:{error:{code:'skipped'}}}));
    const checks={schema:'airk.combined-verification/1',scope_identity:'34'.repeat(32),members:[{index_id:index(1),result:{source_verification:{status:'partial',unknown_future_check:true}}}],partial:true};
    const envelope={status:'partial',executed:true,steps,member_verification:checks};
    assert.equal(evidenceRows(envelope).length,2);assert.equal(evidenceRows(envelope)[0].step,'step-71');
    assert.ok(combinedReadDetails(envelope).some(detail=>detail.step==='step-71'));assert.deepEqual(combinedReadDetails(envelope).at(-1)?.result,checks);
});
