// SPDX-License-Identifier: Apache-2.0
const { accessSync, constants, readdirSync, statSync } = require('node:fs');
const { homedir } = require('node:os');
const { join } = require('node:path');

const chromiumUnavailable = 'Chromium is unavailable. Run npx playwright install chromium or set AIRK_BROWSER to the browser executable.';

const chromiumImages = {
    win32: ['chrome-win64/chrome.exe', 'chrome-win/chrome.exe', 'chrome-win-arm64/chrome.exe'],
    linux: ['chrome-linux64/chrome', 'chrome-linux/chrome', 'chrome-linux-arm64/chrome'],
    darwin: [
        'chrome-mac-arm64/Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing',
        'chrome-mac-x64/Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing',
        'chrome-mac/Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing',
        'chrome-mac/Chromium.app/Contents/MacOS/Chromium',
    ],
};

function browserIsExecutable(file) {
    if (!file) return false;
    try {
        if (!statSync(file).isFile()) return false;
        accessSync(file, constants.X_OK);
        return true;
    } catch {
        return false;
    }
}

function playwrightCache(platform, env, home) {
    if (env.PLAYWRIGHT_BROWSERS_PATH === '0') return undefined;
    if (env.PLAYWRIGHT_BROWSERS_PATH) return env.PLAYWRIGHT_BROWSERS_PATH;
    if (platform === 'win32') return join(env.LOCALAPPDATA || join(home, 'AppData', 'Local'), 'ms-playwright');
    if (platform === 'darwin') return join(home, 'Library', 'Caches', 'ms-playwright');
    return join(env.XDG_CACHE_HOME || join(home, '.cache'), 'ms-playwright');
}

/** Select full Chromium from Playwright's user cache, or the explicit override. */
function resolveBrowser({ platform = process.platform, env = process.env, home = homedir() } = {}) {
    if (env.AIRK_BROWSER !== undefined) return env.AIRK_BROWSER;
    const images = chromiumImages[platform];
    if (!images) return undefined;
    const cache = playwrightCache(platform, env, home);
    if (!cache) return undefined;

    let directories;
    try {
        directories = readdirSync(cache, { withFileTypes: true });
    } catch (error) {
        if (error.code === 'ENOENT' || error.code === 'ENOTDIR') return undefined;
        throw error;
    }
    const releases = directories.flatMap(entry => {
        const version = /^chromium-(\d+)$/.exec(entry.name);
        return entry.isDirectory() && version ? [{ name: entry.name, revision: Number(version[1]) }] : [];
    }).sort((first, second) => second.revision - first.revision);
    for (const release of releases) {
        for (const image of images) {
            const candidate = join(cache, release.name, image);
            if (browserIsExecutable(candidate)) return candidate;
        }
    }
}

module.exports = { browserIsExecutable, chromiumUnavailable, resolveBrowser };
