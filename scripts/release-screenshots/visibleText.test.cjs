// SPDX-License-Identifier: Apache-2.0
const assert = require('node:assert/strict');
const test = require('node:test');
const cases = require('./visible-text-cases.json');
const { assertPublicText } = require('./visibleText.cjs');

test('release captures reject visible local paths and allow only the fictional project root', () => {
    const forbidden = ['another catalog name'];
    for (const value of cases.safe) assert.doesNotThrow(() => assertPublicText(value, forbidden, 'Fixture'));
    for (const value of cases.unsafe) {
        assert.throws(() => assertPublicText(value, forbidden, 'Fixture'),
            { message: 'Fixture shows another catalog entry or a local path. Capture refused.' });
    }
});
