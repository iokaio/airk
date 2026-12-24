// SPDX-License-Identifier: Apache-2.0
// installer/setup.json of each platform, written by hand from P202 T14
// vsix-setup-interface.md, sections 1 and 3.
import { createHash } from 'node:crypto';
import { SIGNING_IDENTITY } from '../airkctl/signingIdentity';

export const BYTES = Buffer.from('the installer');
const sha256 = createHash('sha256').update(BYTES).digest('hex'), A = 'a'.repeat(64), B = 'b'.repeat(64);
const base = { schema: 'airk-extension-setup/1', version: '1.9.201', channel: 'stable', guide: 'guide.md' }, installer = { bytes: BYTES.length, sha256 };
export const windows = (change: (value: any) => void = () => {}) => {
    const value = {
        ...base, target: 'x86_64-pc-windows-msvc', platform: 'win32-x64',
        installer: { file: 'airk-1.9.201-x86_64-pc-windows-msvc-installer.exe', ...installer, kind: 'windows_inno',
            signature: { kind: 'authenticode', publisher: SIGNING_IDENTITY.windows.publisher, identity_eku: SIGNING_IDENTITY.windows.identity_eku } },
        pair: { airk: { name: 'airksvc.exe', sha256: A }, airkctl: { name: 'airk.exe', sha256: B } },
        invocation: { entry: null, interpreter: null, unattended: ['--silent'], review: ['/AIRKREVIEW=1'], approve: ['/AIRKAPPROVE={action}'], result: ['/AIRKRESULT={path}'],
            acknowledge_reset: ['/ACKNOWLEDGE-RESET=1'], shortcut: { automatic: ['/AUTOCLIALIAS=1'], none: ['/NOCLIALIAS=1'], named: ['/CLIALIAS={name}'] } },
    };
    change(value);
    return value;
};
const unix = { pair: { airk: { name: 'airksvc', sha256: A }, airkctl: { name: 'airk', sha256: B } },
    invocation: { unattended: ['--silent'], review: ['--review'], approve: ['--approve', '{action}'], result: ['--result', '{path}'],
        acknowledge_reset: ['--acknowledge-reset'], shortcut: { automatic: [], none: ['--no-cli-alias'], named: ['--cli-alias', '{name}'] } } };
export const linux = () => ({ ...base, target: 'x86_64-unknown-linux-gnu', platform: 'linux-x64', pair: unix.pair,
    installer: { file: 'airk-1.9.201-x86_64-unknown-linux-gnu-installer.tar.gz', ...installer, kind: 'linux_tar', signature: { kind: 'unsigned' } },
    invocation: { ...unix.invocation, entry: 'install.sh', interpreter: '/bin/sh' } });
export const macos = (platform = 'darwin-arm64') => {
    const target = `${platform === 'darwin-arm64' ? 'aarch64' : 'x86_64'}-apple-darwin`;
    return { ...base, target, platform, pair: unix.pair,
        installer: { file: `airk-1.9.201-${target}-installer.dmg`, ...installer, kind: 'macos_dmg', signature: { kind: 'developer_id', team_id: SIGNING_IDENTITY.macos.team_id, notarized: true } },
        invocation: { ...unix.invocation, entry: 'Install AIRK.command', interpreter: '/bin/bash' } };
};
/** The package for the computer that runs the test. */
export const forThisComputer = () => process.platform === 'win32' ? windows() : process.platform === 'darwin' ? macos(`darwin-${process.arch}`) : linux();
