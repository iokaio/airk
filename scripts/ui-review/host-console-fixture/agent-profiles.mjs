// SPDX-License-Identifier: Apache-2.0
import { lstatSync, mkdirSync, mkdtempSync, realpathSync } from 'node:fs';
import { isAbsolute, join, relative, sep } from 'node:path';

const homes = {
    CLAUDE_CONFIG_DIR: 'claude',
    CODEX_HOME: 'codex',
    COPILOT_HOME: 'copilot',
    HOME: 'home',
    USERPROFILE: 'home',
    APPDATA: 'roaming',
    LOCALAPPDATA: 'local',
    XDG_CONFIG_HOME: 'xdg',
    VSCODE_PORTABLE: 'code-portable',
};
const blocked = new Set([...Object.keys(homes), 'HOMEDRIVE', 'HOMEPATH']);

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

    const root = mkdtempSync(join(serviceRoot, 'agent-profiles-'));
    for (const folder of new Set(Object.values(homes))) mkdirSync(join(root, folder), { mode: 0o700 });

    const environment = Object.fromEntries(Object.entries(inherited).filter(([key]) => !blocked.has(key.toUpperCase())));
    for (const [key, folder] of Object.entries(homes)) environment[key] = join(root, folder);
    Object.freeze(environment);

    const verify = (argv = []) => {
        requireRealDirectory(scratch);
        requireRealDirectory(serviceRoot);
        requireRealDirectory(root);
        for (const key of Object.keys(homes)) requireRealDirectory(environment[key]);
        // The native skills owner uses the effective account's OS home, which HOME and USERPROFILE cannot redirect.
        if (argv.some((arg, index) => arg === 'agents' && argv[index + 1] === 'skills')) {
            throw new Error('The private fixture cannot prove isolation for agent skills.');
        }
    };
    verify();
    return { environment, verify };
}
