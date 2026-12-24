// SPDX-License-Identifier: Apache-2.0
// Setup from the bundled installer. The package description, the arguments and
// the results are written by hand from P202 T14 vsix-setup-interface.md.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import test, { type TestContext } from 'node:test';
import { spawnBounded, type ProcessOptions, type ProcessResult } from '../airkctl/runner';
import type { AirkctlState } from '../airkctl/states';
import { SIGNING_IDENTITY } from '../airkctl/signingIdentity';
import { decodeBundle, hostPlatform, readBundle, type SetupBundle } from '../setup/bundle';
import { offerFor, SetupController, type SetupHost, type SetupInstaller } from '../setup/controller';
import { BundledInstaller, InstallerOutcomeUnknown, type InstallerRequest, type InstallerRun } from '../setup/installer';
import { decodeResult } from '../setup/result';
import type { Reviewed, SetupAction } from '../setup/view';
import { BYTES, linux, macos, windows } from './setupPackage';

const host = { platform: 'win32-x64', version: '1.9.201', folder: path.resolve('/airk/installer') } as const;
const ready = (value: unknown, on: { platform: any; version: string; folder: string } = host): SetupBundle => {
    const state = decodeBundle(value, on);
    assert.equal(state.kind, 'ready', JSON.stringify(state));
    return (state as { bundle: SetupBundle }).bundle;
};

// ---- The package ----
test('the description of each platform is accepted for that computer only', () => {
    assert.equal(ready(windows()).installer.path, path.join(host.folder, 'airk-1.9.201-x86_64-pc-windows-msvc-installer.exe'));
    assert.equal(ready(linux(), { ...host, platform: 'linux-x64' }).installer.signature, 'unsigned');
    assert.equal(ready(macos(), { ...host, platform: 'darwin-arm64' }).installer.signature, 'developer_id');
    assert.deepEqual(decodeBundle(linux(), host), { kind: 'refused', message: 'This extension package contains AIRK for linux-x64. Install the package for this computer.' });
    assert.deepEqual(decodeBundle(windows(), { ...host, version: '1.9.202' }), { kind: 'refused', message: 'This extension is version 1.9.202 but contains AIRK 1.9.201. Install the extension again.' });
    assert.deepEqual([hostPlatform('win32', 'x64'), hostPlatform('darwin', 'arm64'), hostPlatform('win32', 'arm64'), hostPlatform('freebsd', 'x64')], ['win32-x64', 'darwin-arm64', undefined, undefined]);
});
for (const [name, change] of [
    ['another file name', (v: any) => { v.installer.file = 'setup.exe'; }], ['a path', (v: any) => { v.installer.file = '../airk-1.9.201-x86_64-pc-windows-msvc-installer.exe'; }],
    ['another publisher', (v: any) => { v.installer.signature.publisher = 'Example'; }], ['no signature', (v: any) => { v.installer.signature = { kind: 'unsigned' }; }],
    ['another interpreter', (v: any) => { v.invocation.interpreter = 'cmd.exe'; }], ['another argument', (v: any) => { v.invocation.review.push('/LOG'); }],
    ['an argument that lost its place', (v: any) => { v.invocation.result = ['/AIRKRESULT=C:\\x']; }], ['another service name', (v: any) => { v.pair.airk.name = 'other.exe'; }],
    ['another schema', (v: any) => { v.schema = 'airk-extension-setup/2'; }], ['an unknown member', (v: any) => { v.download = 'https://example.test'; }],
    ['a broken digest', (v: any) => { v.installer.sha256 = 'A'.repeat(64); }], ['no size', (v: any) => { v.installer.bytes = 0; }], ['another guide', (v: any) => { v.guide = 'other.md'; }],
] as const) {
    test(`a package with ${name} offers no setup`, () => {
        const state = decodeBundle(windows(change), host);
        assert.equal(state.kind, 'refused');
        assert.match((state as { message: string }).message, /^This AIRK package is not complete \([a-z ]+\)\. Install the extension again\.$/);
    });
}
test('a development build has no setup, and a broken file is not one', async t => {
    const root = folder(t);
    assert.deepEqual(await readBundle(root, '1.9.201', 'win32-x64'), { kind: 'absent' });
    fs.mkdirSync(path.join(root, 'installer')); fs.writeFileSync(path.join(root, 'installer', 'setup.json'), '{');
    assert.equal((await readBundle(root, '1.9.201', 'win32-x64')).kind, 'refused');
    fs.writeFileSync(path.join(root, 'installer', 'setup.json'), JSON.stringify(windows()));
    assert.equal((await readBundle(root, '1.9.201', 'win32-x64')).kind, 'ready');
});

