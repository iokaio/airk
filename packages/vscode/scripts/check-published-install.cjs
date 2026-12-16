// SPDX-License-Identifier: Apache-2.0
// Read one published AIRK release as "Download and install automatically" does.
// It never starts an installer. The last step stops where the installer would
// start and reports the command instead.
//
//   node scripts/check-published-install.cjs VERSION [--download STAGING_FOLDER] [--without-provenance]
//
// Run `npm run compile` first. Without options it checks, for all four targets,
// the release list, release.json, the installer manifest and the public build
// attestation. --download continues for the target of this computer: download,
// private folder, publisher signature, and unpacking or mounting. It leaves a
// new private folder below STAGING_FOLDER; remove it afterwards.
// --without-provenance is for a release whose installers have no attestation.
// The extension itself always refuses such an installer.
const path = require('node:path');
const out = path.resolve(__dirname, '../out/airkctl');
const { SystemInstaller } = require(path.join(out, 'bootstrap/system.js'));
const { targetOf } = require(path.join(out, 'bootstrap/release.js'));
const { spawnBounded } = require(path.join(out, 'runner.js'));

const TARGETS = [['win32', 'x64'], ['linux', 'x64'], ['darwin', 'arm64'], ['darwin', 'x64']].map(pair => targetOf(...pair));
const USAGE = 'Usage: check-published-install.cjs VERSION [--download STAGING_FOLDER] [--without-provenance]';

function options(args) {
    const result = { version: args.shift() };
    while (args.length) {
        const name = args.shift();
        if (name === '--download' && args.length) result.staging = path.resolve(args.shift());
        else if (name === '--without-provenance') result.unproven = true;
        else throw new Error(USAGE);
    }
    if (!/^\d+\.\d+\.\d+$/.test(result.version ?? '')) throw new Error(USAGE);
    return result;
}

async function check(target, { version, staging, unproven }) {
    const signal = new AbortController().signal;
    const ports = {
        stagingRoot: staging,
        // Every launch of a packaged installer carries --silent. Report it; never start it.
        spawner: async (file, args, settings) => {
            if (!args.includes('--silent')) return spawnBounded(file, args, settings);
            console.log(target + ': would start ' + JSON.stringify([file, ...args]));
            return { exitCode: 0, signal: null, stdout: Buffer.alloc(0), stderr: Buffer.alloc(0), timedOut: false, overflow: false };
        },
        ...(unproven ? {
            requester: async (url, init) => String(url).includes('/attestations/sha256:')
                ? new Response(JSON.stringify({ attestations: [{ repository_id: 1418150478, bundle: {} }] })) : fetch(url, init),
            verifyProvenance: () => {},
        } : {}),
    };
    const installer = new SystemInstaller(version, target, () => {}, () => {}, ports);
    const offer = await installer.discover(signal);
    console.log(target + ': ' + (unproven ? 'found, provenance not checked: ' : 'found, provenance verified: ') + offer.name + ' (' + offer.bytes + ' bytes)');
    if (!staging || target !== targetOf(process.platform, process.arch)) return;
    const started = Date.now();
    const ready = await installer.downloadAndVerify(offer, signal);
    console.log(target + ': downloaded and verified in ' + Math.round((Date.now() - started) / 1000) + ' s: ' + ready.token);
    console.log(target + ': service ' + ready.images.serviceSha256 + ', command line ' + ready.images.cliSha256);
    await installer.execute(ready, signal);
}

async function main() {
    const selected = options(process.argv.slice(2));
    for (const target of TARGETS) {
        try { await check(target, selected); } catch (error) {
            process.exitCode = 1;
            console.error(target + ': ' + (error instanceof Error ? error.message : error));
        }
    }
}
main().catch(error => { console.error(error.message); process.exitCode = 2; });
