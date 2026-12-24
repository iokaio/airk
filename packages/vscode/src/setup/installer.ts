// SPDX-License-Identifier: Apache-2.0
//! Runs the installer of this extension's own package. The program runs from a
//! private copy, which is checked again before each launch, because VS Code can
//! remove the extension folder while setup runs. The installer decides about
//! reuse, repair, upgrade and recovery; this file only starts it and reads its
//! result.
import type { Stats } from 'node:fs';
import { createHash, randomUUID } from 'node:crypto';
import * as fs from 'node:fs/promises';
import * as os from 'node:os';
import * as path from 'node:path';
import { spawnBounded, type Spawner } from '../airkctl/runner';
import { SIGNING_IDENTITY } from '../airkctl/signingIdentity';
import { authenticodeAccepted, systemVerifyHost, windowsOwnerPrivate, type VerifyHost } from '../airkctl/verify';
import type { SetupBundle } from './bundle';
import { decodeResult, MAX_RESULT_BYTES } from './result';
import type { SetupAction, SetupResult, ShortcutChoice } from './view';

function installerEnvironment(): NodeJS.ProcessEnv {
    const env: NodeJS.ProcessEnv = { ...process.env, LC_ALL: 'C' };
    for (const name of Object.keys(env)) {
        if (['BASH_ENV', 'ENV', 'CDPATH', 'SHELLOPTS', 'BASHOPTS'].includes(name) || name.startsWith('BASH_FUNC_')) { delete env[name]; }
    }
    return env;
}
/** Standard OS Gatekeeper assessment, with no developer tool or consent UI. */
export async function assessMacInstaller(spawner: Spawner, file: string, directory: string): Promise<boolean> {
    const result = await spawner('/usr/sbin/spctl', ['--assess', '--type', 'open', '--context', 'context:primary-signature', '--verbose=2', file],
        { env: installerEnvironment(), cwd: directory, timeoutMs: 60_000, maxStdout: 65_536, maxStderr: 65_536 });
    return result.exitCode === 0 && !result.timedOut && !result.overflow
        && /^source=Notarized Developer ID\r?$/m.test(Buffer.concat([result.stdout, result.stderr]).toString('utf8'));
}

export type InstallerRequest =
    | { readonly kind: 'review' }
    | { readonly kind: 'approve'; readonly action: SetupAction; readonly acknowledgeReset?: boolean; readonly shortcut?: ShortcutChoice };
/** One finished run. `output` is what the process printed, for a run without a result. */
export interface InstallerRun { readonly exitCode: number; readonly result?: SetupResult; readonly output: string; readonly folder: string }
/** The process may still run or its result is unknown. Only a new review can tell what happened. */
export class InstallerOutcomeUnknown extends Error {
    constructor(readonly folder: string) { super('The result of AIRK setup is not known. Check again to see what is installed.'); }
}

/** The exact arguments of one run, each value one argument. */
export function installerArguments(bundle: SetupBundle, request: InstallerRequest, result: string): string[] {
    const call = bundle.invocation;
    const put = (rows: readonly string[], name: string, value: string) => rows.map(row => row.replace(`{${name}}`, () => value));
    const args = [...call.unattended];
    if (request.kind === 'review') { args.push(...call.review); }
    else {
        args.push(...put(call.approve, 'action', request.action));
        if (request.acknowledgeReset) { args.push(...call.acknowledge_reset); }
        // The original shortcut stays with every other action.
        if (request.action === 'install') {
            const choice = request.shortcut ?? { kind: 'automatic' };
            args.push(...choice.kind === 'named' ? put(call.shortcut.named, 'name', choice.name) : call.shortcut[choice.kind]);
        }
    }
    return [...args, ...put(call.result, 'path', result)];
}

/** Injection ports for deterministic failures; production uses only defaults. */
export interface InstallerPorts {
    readonly platform?: NodeJS.Platform;
    readonly verifier?: VerifyHost;
    readonly spawner?: Spawner;
    readonly stagingRoot?: string;
    readonly lstat?: (file: string) => Promise<Stats>;
}

const messageOf = (error: unknown) => error instanceof Error ? error.message : String(error);
const RUN_LIMIT_MS = 30 * 60_000;
const REVIEW_LIMIT_MS = 120_000;

export class BundledInstaller {
    private readonly platform: NodeJS.Platform;
    private readonly verifier: VerifyHost;
    private readonly spawner: Spawner;
    /** The private copy that `release` may remove. An approved run takes it out of
     * here until it succeeded or changed nothing. */
    private folder?: string;
    private runs = 0;
    constructor(private readonly bundle: SetupBundle, private readonly log: (line: string) => void, private readonly ports: InstallerPorts = {}) {
        this.platform = ports.platform ?? process.platform;
        this.verifier = ports.verifier ?? systemVerifyHost(false);
        this.spawner = ports.spawner ?? spawnBounded;
    }

