// SPDX-License-Identifier: Apache-2.0
const assert = require('node:assert/strict');
const test = require('node:test');
const { runInNewContext } = require('node:vm');
const cases = require('./visible-text-cases.json');
const { assertPublicText, captureText } = require('./visibleText.cjs');

test('release captures reject visible local paths and allow only the fictional project root', () => {
    const forbidden = ['another catalog name'];
    for (const value of cases.safe) assert.doesNotThrow(() => assertPublicText(value, forbidden, 'Fixture'));
    for (const value of cases.unsafe) {
        assert.throws(() => assertPublicText(value, forbidden, 'Fixture'),
            { message: 'Fixture shows another catalog entry or a local path. Capture refused.' });
    }
});

test('capture includes a visible path typed into a control', () => {
    const field = { tagName: 'INPUT', type: 'text', value: 'D:\\local\\project', getClientRects: () => [{}] };
    const hidden = { ...field, value: 'hidden', getClientRects: () => [] };
    const document = { body: { innerText: 'AIRK' }, querySelectorAll: () => [field, hidden] };
    const visible = runInNewContext('(' + captureText.toString() + ')()', {
        document, getComputedStyle: () => ({ visibility: 'visible' }),
    });
    assert.equal(visible, 'AIRK\n' + field.value);
    assert.throws(() => assertPublicText(visible, [], 'Fixture'), /Capture refused/);
});
