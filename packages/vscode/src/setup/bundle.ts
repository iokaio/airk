// SPDX-License-Identifier: Apache-2.0
//! The installer that a target VSIX contains, as `installer/setup.json`
//! describes it (`airk-extension-setup/1`, owned by scripts/package-vsix.py).
//! The file lies beside the extension's own code and has the same trust. Only the
//! closed shape below is accepted, and a signature it names must equal the
//! identity pinned in this extension.
import * as fs from 'node:fs/promises';
import * as path from 'node:path';
import { isDeepStrictEqual } from 'node:util';
import { SIGNING_IDENTITY } from '../airkctl/signingIdentity';

export const SETUP_SCHEMA = 'airk-extension-setup/1';
export type SetupPlatform = 'win32-x64' | 'linux-x64' | 'darwin-arm64' | 'darwin-x64';
export type InstallerKind = 'windows_inno' | 'linux_tar' | 'macos_dmg';
export interface SetupInvocation {
    readonly entry: string | null; readonly interpreter: string | null;
    readonly unattended: readonly string[]; readonly review: readonly string[]; readonly approve: readonly string[];
    readonly result: readonly string[]; readonly acknowledge_reset: readonly string[];
    readonly shortcut: { readonly automatic: readonly string[]; readonly none: readonly string[]; readonly named: readonly string[] };
}
export interface SetupBundle {
    readonly version: string; readonly platform: SetupPlatform;
    /** Absolute path of the installation and upgrade text. */
    readonly guide: string;
    readonly installer: {
        readonly file: string; readonly path: string; readonly bytes: number; readonly sha256: string;
        readonly kind: InstallerKind; readonly signature: 'authenticode' | 'developer_id' | 'unsigned';
    };
    readonly invocation: SetupInvocation;
}
export type BundleState =
    /** The internal base build: development only. */
    | { readonly kind: 'absent' }
    | { readonly kind: 'refused'; readonly message: string }
    | { readonly kind: 'ready'; readonly bundle: SetupBundle };

const MAX_SETUP_BYTES = 64 * 1024;
const MAX_INSTALLER_BYTES = 1024 * 1024 * 1024;
/** How each platform runs its installer. The package must describe exactly this. */
const SCRIPT = {
    unattended: ['--silent'], review: ['--review'], approve: ['--approve', '{action}'], result: ['--result', '{path}'], acknowledge_reset: ['--acknowledge-reset'],
    shortcut: { automatic: [], none: ['--no-cli-alias'], named: ['--cli-alias', '{name}'] },
} as const;
const DMG = { kind: 'macos_dmg', suffix: 'dmg', invocation: { entry: 'Install AIRK.command', interpreter: '/bin/bash', ...SCRIPT } } as const;
const PLATFORMS: Record<SetupPlatform, { target: string; kind: InstallerKind; suffix: string; invocation: SetupInvocation }> = {
    'win32-x64': { target: 'x86_64-pc-windows-msvc', kind: 'windows_inno', suffix: 'exe', invocation: {
        entry: null, interpreter: null, unattended: ['--silent'], review: ['/AIRKREVIEW=1'], approve: ['/AIRKAPPROVE={action}'], result: ['/AIRKRESULT={path}'],
        acknowledge_reset: ['/ACKNOWLEDGE-RESET=1'], shortcut: { automatic: ['/AUTOCLIALIAS=1'], none: ['/NOCLIALIAS=1'], named: ['/CLIALIAS={name}'] },
    } },
    'linux-x64': { target: 'x86_64-unknown-linux-gnu', kind: 'linux_tar', suffix: 'tar.gz', invocation: { entry: 'install.sh', interpreter: '/bin/sh', ...SCRIPT } },
    'darwin-arm64': { target: 'aarch64-apple-darwin', ...DMG },
    'darwin-x64': { target: 'x86_64-apple-darwin', ...DMG },
};
export function hostPlatform(platform: string = process.platform, arch: string = process.arch): SetupPlatform | undefined {
    const name = `${platform}-${arch}`;
    return Object.hasOwn(PLATFORMS, name) ? name as SetupPlatform : undefined;
}

