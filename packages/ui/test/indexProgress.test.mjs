// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import test from 'node:test';
import { fileURLToPath } from 'node:url';

const { build } = createRequire(new URL('../../admin/package.json', import.meta.url))('esbuild');
const output = await build({ entryPoints: [fileURLToPath(new URL('../src/indexProgress.ts', import.meta.url))],
  bundle: true, platform: 'node', format: 'esm', write: false });
const { textIndexCounts, workProgressDisplay } = await import('data:text/javascript;base64,' +
  Buffer.from(output.outputFiles[0].contents).toString('base64'));

test('editor indexing headlines retain observed counts and distinguish missing counts from zero', () => {
    assert.equal(textIndexCounts(1_200, 1_500), '1,200 of 1,500');
    assert.equal(textIndexCounts(0, 5), '0 of 5');
    assert.equal(textIndexCounts(undefined, 5), undefined);
    assert.equal(textIndexCounts(0, undefined), undefined);
});

const progress={current:true,worker:'connected',phase:'preparing',captured:0,extracted:0,committed:32,publications:1,
    elapsedMs:185585,lastAdvanceMs:3571,wait:'No matching native wait observation',phaseTimes:[]};

test('cleanup retains published source work',()=>{
    for (const kind of ['index', 'rebuild']) {
        const view=workProgressDisplay({...progress,phase:'retiring'},kind,'running');
        assert.equal(view.title,'Cleaning up after publication');
        assert.equal(view.stages.find(stage=>stage.active)?.label,'Clean up');
        assert.ok(view.metrics.every(([label])=>!label.includes('Captured')&&!label.includes('extracted')));
        assert.match(view.explanation,/Published results remain separate/);
    }
    assert.ok(workProgressDisplay({...progress,current:false,phase:'retiring'},'index','succeeded').stages.every(stage=>!stage.active));
});

test('source preparation and completed or failed attempts retain their observed counters',()=>{
    const view=workProgressDisplay({...progress,captured:10,extracted:8,total:12},'reconcile','running');
    assert.equal(view.stages.find(stage=>stage.active)?.label,'Prepare');
    assert.deepEqual(view.metrics[0],['Captured files',10]);
    for(const state of ['failed','succeeded']){
        const finished=workProgressDisplay({...progress,phase:'finished'},'index',state);
        assert.equal(finished.title,state==='failed'?'Attempt failed':'Latest attempt completed');assert.ok(finished.stages.every(stage=>!stage.active));
    }
    assert.equal(workProgressDisplay({...progress,phase:'finished'},'index','running').title,'Finishing this attempt','a final worker sample does not invent a successful job outcome');
});
