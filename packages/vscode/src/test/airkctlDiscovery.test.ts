// SPDX-License-Identifier: Apache-2.0
// Discovery and verification of the installed `airk` (plan §8.2, §8.3;
// contracts §3.5, §3.6, §5.2–§5.4). Expectations come from the shared,
// independently reviewed fixtures in fixtures/split/i2 and fixtures/split/i4,
// and from the rows of the contracts' tables, never from the code under test.
import { strict as assert } from 'node:assert';
import { test } from 'node:test';
import { createHash } from 'node:crypto';
import * as fs from 'node:fs';
import * as path from 'node:path';
import { canonical, decodePointer, decodeRecord, InstallRefusal, pointerPath, predecessorRoots } from '../airkctl/install';
import { AirkctlVerifier, authenticodeAccepted, windowsOwnerPrivate, type FileFacts, type VerifyHost, type WindowsObservation } from '../airkctl/verify';
import { compatibility, EXTENSION_REQUIREMENTS, parseVersionDocument, VersionDocumentInvalid } from '../airkctl/version';
import { guidance } from '../airkctl/status/guidance';
import { deriveState, executable } from '../airkctl/states';
import { SIGNING_IDENTITY } from '../airkctl/signingIdentity';
import { Airkctl, AirkctlUnavailable } from '../airkctl';
import { nativeExecutionFromInspection } from '../nativeGate';
import type { ServiceStatus, VersionDocument } from '../generated/i2';

const repo = path.resolve(__dirname, '../../../..');
const json = (relative: string) => JSON.parse(fs.readFileSync(path.join(repo, relative), 'utf8'));
const i4 = json('fixtures/split/i4/i4_cases.json') as { pointers: { name: string; text: string; expect: string }[]; records: { name: string; text: string; pointer: string; expect: string }[] };
const currentRecords = json("fixtures/split/i4/i4_records_2.json").records as typeof i4.records;
const outcome = (run: () => unknown) => { try { run(); return 'ok'; } catch (error) { if (error instanceof InstallRefusal) { return error.code; } throw error; } };

test('I4 pointer cases: every reviewed pointer decodes or refuses as the fixture states', () => {
    assert.ok(i4.pointers.length >= 9, 'zero or missing pointer cases is a failure');
    for (const item of i4.pointers) { assert.equal(outcome(() => decodePointer(Buffer.from(item.text, 'utf8'))), item.expect, item.name); }
});

test('I4 record cases: every reviewed record decodes or refuses against its pointer', () => {
    assert.ok(currentRecords.length >= 12, 'zero or missing record cases is a failure');
    for (const item of currentRecords) {
        const pointer = decodePointer(Buffer.from(item.pointer, 'utf8'));
        assert.equal(outcome(() => decodeRecord(Buffer.from(item.text, 'utf8'), pointer)), item.expect, item.name);
    }
});

test('the pointer path is fixed per user and uses the passwd/profile home only (contracts §5.2)', () => {
    assert.equal(pointerPath('C:\\Users\\u', 'win32'), 'C:\\Users\\u\\AppData\\Local\\AIRK\\install-pointer\\current.json');
    assert.equal(pointerPath('/Users/u', 'darwin'), '/Users/u/Library/Application Support/AIRK/install-pointer/current.json');
    assert.equal(pointerPath('/home/u', 'linux'), '/home/u/.config/airk/install-pointer/current.json');
    const source = fs.readFileSync(path.join(repo, 'packages/vscode/src/airkctl/verify.ts'), 'utf8');
    assert.match(source, /os\.userInfo\(\)\.homedir/);
    assert.doesNotMatch(source, /os\.homedir\(\)|process\.env\.(HOME|LOCALAPPDATA|XDG_CONFIG_HOME)/);
    assert.ok(predecessorRoots('/home/u', 'linux').includes('/home/u/.local/lib/airk/runtime'));
    assert.ok(predecessorRoots('C:\\Users\\u', 'win32').includes('C:\\Users\\u\\AppData\\Local\\AIRK\\standalone'));
});

test('the extension signing identity equals the checked-in C10 file', () => {
    const identity = json('scripts/signing-identity.json');
    assert.equal(SIGNING_IDENTITY.windows.publisher, identity.windows.publisher);
    assert.equal(SIGNING_IDENTITY.windows.identity_eku, identity.windows.identity_eku);
    assert.equal(SIGNING_IDENTITY.macos.team_id, identity.macos.team_id);
});

// ---- Verification over an injected host ---------------------------------------