// ---- Results ----
const LOCATIONS = { program: 'C:\\AIRK\\program', data: 'C:\\AIRK\\data', state: 'C:\\AIRK\\state', cache: 'C:\\AIRK\\cache', logs: 'C:\\AIRK\\logs' };
const review = (change: object = {}) => ({ schema: 'airk-installer-result/1', state: 'reviewed', action: 'install', package_version: '1.9.201', locations: LOCATIONS, installed: null, damage: null,
    blockers: [], needs_acknowledgement: false, summary: 'Install AIRK.\r\nProgram folder\r\n', ...change });
const complete = (action = 'install') => ({ schema: 'airk-installer-result/1', state: 'complete', action, package_version: '1.9.201', locations: LOCATIONS,
    installed: { version: '1.9.201', program: LOCATIONS.program, service: 'C:\\AIRK\\program\\service\\airksvc.exe', cli: 'C:\\AIRK\\program\\bin\\airk.exe', shortcut: { name: 'rk', path: 'C:\\AIRK\\bin\\rk.exe' } } });
const encoded = (value: unknown) => Buffer.from(JSON.stringify(value));

test('a review and a completion keep the locations, the pair and the shortcut', () => {
    assert.deepEqual(decodeResult(encoded(review({ future: true }))), { state: 'reviewed', action: 'install', packageVersion: '1.9.201', locations: LOCATIONS, installed: null, damage: null,
        blockers: [], needsAcknowledgement: false, summary: 'Install AIRK.\nProgram folder' });
    // Setup 1.10 also says what it did with indexes and settings. An earlier setup says nothing.
    const done = { state: 'complete', action: 'install', packageVersion: '1.9.201', locations: LOCATIONS, installed: complete().installed };
    assert.deepEqual(decodeResult(encoded(complete())), done);
    assert.deepEqual(decodeResult(encoded({ ...complete(), summary: 'AIRK 1.9.201 is installed with new, empty storage.\r\nAdd your folders again.\r\n' })),
        { ...done, summary: 'AIRK 1.9.201 is installed with new, empty storage.\nAdd your folders again.' });
    assert.throws(() => decodeResult(encoded({ ...complete(), summary: 7 })), /summary/);
});
test('an unknown schema, state or action and a missing location are refused', () => {
    for (const value of [review({ schema: 'airk-installer-result/2' }), review({ state: 'started' }), review({ action: 'downgrade' }), review({ locations: { program: 'x' } }), review({ blockers: 'none' }), []]) {
        assert.throws(() => decodeResult(encoded(value)), /AIRK setup wrote a result that this extension cannot read/);
    }
});

// ---- One run of the installer ----
function folder(t: TestContext): string {
    const root = fs.mkdtempSync(path.join(os.tmpdir(), 'airk-setup-'));
    t.after(() => fs.rmSync(root, { recursive: true, force: true }));
    return root;
}
const ran = (exitCode: number | null, stdout = '', change: Partial<ProcessResult> = {}): ProcessResult =>
    ({ exitCode, signal: null, stdout: Buffer.from(stdout), stderr: Buffer.alloc(0), timedOut: false, overflow: false, ...change });
/** The installer runs as a function. The verifier answers as Windows does for a private folder and the pinned publisher. */
function installation(t: TestContext, run: (args: readonly string[], result: string, options: ProcessOptions) => ProcessResult) {
    const root = folder(t), staging = path.join(root, 'staging'), launches: { file: string; args: readonly string[]; options: ProcessOptions }[] = [], tools: string[] = [], log: string[] = [];
    fs.mkdirSync(staging);
    const bundle = ready(windows(), { ...host, folder: root });
    fs.writeFileSync(bundle.installer.path, BYTES);
    const hooks = { /** After the check of the publisher. */ verified: () => {}, /** Before a digest. */ digest: async () => {} };
    const me = 'S-1-5-21-1-1-1-1001', signature: { status: string; subject: string; ekus: string[] } = { status: 'Valid', subject: SIGNING_IDENTITY.windows.publisher, ekus: [SIGNING_IDENTITY.windows.identity_eku] };
    const verifier = {
        sha256: async (file: string) => { await hooks.digest(); return createHash('sha256').update(fs.readFileSync(file)).digest('hex'); },
        windows: async (paths: string[]) => { if (paths.length === 2) { hooks.verified(); } return { user: me, defaultOwner: me, acl: paths.map(item => ({ path: item, owner: me, allowed: [me, 'S-1-5-18'] })), signature }; },
    };
    const installer = new BundledInstaller(bundle, line => log.push(line), { platform: 'win32', stagingRoot: staging, verifier: verifier as never,
        spawner: async (file, args, options) => {
            if (!file.startsWith(staging)) { tools.push(path.basename(file)); return ran(0); }
            launches.push({ file, args, options });
            return run(args, args.at(-1)!.replace('/AIRKRESULT=', ''), options);
        } });
    return Object.assign(hooks, { installer, launches, tools, log, staging, bundle, signature });
}
const write = (value: unknown, exitCode = 0) => (_args: readonly string[], result: string) => { fs.writeFileSync(result, JSON.stringify(value)); return ran(exitCode, 'AIRK setup'); };

