// SPDX-License-Identifier: Apache-2.0
import {strict as assert} from 'node:assert';
import {test} from 'node:test';
import {installedParityValue,assertInstalledEnvelopeParity} from './installedCompletion';

test('installed parity normalizes only declared observation fields without discarding future data or uncertainty',()=>{
    const raw={future:{retained:true},error:{code:'uncertain',retryable:false},allocation:{deadline_ms:900,max_bytes:42},observed_unix_ms:1,delivery_observation:{receipt:{result_digest:'aa',scope_identity:'original'}}};
    const later=structuredClone(raw);later.observed_unix_ms=2;later.allocation.deadline_ms=800;later.delivery_observation.receipt.result_digest='bb';
    assert.deepEqual(installedParityValue(raw),installedParityValue(later));
    later.future.retained=false;assert.notDeepEqual(installedParityValue(raw),installedParityValue(later));
    assert.equal(raw.allocation.deadline_ms,900);assert.equal(raw.delivery_observation.receipt.result_digest,'aa');
    assert.throws(()=>installedParityValue({...raw,allocation:{deadline_ms:0}}),/deadline/);
});

test('full tool envelope comparison asserts negotiated resultType and preserves future transport result fields',()=>{
    const mcp={content:[{type:'text',text:'{"future_native_field":true}'}],isError:false,future_envelope:{retained:true}},cli={...structuredClone(mcp),resultType:'complete'};
    assertInstalledEnvelopeParity(mcp,cli);
    assert.throws(()=>assertInstalledEnvelopeParity(mcp,{...cli,resultType:'unknown'}),/resultType/);
    assert.throws(()=>assertInstalledEnvelopeParity(mcp,{...cli,future_envelope:{retained:false}}),/envelopes/);
});
test('parity treats only validated member verification deadlines as elapsed timing',()=>{
    // Shape retained from an installed Workbench/MCP comparison that differed by one millisecond.
    const member=(deadline:number,effective=deadline)=>({allocation:{deadline_ms:1999,max_bytes:16777216,max_sources:8},index_id:'idx_'+'30'.repeat(16),
        result:{source_verification:{limits:{concurrency:1,deadline_ms:deadline,effective_deadline_ms:effective,hit:[],max_bytes:16777216,max_sources:8}}}});
    assert.deepEqual(installedParityValue(member(1998)),installedParityValue(member(1997,1990)));
    const hit=member(1998) as any;hit.result.source_verification.limits.hit=['deadline'];assert.notDeepEqual(installedParityValue(hit),installedParityValue(member(1998)),'limits hit stay literal');
    assert.throws(()=>installedParityValue(member(2000)),/admitted deadline/);assert.throws(()=>installedParityValue(member(1998,1999)),/admitted deadline/);
    const sources=member(1998) as any;sources.result.source_verification.limits.max_sources=9;assert.throws(()=>installedParityValue(sources),/source\/byte budget/);
    const named={allocation:{deadline_ms:29000,verification_deadline_ms:2000,verification_max_bytes:16777216,verification_max_sources:8},result:member(1998).result};
    assert.deepEqual(installedParityValue(named),installedParityValue({...named,result:member(1500).result}));
});