const USER = 'S-1-5-21-1-2-3-1001';
interface Fake { files: Map<string, { kind: FileFacts['kind']; bytes?: Buffer; size?: number; sha256?: string; mtime?: number; uid?: number; mode?: number }>; hashes: number; observation?: WindowsObservation }
function fakeHost(platform: 'win32' | 'linux', fake: Fake, developmentMode = false): VerifyHost {
    const api = platform === 'win32' ? path.win32 : path.posix;
    const norm = (file: string) => platform === 'win32' ? api.normalize(file).toLowerCase() : api.normalize(file);
    const get = (file: string) => fake.files.get(norm(file));
    return {
        platform, developmentMode, home: platform === 'win32' ? 'C:\\Users\\fixture' : '/home/fixture', uid: 1000,
        async lstat(file) {
            const item = get(file);
            if (item) { return { kind: item.kind, size: item.size ?? item.bytes?.length ?? 0, nlink: 1, uid: item.uid ?? 1000, mode: item.mode ?? 0o600, dev: 1, ino: 1, mtimeMs: item.mtime ?? 1 }; }
            // Ancestors of a known file are folders.
            const prefix = norm(file) + (platform === 'win32' ? '\\' : '/');
            return [...fake.files.keys()].some(key => key.startsWith(prefix) || norm(file) === norm(api.parse(file).root))
                ? { kind: 'directory', size: 0, nlink: 1, uid: 1000, mode: 0o700, dev: 1, ino: 1, mtimeMs: 1 } : undefined;
        },
        realpath: async file => file,
        read: async file => { const item = get(file); if (!item?.bytes) { throw new Error('ENOENT'); } return item.bytes; },
        sha256: async file => { fake.hashes++; return get(file)?.sha256 ?? ''; },
        windows: async paths => fake.observation ?? { user: USER, defaultOwner: USER, acl: paths.map(item => ({ path: item, owner: USER, allowed: [USER, 'S-1-5-18', 'S-1-5-32-544'] })),
            signature: { status: 'Valid', subject: SIGNING_IDENTITY.windows.publisher, ekus: ['1.3.6.1.5.5.7.3.3', SIGNING_IDENTITY.windows.identity_eku] } },
    };
}
function windowsInstall(): Fake {
    const valid = currentRecords.find(item => item.name === 'valid record')!;
    const pointer = decodePointer(Buffer.from(valid.pointer, 'utf8'));
    const files: Fake['files'] = new Map();
    const add = (file: string, value: Fake['files'] extends Map<string, infer V> ? V : never) => files.set(path.win32.normalize(file).toLowerCase(), value);
    add(pointerPath('C:\\Users\\fixture', 'win32'), { kind: 'file', bytes: Buffer.from(valid.pointer, 'utf8') });
    add(path.win32.join(pointer.program, 'install-record.json'), { kind: 'file', bytes: Buffer.from(valid.text, 'utf8') });
    add(path.win32.join(pointer.program, 'bin', 'airk.exe'), { kind: 'file', size: 4_000_000, sha256: '1'.repeat(64) });
    return { files, hashes: 0 };
}

// The real session binder uses the Node host's absolute-path rules. Keep the
// Windows signing tests on their Windows fixture and give sessions a host-native path.
function sessionInstall() {
    const fixture = windowsInstall();
    let host = fakeHost('win32', fixture);
    let pointerFile = fixture.files.get(pointerPath(host.home, host.platform).toLowerCase())!;
    const pointer = decodePointer(pointerFile.bytes!);
    let recordFile = fixture.files.get(path.win32.join(pointer.program, pointer.record).toLowerCase())!;
    if (process.platform !== 'win32') {
        const original = decodeRecord(recordFile.bytes!, pointer);
        const program = '/home/fixture/.local/lib/airk';
        const record = {
            ...original,
            target: 'x86_64-unknown-linux-gnu',
            executables: {
                airkctl: { ...original.executables.airkctl, path: 'bin/airk' },
                airk: { ...original.executables.airk, path: 'service/airksvc' },
            },
            locations: { program, data: '/home/fixture/data', state: '/home/fixture/state',
                cache: '/home/fixture/cache', logs: '/home/fixture/logs' },
            signing: { platform: 'linux', signed: false, integrity: 'record-sha256' },
            installed_by: { ...original.installed_by, installer: 'install_sh' },
        };
        recordFile = { kind: 'file', bytes: Buffer.from(canonical(record)) };
        pointerFile = { kind: 'file', bytes: Buffer.from(canonical({
            ...pointer, program, record_sha256: createHash('sha256').update(recordFile.bytes!).digest('hex'),
        })) };
        fixture.files.clear();
        host = fakeHost('linux', fixture);
        fixture.files.set(pointerPath(host.home, host.platform), pointerFile);
        fixture.files.set(path.posix.join(program, pointer.record), recordFile);
        fixture.files.set(path.posix.join(program, record.executables.airkctl.path), {
            kind: 'file', size: record.executables.airkctl.bytes, sha256: record.executables.airkctl.sha256, mode: 0o700,
        });
    }
    return { host, pointerFile, recordFile, installId: pointer.install_id };
}

test('no pointer is "not installed"; a pre-split root is reported, never used', async () => {
    const fake: Fake = { files: new Map(), hashes: 0 };
    assert.deepEqual(await new AirkctlVerifier(fakeHost('win32', fake)).verify(), { state: 'not_found', predecessor: false, pointer: pointerPath('C:\\Users\\fixture', 'win32') });
    fake.files.set('c:\\users\\fixture\\appdata\\local\\airk\\runtime', { kind: 'directory' });
    const found = await new AirkctlVerifier(fakeHost('win32', fake)).verify();
    assert.equal(found.state, 'not_found'); assert.equal(found.state === 'not_found' && found.predecessor, true);
});

test('a signed Windows installation verifies, and the result is cached by file identity', async () => {
    const fake = windowsInstall(), verifier = new AirkctlVerifier(fakeHost('win32', fake));
    const first = await verifier.verify();
    assert.equal(first.state, 'verified');
    assert.equal(first.state === 'verified' && first.signature, 'signed');
    assert.equal(first.state === 'verified' && first.airkctl.toLowerCase(), 'c:\\users\\fixture\\appdata\\local\\programs\\airk\\bin\\airk.exe');
    await verifier.verify();
    assert.equal(fake.hashes, 1, 'an unchanged file identity is not hashed again');
    fake.files.get('c:\\users\\fixture\\appdata\\local\\programs\\airk\\bin\\airk.exe')!.mtime = 2;
    await verifier.verify();
    assert.equal(fake.hashes, 2, 'a changed file identity is verified again');
});