test('a review and the approved run use only the described arguments, each with a new result file', async t => {
    const f = installation(t, (args, result) => write(args.includes('/AIRKREVIEW=1') ? review() : complete())(args, result));
    const reviewed = await f.installer.run({ kind: 'review' });
    assert.equal(reviewed.result?.state, 'reviewed');
    assert.deepEqual(f.launches[0].args.slice(0, -1), ['--silent', '/AIRKREVIEW=1']);
    let admitted = 0;
    const done = await f.installer.run({ kind: 'approve', action: 'install', shortcut: { kind: 'named', name: 'ak' } }, () => { admitted++; });
    assert.equal(done.result?.state, 'complete');
    assert.deepEqual(f.launches[1].args.slice(0, -1), ['--silent', '/AIRKAPPROVE=install', '/CLIALIAS=ak']);
    assert.equal(admitted, 1);
    assert.notEqual(f.launches[0].args.at(-1), f.launches[1].args.at(-1));
    // The run uses the private copy. An approved run is never killed by a limit.
    assert.equal(path.dirname(path.dirname(f.launches[1].file)), f.staging);
    assert.deepEqual([f.launches[0].options.preserveProcessOnLimit, f.launches[1].options.preserveProcessOnLimit], [false, true]);
    assert.deepEqual(f.tools, ['icacls.exe']);
    await f.installer.release();
    assert.deepEqual(fs.readdirSync(f.staging), []);
});
test('the shortcut choice goes only with a first installation', async t => {
    const f = installation(t, write(complete('upgrade')));
    await f.installer.run({ kind: 'approve', action: 'upgrade', acknowledgeReset: true, shortcut: { kind: 'none' } });
    assert.deepEqual(f.launches[0].args.slice(0, -1), ['--silent', '/AIRKAPPROVE=upgrade', '/ACKNOWLEDGE-RESET=1']);
    await f.installer.run({ kind: 'approve', action: 'install' });
    assert.deepEqual(f.launches[1].args.slice(0, -1), ['--silent', '/AIRKAPPROVE=install', '/AUTOCLIALIAS=1']);
});
test('a damaged installer, a changed copy and another publisher start nothing', async t => {
    const damaged = installation(t, write(review()));
    fs.writeFileSync(damaged.bundle.installer.path, 'the installeR');
    await assert.rejects(damaged.installer.run({ kind: 'review' }), /installer in this extension is damaged/);
    const changed = installation(t, write(review()));
    const { folder: copy } = await changed.installer.run({ kind: 'review' });
    fs.writeFileSync(path.join(copy, changed.bundle.installer.file), 'the installeR');
    await assert.rejects(changed.installer.run({ kind: 'approve', action: 'install' }), /private copy of the AIRK installer changed/);
    const foreign = installation(t, write(review()));
    foreign.signature.subject = 'CN=Example';
    await assert.rejects(foreign.installer.run({ kind: 'review' }), /publisher of the AIRK installer could not be verified/);
    assert.deepEqual([damaged.launches.length, changed.launches.length, foreign.launches.length], [0, 1, 0]);
});
test('a copy that changes directly before the launch is not started', async t => {
    const f = installation(t, write(review()));
    const { folder: copy } = await f.installer.run({ kind: 'review' });
    // After the check of the publisher the copy is read once more.
    f.verified = () => { fs.writeFileSync(path.join(copy, f.bundle.installer.file), 'the installeR'); };
    await assert.rejects(f.installer.run({ kind: 'approve', action: 'install' }), /private copy of the AIRK installer changed/);
    assert.equal(f.launches.length, 1);
});
test('a gate that closes while the copy is read for the last time starts nothing', async t => {
    for (const kind of ['review', 'approve'] as const) {
        const f = installation(t, write(kind === 'review' ? review() : complete()));
        let closed = false, reading!: () => void, go!: () => void;
        const last = new Promise<void>(resolve => { reading = resolve; });
        // The digest after the check of the publisher is the last one. It waits here until the window has lost its trust.
        f.verified = () => { f.digest = () => { reading(); return new Promise(resolve => { go = resolve; }); }; };
        const run = f.installer.run(kind === 'review' ? { kind } : { kind, action: 'install' }, () => { if (closed) { throw new Error('Trust this workspace first.'); } });
        await last;
        closed = true; go();
        await assert.rejects(run, /Trust this workspace first/);
        assert.equal(f.launches.length, 0, kind);
    }
});
test('an approval that loses its window before the launch starts nothing', async t => {
    const f = installation(t, write(review()));
    await f.installer.run({ kind: 'review' });
    await assert.rejects(f.installer.run({ kind: 'approve', action: 'install' }, () => { throw new Error('Trust this workspace first.'); }), /Trust this workspace first/);
    assert.equal(f.launches.length, 1);
});
test('a review that loses its window or is stopped before the launch starts nothing', async t => {
    const f = installation(t, write(review())), stop = new AbortController();
    await assert.rejects(f.installer.run({ kind: 'review' }, () => { throw new Error('Trust this workspace first.'); }), /Trust this workspace first/);
    f.verified = () => stop.abort();
    await assert.rejects(f.installer.run({ kind: 'review' }, undefined, stop.signal));
    f.verified = () => {};
    assert.equal(f.launches.length, 0);
    await f.installer.run({ kind: 'review' }, undefined, new AbortController().signal);
    await f.installer.run({ kind: 'approve', action: 'repair' }, undefined, new AbortController().signal);
    assert.deepEqual(f.launches.map(launch => launch.options.signal !== undefined), [true, false], 'an approved run cannot be stopped');
});
test('an approved run whose result cannot be read has no known result', async t => {
    const f = installation(t, (_args, result) => { fs.writeFileSync(result, '{'); return ran(0); });
    await assert.rejects(f.installer.run({ kind: 'review' }), /cannot read/);
    await assert.rejects(f.installer.run({ kind: 'approve', action: 'repair' }), InstallerOutcomeUnknown);
});
test('stopping a program on Windows also ends what it started', { skip: process.platform !== 'win32' }, async t => {
    const root = folder(t), ready = path.join(root, 'ready'), stop = new AbortController();
    // The parent waits for a child that holds its output open, as the Windows installer does.
    const child = `require('fs').writeFileSync(${JSON.stringify(ready)}, String(process.pid)); setInterval(() => {}, 1000)`;
    const run = spawnBounded(process.execPath, ['-e', `require('child_process').spawn(process.execPath, ['-e', ${JSON.stringify(child)}], { stdio: 'inherit' }); setInterval(() => {}, 1000)`],
        { env: process.env, timeoutMs: 60_000, maxStdout: 1024, maxStderr: 1024, signal: stop.signal });
    while (!fs.existsSync(ready) || !fs.readFileSync(ready, 'utf8')) { await new Promise<void>(resolve => setImmediate(resolve)); }
    const pid = Number(fs.readFileSync(ready, 'utf8'));
    stop.abort();
    const result = await run;
    assert.notEqual(result.exitCode, 0);
    assert.throws(() => process.kill(pid, 0), 'the child ended too');
});
test('an interrupted setup keeps its folder and has no known result', async t => {
    const f = installation(t, () => ran(null, '', { timedOut: true }));
    await assert.rejects(f.installer.run({ kind: 'approve', action: 'repair' }), InstallerOutcomeUnknown);
    await f.installer.release();
    assert.equal(fs.readdirSync(f.staging).length, 1);
    await assert.rejects(f.installer.run({ kind: 'review' }), /review did not finish/);
});

