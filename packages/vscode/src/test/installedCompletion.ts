// SPDX-License-Identifier: Apache-2.0
/** Test-only contracts for actual installed UI/configuration observations. */
import {strict as assert} from 'node:assert';
type Row=Record<string,any>;

/** Same declared observation-only normalization as scripts/http_fixture.py.
 * Callers retain raw replies and validate native delivery/scope BEFORE comparing.
 * Unknown fields, failure/retry state, publications and all byte budgets remain. */
export function installedParityValue(value:any):any {
    if(Array.isArray(value))return value.map(installedParityValue);
    if(!value||typeof value!=='object')return value;
    const timing=new Set(['request_id','observed_unix_ms','observed_from_unix_ms','observed_to_unix_ms','cache_age_ms','cached','elapsed_ms']);
    const result:Row=Object.fromEntries(Object.entries(value).filter(([key])=>!timing.has(key)).map(([key,item])=>[key,installedParityValue(item)]));
    if(result.allocation&&Object.hasOwn(result.allocation,'deadline_ms')){assert.ok(Number.isSafeInteger(result.allocation.deadline_ms)&&result.allocation.deadline_ms>0,'Original allocation deadline must be positive');result.allocation.deadline_ms=0;}
    if(result.delivery_observation?.receipt)delete result.delivery_observation.receipt.result_digest;
    // Separate requests report different remaining verification windows. As in
    // the native parity fixture (docs/product/interfaces/read-interface-parity.md), only a member's
    // source_verification deadline observations are elapsed timing, and only after
    // they are validated against that member's admitted verification allocation.
    const limits=result.result?.source_verification?.limits,admitted=value.allocation;
    if(admitted&&typeof admitted==='object'&&limits&&typeof limits==='object'&&Object.hasOwn(limits,'effective_deadline_ms')){
        const window=Object.hasOwn(admitted,'verification_deadline_ms')?admitted.verification_deadline_ms:admitted.deadline_ms;
        const sources=Object.hasOwn(admitted,'verification_max_sources')?admitted.verification_max_sources:admitted.max_sources;
        const bytes=Object.hasOwn(admitted,'verification_max_bytes')?admitted.verification_max_bytes:admitted.max_bytes;
        assert.ok([window,limits.deadline_ms,limits.effective_deadline_ms].every(item=>Number.isSafeInteger(item)&&item>=0)&&window<=30000
            &&limits.effective_deadline_ms<=limits.deadline_ms&&limits.deadline_ms<=window,'Verification receipt exceeded its admitted deadline');
        assert.ok(Number.isSafeInteger(limits.max_sources)&&Number.isSafeInteger(limits.max_bytes)&&limits.max_sources<=sources&&limits.max_bytes<=bytes,'Verification receipt exceeded its admitted source/byte budget');
        limits.deadline_ms=0;limits.effective_deadline_ms=0;
    }
    // Native JSON text content and structuredContent describe the same result.
    if(Array.isArray(result.content))result.content=result.content.map((block:Row)=>{if(block.type!=='text'||typeof block.text!=='string')return block;let text:any;try{text=JSON.parse(block.text);}catch{return block;}return {...block,text:installedParityValue(text)};});
    return result;
}
export function assertInstalledEnvelopeParity(mcp:Row,cli:Row):void {
    const envelope=(raw:Row)=>{
        assert.ok(Array.isArray(raw.content),'Complete original tool envelope required');
        if(Object.hasOwn(raw,'resultType'))assert.equal(raw.resultType,'complete','Only negotiated complete resultType may differ');
        const copy={...raw};delete copy.resultType;return installedParityValue(copy);
    };
    assert.deepEqual(envelope(mcp),envelope(cli),'Complete native/MCP tool envelopes including future fields');
}