test('verification refuses before any execution: digest, ACL, link, signature', async () => {
    const digest = windowsInstall(); digest.files.get('c:\\users\\fixture\\appdata\\local\\programs\\airk\\bin\\airk.exe')!.sha256 = '9'.repeat(64);
    assert.deepEqual(await stateOf(digest), ['unverified', 'installation_digest_mismatch']);
    const size = windowsInstall(); size.files.get('c:\\users\\fixture\\appdata\\local\\programs\\airk\\bin\\airk.exe')!.size = 5;
    assert.deepEqual(await stateOf(size), ['unverified', 'installation_digest_mismatch']);
    const shared = windowsInstall();
    shared.observation = { user: USER, defaultOwner: USER, acl: [], signature: { status: 'Valid', subject: SIGNING_IDENTITY.windows.publisher, ekus: [SIGNING_IDENTITY.windows.identity_eku] } };
    assert.deepEqual(await stateOf(shared), ['unverified', 'installation_not_owner_private']);
    const linked = windowsInstall(); linked.files.set('c:\\users\\fixture\\appdata\\local\\airk', { kind: 'link' });
    assert.deepEqual(await stateOf(linked), ['unverified', 'installation_link']);
    const notSigned = async (owned: readonly string[]): Promise<WindowsObservation> => ({ user: USER, defaultOwner: USER, acl: owned.map(file => ({ path: file, owner: USER, allowed: [USER] })), signature: { status: 'NotSigned', subject: '', ekus: [] } });
    const paths = await new AirkctlVerifier({ ...fakeHost('win32', windowsInstall()), windows: notSigned }).verify();
    assert.equal(paths.state === 'unverified' && paths.code, 'installation_signature', 'an unsigned airk is refused in production');
    const development = await new AirkctlVerifier({ ...fakeHost('win32', windowsInstall(), true), windows: notSigned }).verify();
    assert.equal(development.state === 'verified' && development.signature, 'unsigned_development', 'accepted only in development or test mode');
    async function stateOf(fake: Fake) { const result = await new AirkctlVerifier(fakeHost('win32', fake)).verify(); return [result.state, result.state === 'unverified' ? result.code : undefined]; }
});

test('the Windows ACL and Authenticode rules match the reviewed policy', () => {
    const administrators = 'S-1-5-32-544';
    const token = { user: USER, defaultOwner: USER };
    const administratorsOwnedFile = { path: 'x', owner: administrators, allowed: [USER] };
    assert.equal(windowsOwnerPrivate({ path: 'x', owner: USER, allowed: [USER, 'S-1-5-18', administrators] }, token), undefined);
    assert.equal(windowsOwnerPrivate(administratorsOwnedFile, { ...token, defaultOwner: administrators }), undefined);
    assert.match(windowsOwnerPrivate(administratorsOwnedFile, token)!, /another account/);
    assert.match(windowsOwnerPrivate({ path: 'x', owner: 'S-1-5-21-9', allowed: [USER] }, token)!, /another account/);
    assert.match(windowsOwnerPrivate({ path: 'x', owner: USER, allowed: [USER, 'S-1-1-0'] }, token)!, /S-1-1-0/);
    assert.equal(authenticodeAccepted({ status: 'Valid', subject: SIGNING_IDENTITY.windows.publisher, ekus: [SIGNING_IDENTITY.windows.identity_eku] }), undefined);
    assert.match(authenticodeAccepted({ status: 'HashMismatch', subject: SIGNING_IDENTITY.windows.publisher, ekus: [SIGNING_IDENTITY.windows.identity_eku] })!, /HashMismatch/);
    assert.match(authenticodeAccepted({ status: 'Valid', subject: 'CN=Someone Else', ekus: [SIGNING_IDENTITY.windows.identity_eku] })!, /publisher/);
    assert.match(authenticodeAccepted({ status: 'Valid', subject: SIGNING_IDENTITY.windows.publisher, ekus: [] })!, /EKU/);
});