class SetupInvalid extends Error {}
type Rec = Record<string, unknown>;
/** An object with exactly these members. */
const record = (value: unknown, name: string, members: readonly string[]): Rec => {
    if (!value || typeof value !== 'object' || Array.isArray(value) || !isDeepStrictEqual(Object.keys(value).sort(), [...members].sort())) { throw new SetupInvalid(name); }
    return value as Rec;
};
const text = (value: unknown, name: string, limit = 64): string => {
    if (typeof value !== 'string' || !value || value.length > limit || /[\u0000-\u001f\u007f]/.test(value)) { throw new SetupInvalid(name); }
    return value;
};
const digest = (value: unknown, name: string): string => {
    if (typeof value !== 'string' || !/^[0-9a-f]{64}$/.test(value)) { throw new SetupInvalid(name); }
    return value;
};
const same = (value: unknown, expected: unknown, name: string): void => { if (!isDeepStrictEqual(value, expected)) { throw new SetupInvalid(name); } };
const SIGNATURES: Record<InstallerKind, { kind: SetupBundle['installer']['signature'] } & Rec> = {
    windows_inno: { kind: 'authenticode', publisher: SIGNING_IDENTITY.windows.publisher, identity_eku: SIGNING_IDENTITY.windows.identity_eku },
    macos_dmg: { kind: 'developer_id', team_id: SIGNING_IDENTITY.macos.team_id, notarized: true },
    linux_tar: { kind: 'unsigned' },
};

/** Decode the description against this host and this extension. */
export function decodeBundle(value: unknown, host: { platform: SetupPlatform | undefined; version: string; folder: string }): BundleState {
    try {
        const root = record(value, 'document', ['schema', 'version', 'target', 'platform', 'channel', 'guide', 'installer', 'pair', 'invocation']);
        same(root.schema, SETUP_SCHEMA, 'schema');
        const version = text(root.version, 'version'), platform = text(root.platform, 'platform');
        if (platform !== host.platform) {
            return { kind: 'refused', message: `This extension package contains AIRK for ${platform}. Install the package for this computer.` };
        }
        if (version !== host.version) {
            return { kind: 'refused', message: `This extension is version ${host.version} but contains AIRK ${version}. Install the extension again.` };
        }
        const { target, kind, suffix, invocation } = PLATFORMS[host.platform], signature = SIGNATURES[kind], executable = kind === 'windows_inno' ? '.exe' : '';
        const file = `airk-${version}-${target}-installer.${suffix}`;
        same(root.target, target, 'target');
        same(root.guide, 'guide.md', 'guide');
        const installer = record(root.installer, 'installer', ['file', 'bytes', 'sha256', 'kind', 'signature']), pair = record(root.pair, 'pair', ['airk', 'airkctl']);
        same(installer.file, file, 'installer file');
        same(installer.kind, kind, 'installer kind');
        same(installer.signature, signature, 'installer signature');
        same(root.invocation, invocation, 'invocation');
        const bytes = installer.bytes;
        if (!Number.isSafeInteger(bytes) || (bytes as number) < 1 || (bytes as number) > MAX_INSTALLER_BYTES) { throw new SetupInvalid('installer size'); }
        for (const [item, image] of [[pair.airk, 'airksvc'], [pair.airkctl, 'airk']] as const) {
            const row = record(item, image, ['name', 'sha256']);
            same(row.name, image + executable, image);
            digest(row.sha256, image);
        }
        text(root.channel, 'channel');
        return {
            kind: 'ready',
            bundle: {
                version, platform: host.platform, guide: path.join(host.folder, 'guide.md'),
                installer: { file, path: path.join(host.folder, file), bytes: bytes as number, sha256: digest(installer.sha256, 'installer digest'), kind, signature: signature.kind },
                invocation,
            },
        };
    } catch (error) {
        if (!(error instanceof SetupInvalid)) { throw error; }
        return { kind: 'refused', message: `This AIRK package is not complete (${error.message}). Install the extension again.` };
    }
}

/** Read the description beside the installer in the extension folder. */
export async function readBundle(extensionRoot: string, version: string, platform = hostPlatform()): Promise<BundleState> {
    const folder = path.join(extensionRoot, 'installer');
    let bytes: Buffer;
    try {
        bytes = await fs.readFile(path.join(folder, 'setup.json'));
    } catch (error) {
        if ((error as NodeJS.ErrnoException).code === 'ENOENT') { return { kind: 'absent' }; }
        return { kind: 'refused', message: 'This AIRK package is not complete (setup file). Install the extension again.' };
    }
    let value: unknown;
    try {
        if (bytes.length > MAX_SETUP_BYTES) { throw new Error('oversize'); }
        value = JSON.parse(bytes.toString('utf8'));
    } catch {
        return { kind: 'refused', message: 'This AIRK package is not complete (setup file). Install the extension again.' };
    }
    return decodeBundle(value, { platform, version, folder });
}