    private async tool(file: string, args: readonly string[], folder: string, timeoutMs: number): Promise<{ exitCode: number; stdout: string }> {
        const result = await this.spawner(file, args, { env: installerEnvironment(), cwd: folder, timeoutMs, maxStdout: 1 << 20, maxStderr: 1 << 20 });
        if (result.timedOut || result.overflow || result.exitCode === null) { throw new Error(`${path.basename(file)} did not finish.`); }
        if (result.exitCode !== 0) { this.log(result.stderr.toString('utf8')); }
        return { exitCode: result.exitCode, stdout: result.stdout.toString('utf8') };
    }

    /** Copy the installer to a new private folder. */
    private async stage(): Promise<string> {
        const { installer } = this.bundle;
        const folder = await fs.mkdtemp(path.join(this.ports.stagingRoot ?? os.tmpdir(), 'airk-installer-'));
        await fs.chmod(folder, 0o700);
        if (this.platform === 'win32') {
            const system = path.join(process.env.SystemRoot ?? 'C:\\Windows', 'System32');
            const observation = await this.verifier.windows!([folder], path.join(system, 'WindowsPowerShell', 'v1.0', 'powershell.exe'));
            const restricted = await this.tool(path.join(system, 'icacls.exe'), [folder, '/inheritance:r', '/grant:r', `*${observation.user}:(OI)(CI)F`,
                '*S-1-5-18:(OI)(CI)F', '*S-1-5-32-544:(OI)(CI)F', '/q'], folder, 30_000);
            if (restricted.exitCode !== 0) { throw new Error('The private setup folder could not be restricted.'); }
        }
        const damaged = () => new Error('The AIRK installer in this extension is damaged. Install the extension again.');
        // Every byte of the copy comes from the one file that is open here.
        const source = await fs.open(installer.path, 'r');
        let target: fs.FileHandle | undefined;
        try {
            const facts = await source.stat();
            if (!facts.isFile() || facts.size !== installer.bytes) { throw damaged(); }
            target = await fs.open(path.join(folder, installer.file), 'wx', 0o600);
            const digest = createHash('sha256');
            let used = 0;
            for await (const part of source.createReadStream({ autoClose: false }) as AsyncIterable<Buffer>) {
                used += part.length;
                if (used > installer.bytes) { break; }
                digest.update(part);
                await target.writeFile(part);
            }
            await target.sync();
            if (used !== installer.bytes || digest.digest('hex') !== installer.sha256) { throw damaged(); }
        } finally { await target?.close(); await source.close(); }
        return folder;
    }
    private async unchanged(file: string): Promise<void> {
        const { installer } = this.bundle, facts = await (this.ports.lstat ?? ((item: string) => fs.lstat(item)))(file);
        if (!facts.isFile() || facts.isSymbolicLink() || facts.nlink !== 1 || facts.size !== installer.bytes
            || await this.verifier.sha256(file) !== installer.sha256) { throw new Error('The private copy of the AIRK installer changed.'); }
    }
    private async verify(folder: string): Promise<string> {
        const { installer } = this.bundle, file = path.join(folder, installer.file);
        const parent = await (this.ports.lstat ?? ((item: string) => fs.lstat(item)))(folder);
        if (!parent.isDirectory() || parent.isSymbolicLink()
            || (this.platform !== 'win32' && ((parent.mode & 0o077) !== 0 || parent.uid !== process.getuid?.()))) {
            throw new Error('The private setup folder is no longer private.');
        }
        await this.unchanged(file);
        if (this.platform === 'win32') {
            const observation = await this.verifier.windows!([folder, file], file);
            if (observation.acl.some(acl => windowsOwnerPrivate(acl, observation)) || authenticodeAccepted(observation.signature)) {
                throw new Error('The publisher of the AIRK installer could not be verified.');
            }
        } else if (installer.signature === 'developer_id' && (!await this.verifier.codesign!(file, SIGNING_IDENTITY.macos.team_id)
            || !await assessMacInstaller(this.spawner, file, folder))) { throw new Error('The publisher of the AIRK installer could not be verified.'); }
        return file;
    }
    /** Extract the published regular files; an archive link is never accepted. */
    private async extract(folder: string, file: string): Promise<string> {
        const root = this.bundle.installer.file.replace(/\.tar\.gz$/, '');
        const lines = async (option: string) => {
            const listed = await this.tool('/usr/bin/tar', [option, file], folder, 30_000);
            if (listed.exitCode !== 0) { throw new Error('The AIRK installer could not be read.'); }
            return listed.stdout.trim().split('\n');
        };
        if ((await lines('-tzf')).some(name => !name.startsWith(`${root}/`) || name.includes('\\') || name.split('/').includes('..'))
            || (await lines('-tvzf')).some(line => !/^[d-]/.test(line))) { throw new Error('The AIRK installer contains an unsafe path.'); }
        const target = path.join(folder, `extracted-${this.runs}`);
        await fs.mkdir(target, 0o700);
        if ((await this.tool('/usr/bin/tar', ['-xzf', file, '--no-same-owner', '--no-same-permissions', '-C', target], folder, 60_000)).exitCode !== 0) {
            throw new Error('The AIRK installer could not be extracted.');
        }
        return path.join(target, root);
    }

