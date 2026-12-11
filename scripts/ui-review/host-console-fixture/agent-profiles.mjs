// SPDX-License-Identifier: Apache-2.0
import { lstatSync, mkdirSync, mkdtempSync, readdirSync, realpathSync } from 'node:fs';
import { isAbsolute, join, relative, sep, toNamespacedPath } from 'node:path';

const vendorHomes = ['CLAUDE_CONFIG_DIR', 'CODEX_HOME', 'COPILOT_HOME'];
const fallbackHomes = {
    HOME: 'home',
    USERPROFILE: 'home',
    APPDATA: 'roaming',
    LOCALAPPDATA: 'local',
    XDG_CONFIG_HOME: 'xdg',
    VSCODE_PORTABLE: 'code-portable',
};
const blocked = new Set([...vendorHomes, ...Object.keys(fallbackHomes), 'HOMEDRIVE', 'HOMEPATH']);

function inside(parent, target) {
    const path = relative(parent, target);
    return path !== '' && path !== '..' && !path.startsWith('..' + sep) && !isAbsolute(path);
}

function requireRealDirectory(path) {
    if (!lstatSync(path).isDirectory() || realpathSync(path) !== path) {
        throw new Error('Agent configuration requires an unchanged private directory.');
    }
}

/** Keep all native agent configuration reads and writes inside the owned service fixture. */
export function isolateAgentProfiles(scratch, serviceRoot, inherited) {
    requireRealDirectory(scratch);
    requireRealDirectory(serviceRoot);
    if (!inside(scratch, serviceRoot)) throw new Error('The service is outside the private scratch directory.');

    // The debug I4 CLI accepts only its canonical tmp directory for vendor selectors.
    const vendor = join(serviceRoot, 'tmp');
    requireRealDirectory(vendor);
    if (readdirSync(vendor).length) throw new Error('The private vendor directory must start empty.');

    const root = mkdtempSync(join(serviceRoot, 'agent-profiles-'));
    const folders = [...new Set(Object.values(fallbackHomes))].map(folder => join(root, folder));
    for (const folder of folders) mkdirSync(folder, { mode: 0o700 });

    const environment = Object.fromEntries(Object.entries(inherited).filter(([key]) => !blocked.has(key.toUpperCase())));
    for (const key of vendorHomes) environment[key] = toNamespacedPath(vendor);
    for (const [key, folder] of Object.entries(fallbackHomes)) environment[key] = join(root, folder);
    Object.freeze(environment);

    const verify = (argv = []) => {
        requireRealDirectory(scratch);
        requireRealDirectory(serviceRoot);
        requireRealDirectory(root);
        requireRealDirectory(vendor);
        for (const folder of folders) requireRealDirectory(folder);
        // The native skills owner uses the effective account's OS home, which HOME and USERPROFILE cannot redirect.
        if (argv.some((arg, index) => arg === 'agents' && argv[index + 1] === 'skills')) {
            throw new Error('The private fixture cannot prove isolation for agent skills.');
        }
    };
    verify();
    return { environment, verify };
}
