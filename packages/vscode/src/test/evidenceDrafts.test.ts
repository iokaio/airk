// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { runInNewContext } from 'node:vm';
import test from 'node:test';
import { evidenceScript } from '../workbench/evidenceWebview';

function panel() {
    const listeners = new Map<string, () => void>();
    const elements = new Map<string, { value: string }>();
    const sent: unknown[] = [];
    const get = (id: string) => {
        if (!elements.has(id)) elements.set(id, { value: '', addEventListener: (event: string, fn: () => void) => listeners.set(id + event, fn),
            append(option: { value: string }) { if (!this.value) this.value = option.value; } } as { value: string });
        return elements.get(id)!;
    };
    runInNewContext(evidenceScript, { $: get, document: { createElement: () => ({}) }, send: (message: unknown) => sent.push(message) });
    return { get, fire(id: string, event: string) { listeners.get(id + event)!(); }, sent };
}

test('unfinished native arguments survive tool switches in one panel and Reset affects only the active tool', () => {
    const first = panel();
    const tool = first.get('evidenceTool'), args = first.get('evidenceArgs'), initialTool = tool.value, initialArgs = args.value;
    args.value = '{"limit":17';
    first.fire('evidenceArgs', 'input');
    tool.value = 'airk_references'; first.fire('evidenceTool', 'change');
    args.value = '{"name":"reference"}'; first.fire('evidenceArgs', 'input');
    tool.value = initialTool; first.fire('evidenceTool', 'change');
    assert.equal(args.value, '{"limit":17');
    first.fire('resetEvidence', 'click');
    assert.equal(args.value, initialArgs);
    tool.value = 'airk_references'; first.fire('evidenceTool', 'change');
    assert.equal(args.value, '{"name":"reference"}');
    assert.deepEqual(first.sent, []);
    assert.equal(panel().get('evidenceArgs').value, initialArgs);
});
