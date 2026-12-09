// SPDX-License-Identifier: Apache-2.0
const patterns = require('./visible-text.json');

function assertPublicText(text, forbidden, surface) {
    const normalize = value => value.toLowerCase().replaceAll('\\', '/');
    const visible = normalize(text);
    const local = visible.replace(/\/{2,}/g, run => run.slice(0, 2));
    const withoutFixture = local.replace(new RegExp(patterns.fixturePath, 'gi'), '');
    if (forbidden.some(value => visible.includes(normalize(value))) ||
        new RegExp(patterns.localPath, 'im').test(withoutFixture)) {
        throw Error(surface + ' shows another catalog entry or a local path. Capture refused.');
    }
}

// The browser and editor pass this function into their capture targets.
function captureText() {
    const controls = [...document.querySelectorAll('input, textarea, select')].filter(node =>
        node.type !== 'password' && node.getClientRects().length &&
        getComputedStyle(node).visibility === 'visible');
    return [document.body.innerText, ...controls.map(node => node.tagName === 'SELECT'
        ? [...node.selectedOptions].map(option => option.label).join('\n') : node.value)].join('\n');
}

module.exports = { assertPublicText, captureText };