    /**
     * One run. `stopped` ends a review at any time. An approved run is never
     * stopped by this window: a limit or a closed window leaves it running.
     * `admitted` checks the window once more. It throws, and nothing waits between it and the launch.
     */
    async run(request: InstallerRequest, admitted: () => void = () => {}, stopped?: AbortSignal): Promise<InstallerRun> {
        const folder = this.folder ??= await this.stage();
        stopped?.throwIfAborted();
        const file = await this.verify(folder);
        this.runs++;
        const approve = request.kind === 'approve';
        const resultFile = path.join(folder, `result-${randomUUID()}.json`);
        const args = installerArguments(this.bundle, request, resultFile);
        const { entry, interpreter } = this.bundle.invocation;
        let mount: string | undefined, launched = false, settled = false;
        try {
            let program = file, argv = args;
            if (interpreter && entry) {
                program = interpreter;
                if (this.platform === 'darwin') {
                    mount = path.join(folder, `mounted-${this.runs}`);
                    await fs.mkdir(mount, 0o700);
                    if ((await this.tool('/usr/bin/hdiutil', ['attach', file, '-mountpoint', mount, '-readonly', '-nobrowse', '-noautoopen'], folder, 60_000)).exitCode !== 0) {
                        mount = undefined;
                        throw new Error('The AIRK installer image could not be opened.');
                    }
                    argv = [path.join(mount, entry), ...args];
                } else { argv = [path.join(await this.extract(folder, file), entry), ...args]; }
            }
            await this.unchanged(file);
            stopped?.throwIfAborted();
            admitted();
            if (approve) { this.folder = undefined; }
            launched = true;
            const ran = await this.spawner(program, argv, { env: installerEnvironment(), cwd: folder,
                timeoutMs: approve ? RUN_LIMIT_MS : REVIEW_LIMIT_MS, maxStdout: 1 << 20, maxStderr: 1 << 20, preserveProcessOnLimit: approve,
                ...(approve || !stopped ? {} : { signal: stopped }) });
            const output = `${ran.stdout.toString('utf8')}${ran.stderr.toString('utf8')}`.trim();
            if (output) { this.log(output); }
            if (ran.timedOut || ran.overflow || ran.exitCode === null) {
                if (approve) { this.log(`AIRK setup keeps its files in ${folder}`); throw new InstallerOutcomeUnknown(folder); }
                throw new Error('The AIRK setup review did not finish.');
            }
            settled = true;
            const result = await this.read(resultFile).catch(error => {
                if (!approve) { throw error; }
                // Setup ran, and what it wrote says nothing.
                this.log(`${messageOf(error)} AIRK setup keeps its files in ${folder}`);
                throw new InstallerOutcomeUnknown(folder);
            });
            if (ran.exitCode === 0 || result?.state === 'reviewed') { this.folder = folder; }
            return { exitCode: ran.exitCode, ...(result ? { result } : {}), output, folder };
        } finally {
            // A mounted image stays while an approved installer may still use it.
            if (mount && (settled || !launched || !approve)) {
                await this.tool('/usr/bin/hdiutil', ['detach', mount], folder, 60_000).catch(error => this.log(String(error)));
            }
        }
    }
    private async read(file: string): Promise<SetupResult | undefined> {
        let facts: Stats;
        try { facts = await fs.lstat(file); } catch (error) {
            if ((error as NodeJS.ErrnoException).code === 'ENOENT') { return undefined; }
            throw error;
        }
        if (!facts.isFile() || facts.isSymbolicLink() || facts.size > MAX_RESULT_BYTES) { throw new Error('AIRK setup wrote a result that this extension cannot read (file).'); }
        return decodeResult(await fs.readFile(file));
    }
    /** Remove the private copy. The folder of an approved run that failed or is unknown stays. */
    async release(): Promise<void> {
        const folder = this.folder;
        this.folder = undefined;
        if (!folder) { return; }
        await fs.rm(folder, { recursive: true, force: true, maxRetries: 3 }).catch(error => this.log(`AIRK setup files were not removed: ${String(error)}`));
    }
}
