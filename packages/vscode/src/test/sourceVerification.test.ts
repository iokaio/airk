// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import test from 'node:test';
import {readFileSync} from 'node:fs';
import {resolve} from 'node:path';
import {nativeSavedSourceState,nativeVerification,verificationLabel} from '../sourceVerification';
import { checkEvidenceCitations } from '../workbench/evidenceReads';

import type { Value } from '../evidenceRows';

function receipt():Value {
    const fixtures=JSON.parse(readFileSync(resolve(__dirname,'../../../../docs/research/contracts-v190/fixtures.json'),'utf8'));
    return structuredClone(fixtures.receipt_cases.find((entry:any)=>entry.name==='single_index_match_and_supplement').value);
}
test('explicit native file checks require exact source, expected hash and publication bindings',()=>{
    const check=receipt(),source=(check.sources as Value[])[0],origin=(check.origins as Value[])[0];
    const info={content_hash:source.expected_hash,source:{root:source.original_root,relative_path:source.source_relative_path},source_verification:check};
    assert.equal(nativeSavedSourceState(info,String(source.expected_hash),String(origin.publication)),'matches_index');
    for(const changed of [undefined,'airk-r1:wrong'])assert.equal(nativeSavedSourceState(info,String(source.expected_hash),changed),'unchecked');
    assert.equal(nativeSavedSourceState(info,'b'.repeat(64),String(origin.publication)),'unchecked');
    assert.equal(nativeSavedSourceState({...info,source:{...info.source,root:'/different'}},String(source.expected_hash),String(origin.publication)),'unchecked');
    const ambiguous=structuredClone(check);(ambiguous.sources as Value[]).push(structuredClone(source));
    assert.equal(nativeSavedSourceState({...info,source_verification:ambiguous},String(source.expected_hash),String(origin.publication)),'unchecked');
    for(const [state,expected] of [['mismatch','changed_since_index'],['missing','missing']] as const){
        const failed=structuredClone(check);(failed.sources as Value[])[0].state=state;
        assert.equal(nativeSavedSourceState({...info,source_verification:failed},String(source.expected_hash),String(origin.publication)),expected);
    }
});

test('dated verification display keeps zero, partial, malformed and historical observations distinct',()=>{
    const check=receipt();
    assert.match(verificationLabel(check),/verified at 1970-01-01T00:00:01.010Z: 1 referenced source/);
    for(const changed of [{status:'partial'},{source_rows_omitted:1},{inventory_complete:false},{publication_fence:'expired'},{requirements_satisfied:false},{observed_to_unix_ms:-1},{origins:[]},{counts:{...check.counts as Value,references:0}}]){
        assert.match(verificationLabel({...check,...changed}),/verification incomplete/);
    }
    const forged=structuredClone(check);(forged.sources as Value[])[0].observed_hash='b'.repeat(64);
    assert.match(verificationLabel(forged),/verification incomplete/);
    assert.equal(nativeVerification({schema:'unknown'}),undefined);
    const empty={...check,status:'not_applicable',counts:{references:0,requested_sources:0,matched_sources:0},sources:[],references:[]};
    assert.match(verificationLabel(empty),/No returned saved-source references/);
    // Rendering and later reopening keep the original date, never Date.now().
    assert.equal(verificationLabel(check),verificationLabel(structuredClone(check)));
});

test('citation checks read verified structured member results without a redundant text envelope', async () => {
    const check = receipt(), source = (check.sources as Value[])[0], origin = (check.origins as Value[])[0];
    const info = {
        publication: { token: origin.publication }, content_hash: source.expected_hash, indexed_lines: 120,
        source: { root: source.original_root, relative_path: source.source_relative_path }, source_verification: check,
    };
    const requestPath = String(source.source_relative_path);
    const result = await checkEvidenceCitations(requestPath + ':12', async request => {
        assert.deepEqual(request, { tool: 'airk_file_info', arguments: { path: requestPath, verification: 'report' } });
        const payload = { members: [{ index_id: 'idx_' + '3'.repeat(32), outcome: 'complete', result: { structuredContent: info } }] };
        return { observation: { request, response: payload }, payload };
    });
    assert.equal(result.checks[0].members[0].state, 'matches_index');
    assert.equal(result.checks[0].citation.path, requestPath);
});
