// SPDX-License-Identifier: Apache-2.0
/**
 * `vscode:uninstall` (plan §8.5): removes only editor-owned storage of this
 * extension (`<editor user data>/User/globalStorage/iokaio.airk`). It runs no
 * native AIRK command and leaves the service, its indexes, agent
 * configuration and every project source untouched.
 */
import { execFile } from 'node:child_process';
import * as fs from 'node:fs/promises';
import * as os from 'node:os';
import * as path from 'node:path';

export const EXTENSION_ID = 'iokaio.airk';
type Platform = 'win32' | 'darwin' | 'linux';

function absoluteProfile(value: string, api: typeof path): boolean {
    if (!api.isAbsolute(value) || value.split(api === path.win32 ? /[\\/]/ : '/').includes('..')) {
        return false;
    }
    if (api !== path.win32) { return true; }
    const { root } = api.parse(value);
    // A drive-relative or current-drive path depends on the hook's cwd.
    return root[1] === ':' || (root.length > 2 && !/^[\\/]{2}[?.][\\/]/.test(root));
}

/** The editor user-data folder that owns `extensionsDir`, for the standard
 * per-user layouts only; a portable or custom layout returns undefined. */
export function editorUserData(extensionsDir: string, home: string, platform: Platform, appData?: string): string | undefined {
    const api = platform === 'win32' ? path.win32 : path.posix;
    const products: Record<string, string> = { '.vscode': 'Code', '.vscode-insiders': 'Code - Insiders', '.vscode-oss': 'VSCodium' };
    if (!absoluteProfile(home, api) || !absoluteProfile(extensionsDir, api)
        || api.basename(extensionsDir) !== 'extensions') { return undefined; }
    const marker = api.dirname(extensionsDir);
    const same = (a: string, b: string) => platform === 'win32' ? a.toLowerCase() === b.toLowerCase() : a === b;
    if (!same(api.dirname(marker), api.normalize(home))) { return undefined; }
    const product = products[api.basename(marker)];
    if (!product) { return undefined; }
    switch (platform) {
        case 'win32': return appData && absoluteProfile(appData, api) ? api.join(appData, product) : undefined;
        case 'darwin': return api.join(home, 'Library', 'Application Support', product);
        default: return api.join(home, '.config', product);
    }
}

const WINDOWS_OWNER_SCRIPT = `
$ErrorActionPreference = 'Stop'
$sid = [System.Security.Principal.SecurityIdentifier]
$folder = [System.IO.DirectoryInfo]::new($env:AIRK_EDITOR_PROFILE_OWNER_PATH)
$owner = $folder.GetAccessControl([System.Security.AccessControl.AccessControlSections]::Owner).GetOwner($sid)
if (-not $owner.Equals([System.Security.Principal.WindowsIdentity]::GetCurrent().User)) { exit 1 }
`;

function ownedWindowsProfile(root: string): Promise<boolean> {
    // Node exposes a file UID on Unix but no security identifier on Windows.
    const systemRoot = process.env.SystemRoot ?? 'C:\\Windows';
    if (!/^[a-z]:[\\/]/i.test(systemRoot) || !absoluteProfile(systemRoot, path.win32)) {
        return Promise.resolve(false);
    }
    const powershell = path.win32.join(systemRoot, 'System32', 'WindowsPowerShell', 'v1.0', 'powershell.exe');
    const script = Buffer.from(WINDOWS_OWNER_SCRIPT, 'utf16le').toString('base64');
    return new Promise(resolve => {
        execFile(powershell, ['-NoLogo', '-NoProfile', '-NonInteractive', '-EncodedCommand', script], {
            env: { SystemRoot: systemRoot, AIRK_EDITOR_PROFILE_OWNER_PATH: root },
            windowsHide: true, timeout: 4000, maxBuffer: 16 * 1024,
        }, error => resolve(error === null));
    });
}

/** Unlink entries explicitly. Recursive fs.rm on Windows may fall back to stat on EPERM. */
async function removeStorageTree(directory: string): Promise<void> {
    for (const entry of await fs.readdir(directory)) {
        const child = path.join(directory, entry);
        const info = await fs.lstat(child);
        if (info.isDirectory() && !info.isSymbolicLink()) {
            await removeStorageTree(child);
        } else {
            await fs.unlink(child);
        }
    }
    await fs.rmdir(directory);
}

/** Remove the extension directory from the current user's editor profile. */
export async function removeEditorStorage(userData: string): Promise<'removed' | 'absent' | 'refused'> {
    if (!absoluteProfile(userData, process.platform === 'win32' ? path.win32 : path.posix)) { return 'refused'; }
    const components = ['User', 'globalStorage', EXTENSION_ID];
    let storage: string;
    try {
        const data = await fs.lstat(userData);
        if (!data.isDirectory() || data.isSymbolicLink()) { return 'refused'; }
        // Folder redirection may link an ancestor above the editor profile.
        const root = await fs.realpath(userData);
        const owned = process.platform === 'win32'
            ? await ownedWindowsProfile(root)
            : (await fs.lstat(root)).uid === process.getuid?.();
        if (!owned) { return 'refused'; }
        storage = root;
        for (const component of components) {
            storage = path.join(storage, component);
            const info = await fs.lstat(storage);
            if (!info.isDirectory() || info.isSymbolicLink()) { return 'refused'; }
        }
        const resolved = await fs.realpath(storage);
        if (path.relative(root, resolved) !== path.join(...components)) { return 'refused'; }
        storage = resolved;
    } catch (error) {
        if ((error as NodeJS.ErrnoException).code === 'ENOENT') { return 'absent'; }
        throw error;
    }
    await removeStorageTree(storage);
    return 'removed';
}

/** Apply the shipped uninstall hook to a recognized editor profile. */
export async function editorUninstall(extensionsDir: string, home: string, platform: Platform, appData?: string): Promise<'removed' | 'absent' | 'refused' | 'unsupported'> {
    const userData = editorUserData(extensionsDir, home, platform, appData);
    return userData ? removeEditorStorage(userData) : 'unsupported';
}

async function main(): Promise<void> {
    const extensionsDir = path.resolve(__dirname, '..', '..');
    const platform = (process.platform === 'win32' || process.platform === 'darwin' ? process.platform : 'linux') as Platform;
    const result = await editorUninstall(extensionsDir, os.userInfo().homedir, platform, process.env.APPDATA);
    if (result === 'unsupported') { process.stdout.write('AIRK: editor storage location not recognized; nothing was removed.\n'); return; }
    process.stdout.write(`AIRK: editor storage ${result}. AIRK Service, its indexes and agent configuration were not changed.\n`);
}
if (require.main === module) { void main().catch(error => { process.stderr.write(String(error) + '\n'); process.exitCode = 1; }); }
