// SPDX-License-Identifier: Apache-2.0
const assert = require('node:assert/strict');
const fs = require('node:fs/promises');
const path = require('node:path');

async function exitControl(c) {
    const {exitReceipt,exitMode} = c.input;
    assert.ok(exitReceipt && ['clean','forced'].includes(exitMode),'exit_probe_input_missing');
    const prefix = exitMode === 'clean' ? '8.5' : '8.6';
    const read = async step => {
        const name = prefix + '-' + step;
        const load = async file => JSON.parse((await fs.readFile(path.join(exitReceipt,file),'utf8')).replace(/^\uFEFF/,''));
        const receipt = await load(name + '.json');
        assert.equal(receipt.id,name);
        assert.equal(receipt.verdict,'PASS','unqualified_exit_probe');
        assert.equal(receipt.stdout,name + '.stdout.txt');
        return (await load(receipt.stdout)).observation;
    };
    const prior = await read('before'), replacement = await read('replacement');
    assert.notEqual(prior.instance,replacement.instance);
    if (exitMode === 'forced') {
        assert.equal(replacement.previous_exit?.instance,prior.instance);
        assert.equal(replacement.previous_exit.process_id,prior.process_id);
    } else assert.equal(replacement.previous_exit ?? null,null);
    const health = (await c.cli(['service','health'])).observation;
    assert.equal(health.instance,replacement.instance,'exit_probe_instance_changed');
    assert.deepEqual(health.previous_exit,replacement.previous_exit,'exit_observation_changed');
    return {prior,replacement,forced:exitMode === 'forced'};
}
function verifyExitText(text, control, surface) {
    const {prior,forced} = control;
    const message = /previous instance ended without a record/i;
    if (forced) {
        assert.match(text,message,surface + ' omitted the previous exit');
        assert.ok(text.includes(prior.instance) && new RegExp('\\bPID\\s+' + prior.process_id + '\\b','i').test(text),
            surface + ' named a different previous process');
    } else {
        assert.ok(!message.test(text) || !text.includes(prior.instance),surface + ' reported the clean instance as unrecorded');
    }
}
function verifyExitRows(rows, control, surface) {
    if (control.forced) {
        const matching = rows.filter(row => /previous instance ended without a record/i.test(row) && row.includes(control.prior.instance));
        assert.ok(matching.length,surface + ' omitted the exit notice for the tested instance');
        for (const row of matching) verifyExitText(row,control,surface);
    } else {
        for (const row of rows) verifyExitText(row,control,surface);
    }
}
module.exports = {exitControl,verifyExitText,verifyExitRows};