test('Linux rests on the owner-private record digest; group- or other-writable files are refused', async () => {
    const home = '/home/fixture', program = '/home/fixture/.local/lib/airk-service';
    const record = { schema: 'airk-install-record/2', install_id: '0d'.repeat(16), version: '1.9.0', channel: 'stable', target: 'x86_64-unknown-linux-gnu',
        contracts: { i1_protocol: 1, i2_contract: 1, i3_admin: 1, i4_record: 1, state: 'airk-state/1' },
        executables: { airkctl: { path: 'bin/airk', sha256: '1'.repeat(64), bytes: 10 }, airk: { path: 'service/airksvc', sha256: '2'.repeat(64), bytes: 20 } },
        admin_assets: { inventory_sha256: '3'.repeat(64), bundle_sha256: '4'.repeat(64) },
        locations: { program, data: '/home/fixture/.local/share/airk-service', state: '/home/fixture/.local/state/airk-service', cache: '/home/fixture/.cache/airk-service', logs: '/home/fixture/.local/state/airk-service/logs' },
        signing: { platform: 'linux', signed: false, integrity: 'record-sha256' },
        installed_by: { operation_id: '0e'.repeat(16), installer: 'install_sh', installed_unix_ms: 1 } };
    const recordText = canonical(record);
    const pointerText = canonical({ schema: 'airk-install-pointer/1', install_id: '0d'.repeat(16), program, record: 'install-record.json',
        record_sha256: createHash('sha256').update(recordText).digest('hex'), version: '1.9.0', written_unix_ms: 2 });
    const make = (mode = 0o600): Fake => ({ hashes: 0, files: new Map([
        [pointerPath(home, 'linux'), { kind: 'file' as const, bytes: Buffer.from(pointerText), mode }],
        [`${program}/install-record.json`, { kind: 'file' as const, bytes: Buffer.from(recordText) }],
        [`${program}/bin/airk`, { kind: 'file' as const, size: 10, sha256: '1'.repeat(64) }],
    ]) });
    const verified = await new AirkctlVerifier(fakeHost('linux', make())).verify();
    assert.equal(verified.state === 'verified' && verified.signature, 'digest_only');
    const writable = await new AirkctlVerifier(fakeHost('linux', make(0o620))).verify();
    assert.equal(writable.state === 'unverified' && writable.code, 'installation_not_owner_private');
});

// ---- Version handshake (contracts §3.5, §3.6) ------------------------------------

const versions = json('fixtures/split/i2/version.json') as { documents: { name: string; json: unknown }[]; forward_compatible: { name: string; json: unknown }[] };
test('version documents: every reviewed document parses; unknown fields are ignored', () => {
    for (const item of [...versions.documents, ...versions.forward_compatible]) { assert.doesNotThrow(() => parseVersionDocument(JSON.stringify(item.json)), item.name); }
    assert.throws(() => parseVersionDocument('{'), VersionDocumentInvalid);
    assert.throws(() => parseVersionDocument(JSON.stringify({ ...(versions.documents[0].json as object), schema: 'airkctl-version/2' })), /unknown_schema/);
    assert.throws(() => parseVersionDocument(' '.repeat(64 * 1024 + 1)), /oversize/, 'matrix row 9: an oversized document is refused');
});

const base = (versions.documents[0].json as VersionDocument);
const doc = (changes: Partial<VersionDocument>): VersionDocument => ({ ...structuredClone(base), ...changes });
const superset = ['session/2', 'tools/1', 'events/1', 'window-scope/1', 'agents/1', 'agents-entry-remove/1', 'admin-launch/1'];
const serviceStatus = (installId?: string): ServiceStatus => ({ schema: 'airkctl-service-status/1',
    installation: { state: 'complete', ...(installId === undefined ? {} : { install_id: installId }) },
    service: { state: 'running', health: {}, explicitly_stopped: false, pending_lifecycle: null } });
const commandResult = (value: unknown) => ({ exitCode: 0, signal: null, stdout: Buffer.from(JSON.stringify(value)),
    stderr: Buffer.alloc(0), timedOut: false, overflow: false });
test('compatibility matrix rows decide from the contract and capabilities, never product order', () => {
    // Row 1: product versions differ; same contract, superset of capabilities.
    assert.deepEqual(compatibility(doc({ version: '1.9.1', capabilities: superset })), { compatible: true, contract: 1, disabled: [] });
    // Row 2: contract 2 only → incompatible, both versions shown, no session.
    const row2 = compatibility(doc({ i2_contract: 2, i2_contracts_supported: [2], capabilities: superset }));
    assert.equal(row2.compatible, false);
    assert.equal(!row2.compatible && row2.reason, 'unsupported_contract');
    assert.deepEqual(!row2.compatible && row2.airkctl, { version: '1.9.0', contracts: [2] });
    // Row 3: extension {1,2}, airk 1 → compatible on 1.
    assert.deepEqual(compatibility(doc({ capabilities: superset }), { ...EXTENSION_REQUIREMENTS, supported: [1, 2] }), { compatible: true, contract: 1, disabled: [] });
    // Row 4: a required capability is missing.
    const row4 = compatibility(doc({ capabilities: superset.filter(item => item !== 'window-scope/1') }), { ...EXTENSION_REQUIREMENTS, required: ['session/2', 'window-scope/1'] });
    assert.equal(!row4.compatible && row4.reason, 'missing_capability'); assert.deepEqual(!row4.compatible && row4.missing, ['window-scope/1']);
    // Row 5: an optional capability is missing → compatible, feature disabled with a reason.
    const row5 = compatibility(doc({ capabilities: superset.filter(item => item !== 'events/1') }));
    assert.deepEqual(row5.compatible && row5.disabled, [{ capability: 'events/1', feature: 'Live status and job updates' }]);
    // Row 6: unknown capability strings are ignored.
    assert.deepEqual(compatibility(doc({ capabilities: [...superset, 'future/9'] })), { compatible: true, contract: 1, disabled: [] });
    // Rows 7–8: a mismatched pair or an incomplete installation never runs.
    assert.equal((compatibility(doc({ capabilities: superset, installation: { state: 'complete', pair: 'mismatch' } })) as { reason?: string }).reason, 'pair_mismatch');
    assert.equal((compatibility(doc({ capabilities: superset, installation: { state: 'incomplete' } })) as { reason?: string }).reason, 'installation_incomplete');
    assert.equal((compatibility(versions.documents[1].json as VersionDocument) as { reason?: string }).reason, 'not_installed');
});

