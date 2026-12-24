// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { mkdir, mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { test } from 'node:test';
import browserChoice from './browserExecutable.cjs';

const { chromiumUnavailable, resolveBrowser, browserIsExecutable } = browserChoice;

async function fixture(t, platform, env = {}) {
    const home = await mkdtemp(join(tmpdir(), 'airk-browser-select-'));
    t.after(() => rm(home, { recursive: true, force: true }));
    return { home, platform, env };
}

async function image(path) {
    await mkdir(dirname(path), { recursive: true });
    await writeFile(path, '', { mode: 0o700 });
    return path;
}

test('AIRK_BROWSER wins even when Chromium exists and does not fall through if the override is missing', async t => {
    const input = await fixture(t, 'win32');
    await image(join(input.home, 'AppData', 'Local', 'ms-playwright', 'chromium-1243', 'chrome-win64', 'chrome.exe'));
    const explicit = await image(join(input.home, 'explicit', 'msedge.exe'));
    input.env.AIRK_BROWSER = explicit;
    assert.equal(resolveBrowser(input), explicit);
    assert.equal(browserIsExecutable(explicit), true);
    const absent = join(input.home, 'missing', 'chrome.exe');
    input.env.AIRK_BROWSER = absent;
    assert.equal(resolveBrowser(input), absent);
    assert.equal(browserIsExecutable(absent), false);
});

test('Windows selects the newest complete Chromium revision numerically', async t => {
    const input = await fixture(t, 'win32');
    input.env.LOCALAPPDATA = join(input.home, 'Local');
    const cache = join(input.env.LOCALAPPDATA, 'ms-playwright');
    await image(join(cache, 'chromium-999', 'chrome-win', 'chrome.exe'));
    const expected = await image(join(cache, 'chromium-1000', 'chrome-win64', 'chrome.exe'));
    await mkdir(join(cache, 'chromium-1001'), { recursive: true });
    await image(join(cache, 'chromium_headless_shell-1002', 'chrome-win64', 'chrome.exe'));
    assert.equal(resolveBrowser(input), expected);
});

test('macOS searches Playwright’s per-user cache', async t => {
    const input = await fixture(t, 'darwin');
    const expected = await image(join(input.home, 'Library', 'Caches', 'ms-playwright', 'chromium-1243',
        'chrome-mac-arm64', 'Google Chrome for Testing.app', 'Contents', 'MacOS', 'Google Chrome for Testing'));
    assert.equal(resolveBrowser(input), expected);
});

test('Linux uses XDG_CACHE_HOME, and respects a custom Playwright cache', async t => {
    const input = await fixture(t, 'linux');
    input.env.XDG_CACHE_HOME = join(input.home, 'xdg');
    const expected = await image(join(input.env.XDG_CACHE_HOME, 'ms-playwright', 'chromium-1243', 'chrome-linux64', 'chrome'));
    assert.equal(resolveBrowser(input), expected);
    input.env.PLAYWRIGHT_BROWSERS_PATH = join(input.home, 'custom');
    const custom = await image(join(input.env.PLAYWRIGHT_BROWSERS_PATH, 'chromium-1244', 'chrome-linux', 'chrome'));
    assert.equal(resolveBrowser(input), custom);
});

test('missing Chromium neither resolves Edge nor accepts a headless-shell-only or incomplete install', async t => {
    const input = await fixture(t, 'win32');
    input.env['ProgramFiles(x86)'] = join(input.home, 'Program Files (x86)');
    await image(join(input.env['ProgramFiles(x86)'], 'Microsoft', 'Edge', 'Application', 'msedge.exe'));
    assert.equal(resolveBrowser(input), undefined);
    const cache = join(input.home, 'AppData', 'Local', 'ms-playwright');
    await image(join(cache, 'chromium-1243', 'chrome-win64', 'msedge.exe'));
    await image(join(cache, 'chromium_headless_shell-1244', 'chrome-win64', 'chrome.exe'));
    assert.equal(resolveBrowser(input), undefined);
    assert.equal(browserIsExecutable(resolveBrowser(input)), false);
    assert.equal(chromiumUnavailable,
        'Chromium is unavailable. Run npx playwright install chromium or set AIRK_BROWSER to the browser executable.');
});
