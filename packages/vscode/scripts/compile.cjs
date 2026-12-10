// SPDX-License-Identifier: Apache-2.0
// Build and seal the extension's disposable output directory.
const { spawnSync } = require('node:child_process');
const { createHash } = require('node:crypto');
const fs = require('node:fs');
const path = require('node:path');

const extension = path.resolve(__dirname, '..');
const repository = path.resolve(extension, '../..');
const receiptName = '.compile-receipt.json';
const inputs = [
    'packages/vscode/src',
    'packages/vscode/package.json',
    'packages/vscode/package-lock.json',
    'packages/vscode/tsconfig.json',
    'packages/vscode/tsconfig.webview.json',
    ...['compile', 'build-metadata-codec', 'build-legacy-shim', 'build-bootstrap', 'build-explorer']
        .map(name => 'packages/vscode/scripts/' + name + '.cjs'),
    'packages/ui/src',
    'packages/ui/generated/help-manifest.json',
    'packages/admin/src',
    'packages/contracts-gen',
    'crates/airk-mcp/src/help/content.json',
    'crates/airk-service/src/setup_role/predecessor_roster/legacy_shim.ps1',
    'third_party/bootstrap/sigstore-js-LICENSE.txt',
    'third_party/bootstrap/sigstore-js-license-provenance.json',
];

function outputDirectory(project) {
    const out = path.join(fs.realpathSync(project), 'out');
    const existing = fs.lstatSync(out, { throwIfNoEntry: false });
    if (existing && (!existing.isDirectory() || existing.isSymbolicLink() || fs.realpathSync(out) !== out)) {
        throw new Error('Extension output is not a real project-owned out directory');
    }
    return out;
}

function prepareOutput(project) {
    const out = outputDirectory(project);
    if (fs.existsSync(out)) fs.rmSync(out, { recursive: true });
    fs.mkdirSync(out);
    return out;
}

function fingerprint(root, names) {
    const hash = createHash('sha256');
    function visit(name) {
        const file = path.join(root, name);
        const info = fs.lstatSync(file);
        if (info.isDirectory()) {
            for (const child of fs.readdirSync(file).sort()) {
                if (child !== receiptName || name !== '.') visit(path.join(name, child));
            }
        } else if (info.isFile()) {
            hash.update(name.split(path.sep).join('/')).update('\0');
            hash.update(createHash('sha256').update(fs.readFileSync(file)).digest());
        } else {
            throw new Error('Unexpected compiled extension input or output: ' + name);
        }
    }
    for (const name of names) visit(name);
    return hash.digest('hex');
}

function sealOutput(out, sourceDigest) {
    const receipt = { source: sourceDigest, output: fingerprint(out, ['.']) };
    fs.writeFileSync(path.join(out, receiptName), JSON.stringify(receipt) + '\n', { flag: 'wx' });
}

function checkOutput(project, expectedSource) {
    try {
        const out = outputDirectory(project);
        const receiptPath = path.join(out, receiptName);
        if (!fs.lstatSync(receiptPath).isFile()) throw new Error('compile receipt is not a regular file');
        const receipt = JSON.parse(fs.readFileSync(receiptPath, 'utf8'));
        if (receipt.source !== expectedSource) throw new Error('source bytes changed since compilation');
        if (receipt.output !== fingerprint(out, ['.'])) throw new Error('compiled files changed since compilation');
    } catch (error) {
        throw new Error('Compiled extension is stale or missing. Run npm run compile --prefix packages/vscode. ' + error.message);
    }
}

function run(script, ...args) {
    const child = spawnSync(process.execPath, [script, ...args], { cwd: extension, stdio: 'inherit' });
    if (child.error) throw child.error;
    if (child.status !== 0) throw new Error(script + ' failed with ' + (child.signal ?? child.status));
}

function compile() {
    const out = prepareOutput(extension);
    const tsc = require.resolve('typescript/bin/tsc');
    run('scripts/build-metadata-codec.cjs');
    const source = fingerprint(repository, inputs);
    run(tsc, '-p', '.');
    run('scripts/build-legacy-shim.cjs');
    run('scripts/build-bootstrap.cjs');
    run(tsc, '-p', 'tsconfig.webview.json');
    run('scripts/build-explorer.cjs');
    if (fingerprint(repository, inputs) !== source) throw new Error('Extension inputs changed while compiling');
    sealOutput(out, source);
}

module.exports = { prepareOutput, fingerprint, sealOutput, checkOutput };
if (require.main === module) {
    try {
        if (process.argv.length === 2) compile();
        else if (process.argv.length === 3 && process.argv[2] === '--check') {
            checkOutput(extension, fingerprint(repository, inputs));
        } else throw new Error('Usage: node scripts/compile.cjs [--check]');
    } catch (error) {
        console.error(error.message);
        process.exitCode = 1;
    }
}