test('User native execution off overrides workspace on before every AIRK launch', async () => {
    const settings = { globalValue: false, workspaceValue: true };
    const host = fakeHost('win32', windowsInstall());
    let launches = 0;
    const airkctl = new Airkctl({
        clientVersion: '1.9.0', verifyHost: host, noticePollMs: 0,
        gate: () => nativeExecutionFromInspection(settings) ? undefined : 'native_execution_disabled',
        spawner: async () => { launches++; throw new Error('unexpected AIRK launch'); },
    });
    try {
        assert.deepEqual(await airkctl.check(), { kind: 'gated', reason: 'native_execution_disabled' });
        await assert.rejects(airkctl.openAdmin(['--page', 'index-library']), (error: unknown) =>
            error instanceof AirkctlUnavailable && error.reason === 'native_execution_disabled');
        await assert.rejects(airkctl.session.json(['scope', 'defaults']));
        assert.equal(airkctl.session.launches, 0);
        assert.equal(launches, 0);
    } finally { airkctl.dispose(); }
});

test('disabling native execution while image verification waits prevents the Admin launch', async () => {
    const settings = { globalValue: true, workspaceValue: true };
    const { host, installId } = sessionInstall();
    const pointer = pointerPath(host.home, host.platform);
    let started!: () => void, released!: () => void;
    const start = new Promise<void>(resolve => { started = resolve; });
    const release = new Promise<void>(resolve => { released = resolve; });
    let capture = false;
    const launches: string[][] = [];
    const airkctl = new Airkctl({
        clientVersion: '1.9.0', noticePollMs: 0,
        verifyHost: { ...host, lstat: async file => {
            if (capture && file === pointer) { started(); await release; }
            return host.lstat(file);
        } },
        gate: () => nativeExecutionFromInspection(settings) ? undefined : 'native_execution_disabled',
        spawner: async (_file, argv) => {
            launches.push([...argv]);
            const result = argv[0] === 'version' ? doc({ capabilities: superset, executable_sha256: '1'.repeat(64),
                installation: { state: 'complete', pair: 'exact', install_id: installId } }) :
                serviceStatus(installId);
            return { exitCode: 0, signal: null, stdout: Buffer.from(JSON.stringify(result)), stderr: Buffer.alloc(0), timedOut: false, overflow: false };
        },
    });
    try {
        assert.equal((await airkctl.check()).kind, 'ready');
        assert.deepEqual(launches, [['version', '--output', 'json'], ['service', 'status', '--output', 'json']]);
        capture = true;
        const opened = airkctl.openAdmin(['--page', 'index-library']);
        const refused = assert.rejects(opened, (error: unknown) =>
            error instanceof AirkctlUnavailable && error.reason === 'native_execution_disabled');
        await start;
        settings.globalValue = false;
        released();
        await refused;
        assert.equal(launches.length, 2, 'the Admin one-shot never reached the spawner');
        assert.deepEqual(await airkctl.check(), { kind: 'gated', reason: 'native_execution_disabled' });
        assert.equal(airkctl.session.launches, 0);
    } finally {
        released();
        airkctl.dispose();
    }
});

// ---- States (plan §8.3) -----------------------------------------------------------

test('every plan §8.3 state is derived, and only verified states execute airkctl', () => {
    const installId = '0d'.repeat(16);
    const verified = { state: 'verified', signature: 'signed', pointer: { install_id: installId } } as never;
    const installed = serviceStatus(installId);
    const document = { version: '1.9.0', capabilities: superset, installation: installed.installation };
    const ok = { compatible: true as const, contract: 1, disabled: [] };
    const cases: [string, Parameters<typeof deriveState>[0]][] = [
        ['gated', { extensionVersion: '1.9.0', gate: 'workspace_untrusted' }],
        ['not_installed', { extensionVersion: '1.9.0', verification: { state: 'not_found', predecessor: true, pointer: 'p' } }],
        ['unverified', { extensionVersion: '1.9.0', verification: { state: 'unverified', code: 'installation_link', detail: 'd', pointer: 'p' } }],
        ['unverified', { extensionVersion: '1.9.0', verification: verified, version: { invalid: 'version_document_oversize' } }],
        ['incompatible', { extensionVersion: '1.9.0', verification: verified, version: { document, compatibility: compatibility(doc({ i2_contract: 2, i2_contracts_supported: [2] })) } }],
        ['stopped', { extensionVersion: '1.9.0', verification: verified, version: { document, compatibility: ok }, status: { value: { ...installed, service: { state: 'not_running' } } } }],
        ['refused', { extensionVersion: '1.9.0', verification: verified, version: { document, compatibility: ok }, status: { error: { airkctl_error: 1, class: 'refused', code: 'registry_busy', retryable: true, retry_after_ms: 250, message: 'busy' } } }],
        ['ready', { extensionVersion: '1.9.0', verification: verified, version: { document, compatibility: ok }, status: { value: installed } }],
    ];
    for (const [kind, observed] of cases) { assert.equal(deriveState(observed).kind, kind, kind); }
    const predecessor = deriveState(cases[1][1]);
    assert.equal(predecessor.kind === 'not_installed' && predecessor.predecessor, true);
    const refused = deriveState(cases[6][1]);
    assert.deepEqual(refused.kind === 'refused' && refused.error, (cases[6][1].status as { error: unknown }).error, 'the exact native error and retry details are kept');
    assert.deepEqual(cases.map(([, observed]) => executable(deriveState(observed))), [false, false, false, false, false, true, false, true]);
});

