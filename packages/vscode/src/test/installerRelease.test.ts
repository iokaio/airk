// SPDX-License-Identifier: Apache-2.0
/** "Download and install automatically" against the release our own release
 * scripts produce, from the release list to the launched installer.
 * scripts/tests/official_release_fixture.py writes that release; this file
 * names no asset, payload path or manifest field itself. Process launches are
 * observed, never performed, except the system tar that reads the package. */
import { after, before, test } from 'node:test';
import * as assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import * as fs from 'node:fs/promises';
import { tmpdir } from 'node:os';
import * as path from 'node:path';
import { targetOf, validatePublication } from '../airkctl/bootstrap/release';
import { SystemInstaller, type InstallerSystemPorts } from '../airkctl/bootstrap/system';
import { spawnBounded } from '../airkctl/runner';
import { SIGNING_IDENTITY } from '../airkctl/signingIdentity';
import { systemVerifyHost } from '../airkctl/verify';

interface Expected {
    readonly version: string;
    readonly published: readonly string[];
    /** The published files with a build attestation, as github-release.yml names them. */
    readonly attested: readonly string[];
    readonly targets: Record<string, {
        readonly installer: string; readonly manifest: string; readonly files: readonly string[];
        readonly images: { readonly airk: string; readonly airkctl: string };
    }>;
}
const repository = path.resolve(__dirname, '../../../..');
/** Windows has its own tar; a PATH lookup could find one that reads C: as a host. */
const systemTar = process.platform === 'win32' ? path.join(process.env.SystemRoot ?? 'C:\\Windows', 'System32', 'tar.exe') : '/usr/bin/tar';
const sha = (raw: Buffer) => createHash('sha256').update(raw).digest('hex');
let root: string, official: string, expected: Expected;

before(async () => {
    root = await fs.mkdtemp(path.join(await fs.realpath(tmpdir()), 'airk-official-release-'));
    official = path.join(root, 'release');
    const made = spawnSync(process.platform === 'win32' ? 'python' : 'python3',
        ['-B', path.join(repository, 'scripts/tests/official_release_fixture.py'), official], { encoding: 'utf8' });
    assert.equal(made.status, 0, String(made.error ?? made.stderr));
    expected = JSON.parse(await fs.readFile(path.join(official, 'expected.json'), 'utf8')) as Expected;
});
after(async () => { if (root) await fs.rm(root, { recursive: true, force: true }); });

/** GitHub's answers for that release, as the extension requests them. */
async function github(target: string): Promise<{ requester: typeof fetch; requests: string[] }> {
    const { version, published, attested, targets } = expected, row = targets[target];
    const prefix = `https://github.com/iokaio/airk/releases/download/v${version}/`;
    const served = new Map<string, Buffer>();
    for (const name of ['release.json', row.manifest, row.installer]) served.set(name, await fs.readFile(path.join(official, name)));
    const listing = [{
        tag_name: 'v' + version, draft: false, prerelease: false,
        assets: published.map(name => {
            const bytes = served.get(name);
            return { name, size: bytes?.length ?? 1, digest: bytes ? 'sha256:' + sha(bytes) : null, browser_download_url: prefix + name };
        }),
    }];
    const installer = sha(served.get(row.installer)!);
    const requests: string[] = [];
    const requester = (async (input: unknown) => {
        const url = new URL(String(input)); requests.push(url.href);
        if (url.pathname === '/repos/iokaio/airk/releases') return new Response(JSON.stringify(listing));
        if (url.pathname === '/repos/iokaio/airk/attestations/sha256:' + installer) {
            if (!attested.includes(row.installer)) return new Response('{"message":"Not Found"}', { status: 404 });
            return new Response(JSON.stringify({ attestations: [{ repository_id: 1418150478, bundle: { fixture: true } }] }));
        }
        const bytes = url.href.startsWith(prefix) ? served.get(url.href.slice(prefix.length)) : undefined;
        if (!bytes) throw new Error('The release has no ' + url.href);
        return new Response(new Uint8Array(bytes));
    }) as typeof fetch;
    return { requester, requests };
}

const platforms = [['win32', 'x64'], ['linux', 'x64'], ['darwin', 'arm64'], ['darwin', 'x64']] as const;

test('the extension accepts the release record that the release scripts accept', async () => {
    validatePublication(JSON.parse(await fs.readFile(path.join(official, 'release.json'), 'utf8')));
});

test('the release workflow attests every installer that automatic installation offers', () => {
    const offered = platforms.map(([platform, arch]) => expected.targets[targetOf(platform, arch)!].installer);
    assert.deepEqual(offered.filter(name => !expected.attested.includes(name)), []);
});