// ---- What the window offers ----
const state = (kind: string, more: object = {}) => ({ kind, version: '1.9.201', ...more }) as unknown as AirkctlState;
const READY = state('ready', { capabilities: [], disabled: [], signature: 'signed' });
test('only the unsupported 1.9 CLI gets the separate 1.10 installer instructions', () => {
    const offer = (airkctlVersion: string, reason: string) => offerFor(state('incompatible', { installed: 'older', extensionVersion: '1.10.1', airkctlVersion, reason }));
    assert.equal(offer('1.9.14', 'unsupported_commands'), 'standalone');
    assert.equal(offer('1.8.9', 'unsupported_commands'), 'upgrade');
    assert.equal(offer('1.9.14', 'contract'), 'upgrade');
    assert.equal(offer('1.10.0', 'unsupported_commands'), 'upgrade');
});

const incompatible = (installed: 'older' | 'newer') => state('incompatible', { reason: 'contract', extensionVersion: '1.9.201', extensionContracts: [2], airkctlVersion: installed === 'older' ? '1.9.12' : '1.10.0', airkctlContracts: [1], installed });
test('a running or stopped service is reused, and a newer one is kept', () => {
    assert.deepEqual([READY, state('stopped'), incompatible('newer'), incompatible('older'), state('not_installed', { predecessor: false }), state('unverified', { code: 'digest', detail: '' }),
        state('updating', { program: '' }), state('gated', { reason: 'workspace_untrusted' }), state('refused', { error: {} })].map(offerFor),
    ['connected', 'start', 'update_extension', 'upgrade', 'install', 'repair', 'wait', 'none', 'none']);
    const damaged = (installed: string) => offerFor(state('unverified', { code: 'digest', detail: '', installed }));
    assert.deepEqual([damaged('newer'), damaged('same'), damaged('older')], ['update_extension', 'repair', 'repair'], 'a damaged pair that is newer is not replaced either');
});

