// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import test from 'node:test';
import { fileURLToPath } from 'node:url';

const { build } = createRequire(new URL('../../admin/package.json', import.meta.url))('esbuild');
const output = await build({ entryPoints: [fileURLToPath(new URL('../src/indexProgress.ts', import.meta.url))],
  bundle: true, platform: 'node', format: 'esm', write: false });
const { textIndexCounts, vectorBuildDisplay, workProgressDisplay } = await import('data:text/javascript;base64,' +
  Buffer.from(output.outputFiles[0].contents).toString('base64'));

test('editor indexing headlines retain observed counts and distinguish missing counts from zero', () => {
    assert.equal(textIndexCounts(1_200, 1_500), '1,200 of 1,500');
    assert.equal(textIndexCounts(0, 5), '0 of 5');
    assert.equal(textIndexCounts(undefined, 5), undefined);
    assert.equal(textIndexCounts(0, undefined), undefined);
});

const vectorWork={current:true,worker:'connected',phase:'preparing',captured:0,extracted:0,committed:32,publications:1,
    semanticUnits:10511,elapsedMs:185585,lastAdvanceMs:3571,wait:'No matching native wait observation',phaseTimes:[]};

test('semantic preparation shows real semantic work rather than zero source-file counters',()=>{
    const view=workProgressDisplay(vectorWork,'vectors','running');
    assert.match(view.title,/semantic index batch/);
    assert.deepEqual(view.metrics,[['Files committed this attempt',32],['Batches published this attempt',1]]);
    assert.deepEqual(view.details,[['Semantic units',10511]]);
    assert.equal(view.stages.find(stage=>stage.active)?.label,'Prepare & build');
    assert.match(view.explanation,/already indexed content/);
    assert.match(view.explanation,/earlier attempts/);
    assert.equal(workProgressDisplay({...vectorWork,semanticUnits:undefined},'vectors','running').details[0][1],undefined,'unknown semantic work is not zero');
});

test('cleanup retains published work and is active for both source and vector jobs',()=>{
    for(const kind of ['index','vectors']){
        const view=workProgressDisplay({...vectorWork,phase:'retiring'},kind,'running');
        assert.equal(view.title,'Cleaning up after publication');
        assert.equal(view.stages.find(stage=>stage.active)?.label,'Clean up');
        assert.ok(view.metrics.every(([label])=>!label.includes('Captured')&&!label.includes('extracted')));
        assert.match(view.explanation,/Published results remain separate/);
    }
    assert.ok(workProgressDisplay({...vectorWork,current:false,phase:'retiring'},'vectors','succeeded').stages.every(stage=>!stage.active));
});

test('source preparation and completed or failed attempts retain their observed counters',()=>{
    const view=workProgressDisplay({...vectorWork,captured:10,extracted:8,total:12},'reconcile','running');
    assert.equal(view.stages.find(stage=>stage.active)?.label,'Prepare');
    assert.deepEqual(view.metrics[0],['Captured files',10]);
    for(const state of ['failed','succeeded']){
        const finished=workProgressDisplay({...vectorWork,phase:'finished'},'vectors',state);
        assert.equal(finished.title,state==='failed'?'Attempt failed':'Latest attempt completed');assert.ok(finished.stages.every(stage=>!stage.active));
        assert.equal(finished.details[0][1],10511);
    }
    assert.equal(workProgressDisplay(vectorWork,'model_setup','running').metrics.length,0);
    assert.equal(workProgressDisplay({...vectorWork,phase:'finished'},'vectors','running').title,'Finishing this attempt','a final worker sample does not invent a successful job outcome');
});

test('uses live counts only with the matching running vector observation', () => {
    const progress = {
        observation: { job: { kind: 'vectors', state: 'running' }, observed_unix_ms: Date.UTC(2026, 0, 1, 1, 2, 3),
          progress: { elapsed_ms: 3000, last_advance_age_ms: 1000, completed_semantic_units: 480 } },
    };
    assert.deepEqual(vectorBuildDisplay(progress), {
        headline: 'Building vectors · started 01:02:00 UTC · last activity 01:02:02 UTC',
        semanticUnits: 480,
    });
    assert.deepEqual(vectorBuildDisplay({ ...progress, vector_counts: {
        vector_completed_files: 9, vector_selected_files: 32,
    } }), { headline: 'Vectors: 9 of 32 files', semanticUnits: 480, files: { done: 9, total: 32 } });
    for (const counts of [[0, 0], [33, 32]]) {
        assert.equal(vectorBuildDisplay({ ...progress, vector_counts: {
            vector_completed_files: counts[0], vector_selected_files: counts[1],
        } }).headline, 'Building vectors · started 01:02:00 UTC · last activity 01:02:02 UTC');
    }
    const pending = { pending_job: { kind: 'vectors', state: 'running' },
      vector_counts: { vector_completed_files: 9, vector_selected_files: 32 } };
    assert.equal(vectorBuildDisplay(pending).headline, 'Building vectors · started not yet reported · last activity not yet reported');
    assert.equal(vectorBuildDisplay({ ...pending, observation: { job: { kind: 'index', state: 'running' } } }), undefined);
    assert.equal(vectorBuildDisplay({ observation: { job: { kind: 'index', state: 'running' } } }), undefined);
    assert.equal(vectorBuildDisplay({ observation: { job: { kind: 'vectors', state: 'succeeded' } } }), undefined);
});