test('Portable I4 accepts the archive root and refuses the former flat layout and unknown installers',()=>{
    const portable=json('fixtures/split/i4/portable_cases.json') as {record:string;pointer:string;legacy_i4_sha256:string};
    assert.equal(createHash('sha256').update(fs.readFileSync(path.join(repo,'fixtures/split/i4/i4_cases.json'))).digest('hex'),portable.legacy_i4_sha256);
    const current=json('fixtures/split/i4/portable_records_2.json') as {record:string;pointer:string;former_flat_record:string;former_flat_pointer:string};
    const pointer=decodePointer(Buffer.from(current.pointer,'utf8'));
    const record=decodeRecord(Buffer.from(current.record,'utf8'),pointer);
    assert.equal(record.installed_by.installer,'portable');
    assert.equal(canonical(record),current.record);
    assert.equal(record.executables.airk.path, 'runtime/airksvc.exe');
    assert.equal(record.executables.airkctl.path, 'runtime/airk.exe');
    assert.equal(outcome(()=>decodeRecord(Buffer.from(current.former_flat_record,'utf8'),decodePointer(Buffer.from(current.former_flat_pointer,'utf8')))),'install_file_malformed');
    const foreign={...record,installed_by:{...record.installed_by,installer:'unreviewed'}};
    const foreignBytes=Buffer.from(canonical(foreign),'utf8');
    assert.equal(outcome(()=>decodeRecord(foreignBytes,{...pointer,record_sha256:createHash('sha256').update(foreignBytes).digest('hex')})),'install_file_malformed');
});
test('Portable I4 native-emitted semantics agree with the existing strict decoder',{skip:!process.env.AIRK_PORTABLE_CASE_INPUT},()=>{
    const native=JSON.parse(fs.readFileSync(process.env.AIRK_PORTABLE_CASE_INPUT!,'utf8')) as {record_text:string;pointer_text:string;record_accepted:boolean;installer:string};
    assert.equal(native.record_accepted,true);assert.equal(native.installer,'portable');
    const record=decodeRecord(Buffer.from(native.record_text,'utf8'),decodePointer(Buffer.from(native.pointer_text,'utf8')));
    assert.equal(record.installed_by.installer,native.installer);assert.equal(canonical(record),native.record_text);
});

test('gated guidance names the exact prerequisite and one recovery action', () => {
    const cases = [
        {
            state: { kind: 'gated', reason: 'workspace_untrusted' } as const,
            status: '$(shield) AIRK: trust needed',
            action: 'airk.manageWorkspaceTrust',
        },
        {
            state: { kind: 'gated', reason: 'native_execution_disabled' } as const,
            status: '$(shield) AIRK: native execution off',
            action: 'airk.enableNativeExecution',
        },
    ];

    for (const item of cases) {
        const actual = guidance(item.state);
        assert.equal(actual.severity, 'info', item.state.reason);
        assert.equal(actual.status, item.status, item.state.reason);
        assert.equal(actual.actions[0], item.action, item.state.reason);
        assert.ok(!actual.actions.includes('airk.downloadService'));
        assert.ok(!actual.actions.includes('airk.serviceStart'));
    }
});
test('a corrupt canonical I4 pointer offers only recovery and starts no native process', async () => {
    const fixture = windowsInstall(), host = fakeHost('win32', fixture);
    const file = fixture.files.get(pointerPath(host.home, host.platform).toLowerCase())!;
    const canonicalPointer = file.bytes!.toString('utf8');
    const corrupted = canonicalPointer.replace(/"record_sha256":"[0-9a-f]{64}"/, `"record_sha256":"${'0'.repeat(64)}"`);
    assert.notEqual(corrupted, canonicalPointer);
    file.bytes = Buffer.from(corrupted);
    const airkctl = new Airkctl({ clientVersion: '1.9.0', verifyHost: host, gate: () => undefined, noticePollMs: 0,
        spawner: async () => { assert.fail('a corrupt record must never execute'); } });
    try {
        const state = await airkctl.check();
        assert.equal(state.kind, 'unverified');
        assert.match(guidance(state).message, /install_record_digest/);
        assert.deepEqual(guidance(state).actions, ['airk.checkAgain', 'airk.management2.service', 'airk.showExtensionOutput']);
    } finally { airkctl.dispose(); }
});

test('a verified pointer with a contradictory version or unknown status cannot offer fresh setup', async () => {
    const fixture = windowsInstall(), host = fakeHost('win32', fixture);
    const verification = await new AirkctlVerifier(host).verify();
    assert.equal(verification.state, 'verified');
    const installed = serviceStatus(verification.pointer.install_id);
    const absent = doc({ installation: { state: 'not_found' } });
    const compatible = doc({ capabilities: superset, installation: { ...installed.installation, pair: 'exact' } });
    const base = { extensionVersion: '1.9.0', verification };
    const disagreement = deriveState({ ...base, version: { document: absent, compatibility: compatibility(absent) } });
    assert.equal(disagreement.kind, 'unverified');
    const unknown = deriveState({ ...base, version: { document: compatible, compatibility: compatibility(compatible) },
        status: { value: { ...installed, service: { state: 'unknown' } } } });
    assert.equal(unknown.kind, 'refused');
    for (const recovery of [disagreement, unknown]) {
        assert.ok(!guidance(recovery).actions.includes('airk.downloadService'));
        assert.ok(!guidance(recovery).actions.includes('airk.serviceStart'));
    }
});