const REVIEWED = decodeResult(encoded(review())) as Reviewed, INSTALLED = (complete().installed), done = (action: string) => decodeResult(encoded(complete(action))), DONE = done('install');
/** What the record of the installation names. Windows compares it without the case. */
const PAIR = { version: '1.9.201', program: 'c:\\airk\\PROGRAM\\', service: 'c:\\airk\\PROGRAM\\service\\airksvc.exe', cli: 'c:\\airk\\PROGRAM\\bin\\airk.exe' };
type Run = Pick<InstallerRun, 'exitCode' | 'result'> & { output?: string };
function window(runs: (Run | Error | ((admitted?: () => void, stopped?: AbortSignal) => Promise<Run>))[], change: { lost?: boolean; state?: AirkctlState; after?: AirkctlState; receipt?: object; refusal?: string; installed?: Partial<typeof PAIR>; later?: Partial<typeof PAIR>; start?: { message: string } } = {}) {
    const requests: InstallerRequest[] = [], shown: string[] = [], calls: string[] = [];
    let now = change.state ?? state('not_installed', { predecessor: false }), refusal = change.refusal, receipt: object = { schema: 'airkctl-setup-receipt/1', closed: true, successful: true, operation_id: 'op', install_id: 'id', ...change.receipt };
    const installer: SetupInstaller = {
        async run(request, admitted, stopped) {
            requests.push(request);
            const next = runs.shift()!;
            if (next instanceof Error) { throw next; }
            const run = typeof next === 'function' ? await next(admitted, stopped) : next;
            if (request.kind === 'approve' && run.exitCode === 0) { now = change.after ?? READY; }
            return { output: '', folder: 'C:\\setup', ...run };
        },
        async release() { calls.push('release'); },
    };
    const setup: SetupController = new SetupController({
        platform: 'Windows', state: () => now, installed: () => now.kind === 'ready' || now.kind === 'stopped' ? { ...PAIR, ...change.installed } : undefined, refusal: () => refusal,
        bundle: async () => decodeBundle(windows(), host), installer: () => installer,
        check: async () => { calls.push('check'); if (change.lost) { throw new Error('The installation could not be read.'); } return now; }, receipt: async () => { change.installed = change.later ?? change.installed; return { observation: receipt, operationId: 'op', installId: 'id' }; },
        start: async () => { calls.push('start'); return change.start; }, changed: view => { shown.push(view.step.kind); },
    } satisfies SetupHost);
    /** The user approves the review that the page shows. A first installation names its shortcut. */
    const approve = (action: SetupAction, choice: Parameters<SetupController['approve']>[2] = action === 'install' ? { shortcut: { kind: 'automatic' } } : {}) => {
        const { step } = setup.view();
        return setup.approve(step.kind === 'reviewed' ? step.id : 'none', action, choice);
    };
    return { setup, approve, requests, shown, calls, step: () => { const { step } = setup.view(); if (step.kind !== 'reviewed') { return step; } const { id, ...rest } = step; assert.match(id, /^[0-9a-f-]{36}$/); return rest; }, set: (next: AirkctlState) => { now = next; setup.stateChanged(); }, refuse: (text: string) => { refusal = text; } };
}
const message = (step: unknown) => (step as { message?: string }).message;

