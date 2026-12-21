// SPDX-License-Identifier: Apache-2.0
// Publish only the prebuilt paths emitted by the release verifier; never rebuild here.
const fs = require('node:fs');
const { publishVSIX } = require('@vscode/vsce');
const [inventory, channel] = process.argv.slice(2);
if (!inventory || !['preview', 'stable'].includes(channel)) { throw new Error('Expected verified inventory and channel.'); }
const paths = JSON.parse(fs.readFileSync(inventory, 'utf8'));
if (!Array.isArray(paths) || paths.length > 4 || new Set(paths).size !== paths.length || paths.some(p => typeof p !== 'string' || !p.endsWith('.vsix'))) {
    throw new Error('Expected at most four verified, unpublished packages.');
}
// The base VSIX (airk-<version>.vsix, no target) holds no installer. It is a build input and never published.
if (paths.some(p => /(^|[\\/])airk-\d+\.\d+\.\d+\.vsix$/.test(p))) {
    throw new Error('A package without a target platform is not published.');
}
if (!paths.length) { console.log('All packages already published and verified.'); }
else { publishVSIX(paths, { azureCredential: true, preRelease: channel === 'preview' })
    .catch(error => { console.error(error); process.exitCode = 1; });
}