test('an interactive command gates first and waits for one delayed startup check', { timeout: 5000 }, async () => {
    const { host, installId } = sessionInstall();
    const installed = serviceStatus(installId);
    const launches: string[][] = [];
    let gate: 'workspace_untrusted' | 'native_execution_disabled' | undefined;
    let entered!: () => void, release!: () => void;
    const probing = new Promise<void>(resolve => { entered = resolve; });
    const replying = new Promise<void>(resolve => { release = resolve; });
    const airkctl = new Airkctl({
        clientVersion: '1.9.0', verifyHost: host, gate: () => gate, noticePollMs: 0,
        spawner: async (_file, argv) => {
            launches.push([...argv]);
            if (argv[0] === 'version') return commandResult(doc({ capabilities: superset, executable_sha256: '1'.repeat(64),
                installation: { ...installed.installation, pair: 'exact' } }));
            entered();
            await replying;
            return commandResult({ ...installed, service: {
                state: 'running', health: { instance: 'fixture' }, explicitly_stopped: false, pending_lifecycle: null,
            } });
        },
    });
    try {
        for (const reason of ['workspace_untrusted', 'native_execution_disabled'] as const) {
            gate = reason;
            assert.deepEqual(await airkctl.checkForCommand(), { kind: 'gated', reason });
            assert.equal(airkctl.state.kind, 'checking', 'A refused command did not run discovery.');
            assert.deepEqual(launches, []);
        }
        gate = undefined;
        let completed = false;
        const pending = airkctl.checkForCommand().then(result => { completed = true; return result; });
        await probing;
        assert.equal(completed, false);
        assert.equal(airkctl.checkingForCommand, true);
        release();
        assert.equal((await pending).kind, 'ready');
        assert.equal(airkctl.checkingForCommand, false);
        assert.equal((await airkctl.checkForCommand()).kind, 'ready');
        assert.deepEqual(launches, [['version', '--output', 'json'], ['service', 'status', '--output', 'json']]);
    } finally {
        release();
        airkctl.dispose();
    }
});

test('a stopped window sees an external start through local status polling only', async () => {
    const { host, installId } = sessionInstall();
    const installed = serviceStatus(installId);
    const commands: string[][] = [], states: string[] = [];
    let now = 1000, running = false, trusted = true;
    const airkctl = new Airkctl({ clientVersion: '1.9.0', verifyHost: host, noticePollMs: 0, now: () => now,
        gate: () => trusted ? undefined : 'workspace_untrusted',
        spawner: async (_file, argv) => {
            commands.push([...argv]);
            const value = argv[0] === 'version' ? doc({ capabilities: superset, executable_sha256: '1'.repeat(64),
                installation: { ...installed.installation, pair: 'exact' } })
                : { ...installed,
                    service: running ? { state: 'running', health: { instance: 'new' }, explicitly_stopped: false, pending_lifecycle: null }
                        : { state: 'not_running' } };
            return { exitCode: 0, signal: null, stdout: Buffer.from(JSON.stringify(value)), stderr: Buffer.alloc(0), timedOut: false, overflow: false };
        } });
    airkctl.onDidChangeState(state => states.push(state.kind));
    try {
        await airkctl.check();
        now += 6000; await airkctl.poll();
        assert.deepEqual(states, ['stopped'], 'an unchanged observation must stay quiet');
        running = true;
        now += 6000; await airkctl.poll();
        assert.deepEqual(states, ['stopped', 'ready']);
        assert.equal(airkctl.state.kind === 'ready' && (airkctl.state.health as { instance: string }).instance, 'new');
        assert.deepEqual(commands, [
            ['version', '--output', 'json'], ['service', 'status', '--output', 'json'],
            ['version', '--output', 'json'], ['service', 'status', '--output', 'json'],
            ['version', '--output', 'json'], ['service', 'status', '--output', 'json'],
        ]);
        assert.equal(airkctl.session.launches, 0, 'polling itself must not launch a session or start the service');
        now += 6000; await airkctl.poll();
        assert.equal(commands.length, 6, 'ready windows do not poll service status');
        running = false; await airkctl.check();
        trusted = false; now += 6000; await airkctl.poll();
        assert.equal(airkctl.state.kind, 'gated');
        assert.equal(commands.length, 8, 'polling must respect revoked trust');
    } finally { airkctl.dispose(); }
});