test('opening the setup page asks nothing of the computer', async () => {
    const f = window([]), { bundle, bundled, unavailable } = f.setup.view();
    assert.deepEqual([bundle, bundled, unavailable], ['unknown', undefined, undefined], 'not known yet is neither present nor absent');
    await f.setup.open();
    assert.deepEqual([f.requests, f.calls, f.step()], [[], [], { kind: 'idle' }]);
    assert.deepEqual([f.setup.view().bundle, f.setup.view().bundled], ['present', { version: '1.9.201', signed: true }]);
});
test('one review and one approval set AIRK up, and the window checks the result itself', async () => {
    const f = window([{ exitCode: 0, result: REVIEWED }, { exitCode: 0, result: DONE }]);
    await f.setup.review();
    assert.deepEqual(f.step(), { kind: 'reviewed', review: REVIEWED, changed: false });
    await f.approve('install', { shortcut: { kind: 'none' } });
    assert.deepEqual(f.requests, [{ kind: 'review' }, { kind: 'approve', action: 'install', shortcut: { kind: 'none' } }]);
    assert.deepEqual([f.step(), f.calls], [{ kind: 'done', result: DONE }, ['check', 'release']]);
    assert.deepEqual(f.shown, ['idle', 'reviewing', 'reviewed', 'working', 'done'].slice(-f.shown.length));
});
test('only the reviewed action can be approved, once, and a blocker stops it', async () => {
    const f = window([{ exitCode: 0, result: REVIEWED }]);
    await f.approve('install');
    await f.setup.review();
    for (const action of ['upgrade', 'replace', 'reuse', 'repair'] as const) { await f.approve(action); }
    assert.equal(f.requests.length, 1);
    const blocked = window([{ exitCode: 0, result: { ...REVIEWED, blockers: ['Close AIRK first.'] } }]);
    await blocked.setup.review(); await blocked.approve('install');
    assert.equal(blocked.requests.length, 1);
});
test('removing an earlier installation needs its own yes', async () => {
    const replace = { ...REVIEWED, action: 'replace' as const, needsAcknowledgement: true };
    const f = window([{ exitCode: 0, result: replace }, { exitCode: 0, result: done('upgrade') }], { state: incompatible('older') });
    await f.setup.review(); await f.approve('replace');
    assert.equal(f.requests.length, 1);
    await f.approve('replace', { acknowledged: true });
    assert.deepEqual([f.requests[1], f.step().kind], [{ kind: 'approve', action: 'replace', acknowledgeReset: true }, 'done']);
});
test('a healthy installation is reused, and only the user can place its files again', async () => {
    const reuse = { ...REVIEWED, action: 'reuse' as const, installed: INSTALLED };
    const f = window([{ exitCode: 0, result: reuse }, { exitCode: 0, result: reuse }], { state: state('unverified', { code: 'digest', detail: '' }) });
    await f.setup.review(); await f.approve('reuse');
    assert.equal(f.requests.length, 1);
    await f.approve('repair');
    assert.deepEqual([f.requests[1], f.step()], [{ kind: 'approve', action: 'repair' }, { kind: 'done', result: reuse }]);
});
test('an offer that changed is shown as a new review, and nothing was changed', async () => {
    const upgrade = { ...REVIEWED, action: 'upgrade' as const };
    const f = window([{ exitCode: 0, result: REVIEWED }, { exitCode: 1, result: upgrade }]);
    await f.setup.review(); await f.approve('install');
    assert.deepEqual(f.step(), { kind: 'reviewed', review: upgrade, changed: true });
});
test('another setup that still works is named, and a new review is possible', async () => {
    const busy = { state: 'failed' as const, packageVersion: '1.9.201', code: 'installation_in_progress', message: 'Another AIRK setup is running.' };
    const f = window([{ exitCode: 1, result: busy }, { exitCode: 0, result: REVIEWED }]);
    await f.setup.review();
    assert.deepEqual(f.step(), { kind: 'failed', message: 'Another AIRK setup is running.', folder: 'C:\\setup' });
    await f.setup.check(); await f.setup.review();
    assert.equal(f.step().kind, 'reviewed');
});
const both = (after: AirkctlState, change: object = {}) => window([{ exitCode: 0, result: REVIEWED }, { exitCode: 0, result: DONE }], { after, ...change });
test('exit code 0 alone is no success', async () => {
    for (const [f, sentence] of [
        [both(state('refused', { error: { code: 'busy', message: 'Wait.' } })), /^AIRK setup finished, but this window cannot use the service yet\. The AIRK service refused the request \(busy\)\. Wait\.$/],
        [both(READY, { receipt: { install_id: 'other' } }), /receipt does not match the installed programs/],
        [both(READY, { receipt: { operation_id: 'other' } }), /receipt does not match the installed programs/],
        [both(READY, { later: { program: 'C:\\Other\\program' } }), /receipt does not match the installed programs/],
        [both(READY, { installed: { version: '1.9.200' } }), /found another installation than setup named/],
        [both(READY, { installed: { program: 'C:\\Other\\program' } }), /found another installation than setup named/],
        [both(READY, { installed: { program: 'C:\\AIRK\\program\\bin' } }), /found another installation than setup named/],
        [both(READY, { installed: { service: 'C:\\Other\\airksvc.exe' } }), /found another installation than setup named/],
        [both(READY, { installed: { cli: 'C:\\Other\\airk.exe' } }), /found another installation than setup named/],
        [both(READY, { lost: true }), /^The installation could not be read\. Check again to see what is installed\.$/],
        [window([{ exitCode: 0, result: REVIEWED }, { exitCode: 0, output: '' }]), /not known \(exit 0\)/],
    ] as const) {
        await f.setup.review(); await f.approve('install');
        const step = f.step();
        assert.match(message(step)!, sentence);
        assert.equal(step.kind === 'failed' && step.next, 'check');
    }
});
test('a finished setup is a receipt, and the step of the page comes from the present health', async () => {
    const f = both(state('stopped'));
    await f.setup.review(); await f.approve('install');
    assert.deepEqual([f.step(), f.setup.view().offer], [{ kind: 'done', result: DONE }, 'start']);
    await f.setup.start();
    assert.deepEqual([f.step(), f.calls], [{ kind: 'done', result: DONE }, ['check', 'release', 'start']]);
    f.set(state('unverified', { code: 'digest', detail: '' }));
    assert.deepEqual([f.step().kind, f.setup.view().offer], ['done', 'repair']);
});
for (const [name, approved, run, expected] of [
    ['a setup that continued ends with its own action', 'resume', { exitCode: 0, result: done('repair') }, 'done'],
    ['another setup that finished first is reused', 'install', { exitCode: 0, result: { ...REVIEWED, action: 'reuse', installed: INSTALLED } }, 'done'],
    ['the result of another action is no success', 'install', { exitCode: 0, result: done('upgrade') }, 'failed'],
    ['the result of another package is no success', 'install', { exitCode: 0, result: { ...DONE, packageVersion: '1.9.200' } }, 'failed'],
    ['a review that ends an approval with 0 is no success', 'install', { exitCode: 0, result: REVIEWED }, 'failed'],
    ['a completed result with another exit code is no success', 'install', { exitCode: 1, result: DONE }, 'failed'],
] as const) {
    test(name, async () => {
        const f = window([{ exitCode: 0, result: { ...REVIEWED, action: approved } }, run as Run]);
        await f.setup.review(); await f.approve(approved);
        assert.equal(f.step().kind, expected);
        if (expected === 'failed') { assert.match(message(f.step())!, /^The result of AIRK setup is not known \(exit \d+\)\. Check again to see what is installed\.$/); }
        assert.equal(f.requests.length, 2, 'nothing runs again by itself');
    });
}
test('a setup that could not write its result is checked and not repeated', async () => {
    const f = window([{ exitCode: 0, result: REVIEWED }, { exitCode: 13, output: 'result file' }]);
    await f.setup.review(); await f.approve('install');
    assert.deepEqual([f.calls, f.requests.length], [['check'], 2]);
    assert.deepEqual(f.step(), { kind: 'failed', message: 'AIRK setup finished, but it could not write its result. AIRK is not installed on this computer.', folder: 'C:\\setup', next: 'check' });
    await f.setup.review();
    assert.equal(f.requests.length, 2, 'only a check can follow');
    await f.setup.check();
    assert.deepEqual([f.step(), f.calls], [{ kind: 'idle' }, ['check', 'check']]);
    const lost = window([{ exitCode: 0, result: REVIEWED }, { exitCode: 13 }], { lost: true });
    await lost.setup.review(); await lost.approve('install');
    assert.deepEqual(lost.step(), { kind: 'failed', message: 'AIRK setup finished, but it could not write its result. The installation could not be read. Check again to see what is installed.', folder: 'C:\\setup', next: 'check' });
});
test('a review of another package version is refused', async () => {
    const f = window([{ exitCode: 0, result: { ...REVIEWED, packageVersion: '1.9.200' } }]);
    await f.setup.review();
    assert.equal(message(f.step()), 'AIRK setup answered for version 1.9.200. Install the extension again.');
    // Also the review that comes back instead of a refused approval.
    const later = window([{ exitCode: 0, result: REVIEWED }, { exitCode: 1, result: { ...REVIEWED, action: 'upgrade', packageVersion: '1.9.200' } }]);
    await later.setup.review(); await later.approve('install');
    assert.equal(message(later.step()), 'AIRK setup answered for version 1.9.200. Install the extension again.');
});
test('a package that is older than the installed AIRK offers a newer extension', async () => {
    const f = window([{ exitCode: 1, result: { state: 'failed', packageVersion: '1.9.201', code: 'in_place_downgrade_refused', message: 'This package contains 1.9.201, which is older than the installed version.' } }], { state: state('unverified', { code: 'digest', detail: '' }) });
    await f.setup.review();
    assert.deepEqual(f.step(), { kind: 'failed', message: 'This package contains 1.9.201, which is older than the installed version.', folder: 'C:\\setup', next: 'update-extension' });
});
test('an approval belongs to the review that the user saw', async () => {
    const f = window([{ exitCode: 0, result: REVIEWED }, { exitCode: 0, result: REVIEWED }]);
    await f.setup.review();
    const first = f.setup.view().step;
    await f.setup.review();
    assert.ok(first.kind === 'reviewed');
    await f.setup.approve(first.id, 'install', { shortcut: { kind: 'automatic' } });
    assert.deepEqual([f.requests.length, f.step().kind], [2, 'reviewed']);
});
test('a first installation needs a valid shortcut, and another action refuses one', async () => {
    const f = window([{ exitCode: 0, result: REVIEWED }]);
    await f.setup.review();
    for (const choice of [{}, { shortcut: { kind: 'named', name: '1ab' } }, { shortcut: { kind: 'named', name: 'a b' } }] as const) { await f.approve('install', choice); }
    const repair = window([{ exitCode: 0, result: { ...REVIEWED, action: 'repair' } }]);
    await repair.setup.review(); await repair.approve('repair', { shortcut: { kind: 'none' } });
    assert.deepEqual([f.requests.length, repair.requests.length], [1, 1]);
});
test('two presses at once run setup once', async () => {
    const f = window([{ exitCode: 0, result: REVIEWED }, { exitCode: 0, result: DONE }]);
    await Promise.all([f.setup.review(), f.setup.review(), f.setup.check()]);
    assert.deepEqual([f.requests.length, f.calls], [1, []]);
    await Promise.all([f.approve('install'), f.approve('install'), f.setup.start()]);
    assert.deepEqual([f.requests.length, f.calls], [2, ['check', 'release']]);
});
test('a declined review is stopped, its folder goes after it ended, and its late result is nobody\'s', async () => {
    let end!: () => void, stopped: AbortSignal | undefined;
    const f = window([(_admitted, signal) => { stopped = signal; return new Promise(resolve => { end = () => resolve({ exitCode: 0, result: REVIEWED }); }); }, { exitCode: 0, result: { ...REVIEWED, action: 'resume' } }]);
    const review = f.setup.review();
    while (!stopped) { await Promise.resolve(); }
    const declined = f.setup.later();
    assert.deepEqual([stopped.aborted, f.step(), f.calls], [true, { kind: 'idle' }, []]);
    // The user can ask again at once.
    await f.setup.review();
    assert.equal((f.step() as { review: Reviewed }).review.action, 'resume');
    end(); await review; await declined;
    assert.deepEqual([(f.step() as { review: Reviewed }).review.action, f.calls], ['resume', ['release']]);
});
test('an interrupted setup says that its result is not known and never starts again by itself', async () => {
    const f = window([{ exitCode: 0, result: REVIEWED }, new InstallerOutcomeUnknown('C:\\setup'), { exitCode: 0, result: { ...REVIEWED, action: 'resume' } }]);
    await f.setup.review(); await f.approve('install');
    assert.deepEqual(f.step(), { kind: 'failed', message: 'The result of AIRK setup is not known. Check again to see what is installed.', folder: 'C:\\setup', next: 'check' });
    assert.equal(f.requests.length, 2);
    await f.setup.check(); await f.setup.review();
    assert.deepEqual((f.step() as { review: Reviewed }).review.action, 'resume');
});
test('a stopped service is started and never set up again', async () => {
    const f = window([], { state: state('stopped') });
    await f.setup.review();
    assert.equal(f.requests.length, 0);
    await f.setup.start();
    assert.deepEqual([f.calls, f.step()], [['start'], { kind: 'idle' }]);
    const failed = window([], { state: state('stopped'), start: { message: 'Port 7300 is in use.' } });
    await failed.setup.start();
    assert.deepEqual(failed.step(), { kind: 'failed', message: 'Port 7300 is in use.' });
});
test('a newer installation is never replaced, and an older compatible one only on request', async () => {
    const newer = window([], { state: incompatible('newer') });
    await newer.setup.review();
    assert.deepEqual([newer.requests.length, newer.setup.view().offer], [0, 'update_extension']);
    const older = window([], { state: READY, installed: { version: '1.9.200' } });
    await older.setup.open();
    assert.deepEqual([older.setup.view().offer, older.setup.view().update], ['connected', true]);
    const same = window([], { state: READY, installed: { version: '1.9.201' } });
    await same.setup.open();
    assert.equal(same.setup.view().update, false);
});
test('a remote or untrusted window reviews nothing, and trust that is lost before the launch stops it', async () => {
    const remote = window([], { refusal: 'This window works on another computer.' });
    await remote.setup.review();
    assert.deepEqual([remote.requests.length, message(remote.step())], [0, 'This window works on another computer.']);
    const f = window([{ exitCode: 0, result: REVIEWED }, async admitted => { f.refuse('Trust this workspace first.'); admitted!(); return { exitCode: 0 }; }]);
    await f.setup.review(); await f.approve('install');
    assert.equal(message(f.step()), 'Trust this workspace first.');
    const early = window([async admitted => { early.refuse('Trust this workspace first.'); admitted!(); return { exitCode: 0 }; }]);
    await early.setup.review();
    assert.equal(message(early.step()), 'Trust this workspace first.', 'a review runs a program too');
});
test('Not now removes the private copy, and a review of an old state is not kept', async () => {
    const f = window([{ exitCode: 0, result: REVIEWED }, { exitCode: 0, result: REVIEWED }]);
    await f.setup.review(); f.set(state('stopped'));
    assert.deepEqual(f.step(), { kind: 'idle' }, 'another setup finished meanwhile');
    f.set(state('not_installed', { predecessor: false }));
    await f.setup.review(); await f.setup.later();
    assert.deepEqual([f.step(), f.calls], [{ kind: 'idle' }, ['release']]);
});
