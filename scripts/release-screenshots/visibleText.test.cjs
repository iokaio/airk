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

test('a folder that the capture made may be shown, but nothing below or beside it', () => {
    const check = text => assertPublicText(text, [], 'Fixture', ['D:\\shots (1)\\payout']);
    for (const text of ['D:\\shots (1)\\payout', 'Exporter\nD:\\shots (1)\\payout\nReady', 'Folder: D:/shots (1)/payout.']) assert.doesNotThrow(() => check(text), text);
    for (const text of ['D:\\shots (1)\\payout\\index', 'D:\\shots (1)\\payout-2', 'D:\\shots (1)', 'D:\\shots 1\\payout', 'D:\\shots (1)\\payout\nD:\\other']) assert.throws(() => check(text), /Capture refused/, text);
});