test('version and status each require a valid canonical install ID before a session can bind', async () => {
    const { host, installId } = sessionInstall();
    const attempts: string[] = [];
    let versionId: string | undefined = installId, statusId: string | undefined = installId;
    const airkctl = new Airkctl({ clientVersion: '1.9.0', verifyHost: host, gate: () => undefined, noticePollMs: 0,
        spawner: async (_file, argv) => {
            attempts.push(argv[0]);
            return commandResult(argv[0] === 'version'
                ? doc({ capabilities: superset, executable_sha256: '1'.repeat(64), installation: { ...serviceStatus(versionId).installation, pair: 'exact' } })
                : serviceStatus(statusId));
        } });
    try {
        for (const [stage, id, code] of [
            ['version', undefined, 'version_document_install_mismatch'],
            ['version', 'bad-id', 'version_document_install_mismatch'],
            ['version', '9'.repeat(32), 'version_document_install_mismatch'],
            ['status', undefined, 'installation_disagreement'],
            ['status', 'bad-id', 'installation_disagreement'],
            ['status', '9'.repeat(32), 'installation_disagreement'],
        ] as const) {
            versionId = statusId = installId;
            assert.equal((await airkctl.check()).kind, 'ready');
            assert.equal(airkctl.session.verifiedImage()?.installId, installId);
            if (stage === 'version') { versionId = id; } else { statusId = id; }
            attempts.length = 0;
            const state = await airkctl.check();
            assert.equal(state.kind === 'unverified' && state.code, code);
            assert.deepEqual(attempts, stage === 'version' ? ['version'] : ['version', 'service']);
            assert.equal(airkctl.session.verifiedImage(), undefined, 'a prior healthy session must also be unbound');
        }
    } finally { airkctl.dispose(); }
});

test('only a typed status loss from the verified install can be observed as stopped', async () => {
    const { host, installId } = sessionInstall();
    let errorCode = 'service_channel_disconnected', versionId: string | undefined = installId;
    let statusCalls = 0;
    const airkctl = new Airkctl({ clientVersion: '1.9.0', verifyHost: host, gate: () => undefined, noticePollMs: 0,
        spawner: async (_file, argv) => {
            if (argv[0] === 'version') { return commandResult(doc({ capabilities: superset, executable_sha256: '1'.repeat(64),
                installation: { ...serviceStatus(versionId).installation, pair: 'exact' } })); }
            statusCalls++;
            return { ...commandResult(null), exitCode: 3, stdout: Buffer.alloc(0),
                stderr: Buffer.from(JSON.stringify({ airkctl_error: 1, class: 'service_missing', code: errorCode,
                    retryable: true, message: 'Lost contact.' })) };
        } });
    try {
        assert.equal((await airkctl.check()).kind, 'stopped');
        assert.equal(airkctl.session.verifiedImage()?.installId, installId);
        errorCode = 'service_start_failed';
        const refused = await airkctl.check();
        assert.equal(refused.kind === 'refused' && refused.error.code, 'service_start_failed');
        assert.equal(airkctl.session.verifiedImage(), undefined);
        versionId = undefined;
        assert.equal((await airkctl.check()).kind, 'unverified');
        assert.equal(statusCalls, 2, 'missing version identity cannot be recovered by a synthetic status observation');
    } finally { airkctl.dispose(); }
});

test('a changed canonical record fences an active one-shot and rebinds before use even with the same install ID', async () => {
    const { host, pointerFile, recordFile } = sessionInstall();
    const pointer = decodePointer(pointerFile.bytes!);
    const original = decodeRecord(recordFile.bytes!, pointer);
    const statePath = original.locations.state;
    const changedRecord = { ...original, locations: { ...original.locations,
        state: statePath.slice(0, -1) + (statePath.endsWith('X') ? 'Y' : 'X') } };
    const bytes = Buffer.from(canonical(changedRecord));
    assert.equal(bytes.length, recordFile.bytes!.length, 'file identity facts can stay unchanged');
    const digest = createHash('sha256').update(bytes).digest('hex');
    assert.notEqual(digest, pointer.record_sha256);
    const newPointer = Buffer.from(canonical({ ...pointer, record_sha256: digest }));
    const handshake = doc({ capabilities: superset, executable_sha256: '1'.repeat(64),
        installation: { ...serviceStatus(pointer.install_id).installation, pair: 'exact' } });
    let replaced = false, entered!: () => void, release!: () => void;
    const oneShotStarted = new Promise<void>(resolve => { entered = resolve; });
    const oneShotReply = new Promise<void>(resolve => { release = resolve; });
    const airkctl: Airkctl = new Airkctl({ clientVersion: '1.9.0', verifyHost: host, gate: () => undefined, noticePollMs: 0,
        spawner: async (_file, argv) => {
            if (argv[0] === 'open') { entered(); await oneShotReply; return commandResult({ from: 'old installation' }); }
            if (argv[0] === 'version' && replaced) {
                assert.equal(airkctl.session.verifiedImage(), undefined, 'the binding is retired before re-handshaking');
            }
            return commandResult(argv[0] === 'version' ? handshake : serviceStatus(pointer.install_id));
        } });
    try {
        assert.equal((await airkctl.check()).kind, 'ready');
        const before = airkctl.installation!;
        const stale = assert.rejects(airkctl.openAdmin(), { reason: 'installation_changed' });
        await oneShotStarted;
        recordFile.bytes = bytes; pointerFile.bytes = newPointer; replaced = true;
        assert.equal((await airkctl.check()).kind, 'ready');
        const after = airkctl.installation!;
        assert.equal(after.pointer.install_id, pointer.install_id);
        assert.equal(after.pointer.record_sha256, digest);
        assert.equal(after.airkctl, before.airkctl);
        assert.equal(after.sha256, before.sha256);
        assert.notEqual(after.identity, before.identity);
        assert.equal(airkctl.session.verifiedImage()?.installId, pointer.install_id);
        release();
        await stale;
    } finally { release(); airkctl.dispose(); }
});
