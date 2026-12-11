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
        assert.ok(!message.test(text) || (surface !== 'service' && !text.includes(prior.instance)),surface + ' reported the clean instance as unrecorded');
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
const exitNotice = 'The previous service session ended without a recorded stop';

function verifyServiceExit(observation, control) {
    assert.equal(observation.instance, control.replacement.instance);
    assert.deepEqual(observation.previous_exit ?? null, control.replacement.previous_exit ?? null);
}

function verifyLogExit(records, control) {
    assert.ok(Array.isArray(records), 'The log view has no native record inventory');
    const matching = records.flatMap((row, position) => row.kind === 'previous_instance_ended_without_record' &&
        row.previous_exit?.instance === control.prior.instance ? [position] : []);
    assert.equal(matching.length, Number(control.forced), 'The logs misreported the prior service exit');
    if (control.forced) {
        const row = records[matching[0]];
        assert.equal(row.instance, control.replacement.instance);
        assert.deepEqual(row.previous_exit, control.replacement.previous_exit);
    }
    return matching[0];
}

module.exports = {exitControl,verifyExitText,verifyExitRows,exitNotice,verifyServiceExit,verifyLogExit};

async function combinedExitSummary(directories) {
    assert.equal(directories.length,4,'exit_gate_inputs_missing: supply clean browser/editor and forced browser/editor runs');
    const json = async file => JSON.parse((await fs.readFile(file,'utf8')).replace(/^\uFEFF/,''));
    const controls = [];
    let binding;
    for (const [i,dir] of directories.entries()) {
        const editor = i % 2 === 1, id = editor ? '13.17' : '5.13';
        const summary = await json(path.join(dir,'summary.json'));
        const rows = editor ? summary.result : summary.results;
        const matches = rows.filter(row => row.id === id);
        assert.equal(matches.length,1,'exit_gate_case_missing: ' + id);
        assert.ok(editor ? matches[0].result === 'pass' : matches[0].verdict === 'PASS','exit_gate_case_failed: ' + id);
        const identity = [summary.source,summary.installId,
            (editor ? summary.installedCliSha256 : summary.installed_cli_sha256)?.toLowerCase()];
        assert.match(identity[0],/^[a-f0-9]{40}$/);
        assert.match(identity[1],/^[a-f0-9]{32}$/);
        assert.match(identity[2],/^[a-f0-9]{64}$/);
        if (binding) assert.deepEqual(identity,binding,'exit_gate_binding_changed');
        binding = identity;
        const control = await json(path.join(dir,id,'exit-control.json'));
        assert.equal(control.forced,i >= 2,'exit_gate_mode_mismatch');
        assert.ok(control.prior?.instance && control.replacement?.instance && control.prior.instance !== control.replacement.instance);
        if (editor) assert.deepEqual(control,controls[i - 1],'exit_gate_different_replacement');
        controls.push(control);
    }
    assert.notEqual(controls[0].replacement.instance,controls[2].replacement.instance,'exit_gate_reused_instance');
    return {verdict:'PASS',source:binding[0],install_id:binding[1],clean:controls[0],forced:controls[2]};
}

module.exports.combinedExitSummary = combinedExitSummary;
if (require.main === module) combinedExitSummary(process.argv.slice(2)).then(
    summary => console.log(JSON.stringify(summary,null,2)),
    error => { console.error('exit_gate_failed: ' + error.message); process.exitCode = 1; });
