// SPDX-License-Identifier: Apache-2.0
// The Python driver constructs/verifies the stage; VSCE alone creates the base
// VSIX, which names no platform. scripts/package-vsix.py adds one target's installer.
const { createVSIX } = require('@vscode/vsce');
const [stage, output, channel = 'stable', ...extra] = process.argv.slice(2);
if (!stage || !output || extra.length) { throw new Error('Expected stage, output path and optional channel.'); }
if (!['preview', 'stable'].includes(channel)) { throw new Error('Expected preview or stable channel.'); }
// The extension has no npm dependency at run time.
createVSIX({ cwd: stage, packagePath: output, dependencies: false,
    followSymlinks: false, rewriteRelativeLinks: false, preRelease: channel === 'preview' })
    .catch(error => { console.error(error); process.exitCode = 1; });