for (const [platform, arch] of platforms) {
    test(`automatic installation on ${platform} ${arch} goes from the release list to the packaged installer`, async () => {
        const target = targetOf(platform, arch)!, row = expected.targets[target];
        const { requester, requests } = await github(target);
        const staging = await fs.mkdtemp(path.join(root, 'staging-'));
        const launched: { file: string; args: readonly string[] }[] = [];
        const ports: InstallerSystemPorts = {
            platform, requester, stagingRoot: staging,
            verifyProvenance: (_bundle, wanted) => { assert.equal(wanted.name, row.installer); },
            verifier: {
                ...systemVerifyHost(false),
                codesign: async () => true,
                windows: async paths => ({
                    user: 'S-1-5-21-fixture', defaultOwner: 'S-1-5-21-fixture',
                    acl: paths.map(item => ({ path: item, owner: 'S-1-5-21-fixture', allowed: ['S-1-5-21-fixture'] })),
                    signature: { status: 'Valid', subject: SIGNING_IDENTITY.windows.publisher, ekus: [SIGNING_IDENTITY.windows.identity_eku] },
                }),
            },
            // Windows has no Unix mode or uid to read back for the private folder.
            lstat: async file => {
                const facts = await fs.lstat(file);
                return process.platform === 'win32' ? Object.assign(facts, { mode: facts.mode & ~0o077, uid: process.getuid?.() }) : facts;
            },
            spawner: async (file, args, options) => {
                if (file === '/usr/bin/tar') return spawnBounded(systemTar, args, options);
                launched.push({ file, args });
                return { exitCode: 0, signal: null, stdout: Buffer.alloc(0), stderr: Buffer.from('source=Notarized Developer ID\n'), timedOut: false, overflow: false };
            },
        };
        const system = new SystemInstaller(expected.version, target, () => {}, () => {}, ports);
        const signal = new AbortController().signal;

        const offer = await system.discover(signal);
        assert.equal(offer.name, row.installer);
        assert.ok(!requests.some(url => url.endsWith('/' + row.installer)), 'Nothing is downloaded before the review.');
        const staged = await system.downloadAndVerify(offer, signal);
        // Setup records these two digests; the completion check compares them.
        assert.deepEqual(staged.images, { serviceSha256: row.images.airk, cliSha256: row.images.airkctl });

        launched.length = 0;
        assert.equal((await system.execute(staged, signal)).exitCode, 0);
        const installer = launched.filter(call => call.args.includes('--silent'));
        assert.equal(installer.length, 1);
        if (platform === 'win32') {
            assert.equal(path.basename(installer[0].file), row.installer);
        } else {
            // The script that starts is one the packager put in this package.
            const script = installer[0].args[0];
            assert.ok(row.files.includes(path.basename(script)), script);
            if (platform === 'linux') {
                assert.equal(path.dirname(script), path.join(staged.token, row.installer.replace(/\.tar\.gz$/, '')));
                assert.ok((await fs.stat(script)).isFile(), 'The extracted package has its install script.');
            }
        }
    });
}

test('a package without the two programs is refused before it is downloaded', async () => {
    const target = targetOf('linux', 'x64')!, row = expected.targets[target];
    const { requester, requests } = await github(target);
    const manifest = JSON.parse(await fs.readFile(path.join(official, row.manifest), 'utf8')) as { payload: Record<string, string> };
    for (const name of Object.keys(manifest.payload)) if (manifest.payload[name] === row.images.airk) delete manifest.payload[name];
    const raw = Buffer.from(JSON.stringify(manifest));
    const record = JSON.parse(await fs.readFile(path.join(official, 'release.json'), 'utf8')) as { assets: Record<string, string> };
    record.assets[row.manifest] = sha(raw);
    const changed = (async (input: string, init?: RequestInit) => {
        if (String(input).endsWith('/' + row.manifest)) return new Response(new Uint8Array(raw));
        if (String(input).endsWith('/release.json')) return new Response(JSON.stringify(record));
        const response = await requester(input, init);
        if (!String(input).includes('/repos/iokaio/airk/releases?')) return response;
        const listing = await response.json() as { assets: { name: string; size: number; digest: string | null }[] }[];
        for (const asset of listing[0].assets) {
            if (asset.name === row.manifest) Object.assign(asset, { size: raw.length, digest: 'sha256:' + sha(raw) });
            if (asset.name === 'release.json') Object.assign(asset, { size: Buffer.byteLength(JSON.stringify(record)), digest: null });
        }
        return new Response(JSON.stringify(listing));
    }) as typeof fetch;
    const system = new SystemInstaller(expected.version, target, () => {}, () => {},
        { platform: 'linux', requester: changed, verifyProvenance: () => {}, stagingRoot: root });
    await assert.rejects(system.discover(new AbortController().signal), /Installer pair image identity is absent/);
    assert.ok(!requests.some(url => url.endsWith('/' + row.installer)));
});
