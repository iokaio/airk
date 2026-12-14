// SPDX-License-Identifier: Apache-2.0
// Discover extension tests from authored files and run their exact emitted counterparts.
const { lstatSync, readdirSync } = require('node:fs');
const { join } = require('node:path');
const { spawnSync } = require('node:child_process');

function currentTests(root) {
    const sourceDir = join('src', 'test');
    const names = readdirSync(join(root, sourceDir), { withFileTypes: true })
        .filter(entry => entry.isFile() && /\.test\.(ts|mjs)$/.test(entry.name))
        .map(({ name }) => name.endsWith('.ts')
            ? join('out', 'test', name.replace(/\.ts$/, '.js'))
            : join(sourceDir, name))
        .sort();
    if (!names.length) throw new Error('No authored extension tests found');
    for (const name of names) {
        if (!lstatSync(join(root, name), { throwIfNoEntry: false })?.isFile()) {
            throw new Error('Missing compiled extension test: ' + name);
        }
    }
    return names;
}

module.exports = { currentTests };
if (require.main === module) {
    const root = join(__dirname, '..');
    const tests = [...currentTests(root), join('scripts', 'management-dom.test.mjs'), join('scripts', 'old-names.test.mjs')];
    const child = spawnSync(process.execPath, ['--test', ...tests], { cwd: root, stdio: 'inherit' });
    if (child.error) throw child.error;
    process.exitCode = child.status ?? 1;
}
