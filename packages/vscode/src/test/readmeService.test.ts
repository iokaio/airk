// SPDX-License-Identifier: Apache-2.0
// The Marketplace page and the manifest text. The expectations are reviewed
// literals and are not read from the code under test.
import { strict as assert } from 'node:assert';
import { test } from 'node:test';
import * as fs from 'node:fs';
import * as path from 'node:path';

const root = path.resolve(__dirname, '..', '..');
const README = fs.readFileSync(path.join(root, 'README.md'), 'utf8');
const manifest = JSON.parse(fs.readFileSync(path.join(root, 'package.json'), 'utf8')) as {
    version: string; description: string; homepage: string; bugs: { url: string }; keywords: string[]; contributes: { commands: { command: string; title: string; category: string }[]; configuration: { properties: Record<string, unknown> }[] };
};
const CLIENTS = ['Claude Code', 'Codex', 'GitHub Copilot', 'Grok', 'Antigravity'];

test('the README explains setup from this package, reuse, repair, upgrade, a newer version and later', () => {
    const setup = README.slice(README.indexOf('## Set up AIRK'), README.indexOf('## Install the VS Code extension from a VSIX'));
    assert.match(setup, /needs no download and no second package/);
    assert.match(setup, /Nothing is installed before you approve it/);
    assert.match(setup, /reuses a compatible installation/);
    for (const step of ['**Start service**', '**Review repair**', '**Review upgrade**', '**Update extension**', '**Not now**']) { assert.ok(setup.includes(step), step); }
    assert.match(setup, /never installs an older version over a newer one/);
    assert.ok(setup.includes('(https://airk.ioka.io/index.html)') && setup.includes('(https://github.com/iokaio/airk/releases)'));
});

test('the README puts Marketplace first and names the version, offline route and clients', () => {
    assert.equal(README.split(/\r?\n/)[0], '# AIRK: Local Search for Coding Agents');
    assert.ok(README.includes(`AIRK ${manifest.version} `));
    assert.match(README, /Extensions\*\*, then \*\*…\*\* and \*\*Install from VSIX…\*\*/);
    const firstRoute = README.indexOf('**Install** from the Marketplace');
    const offlineRoute = README.indexOf('## Install the VS Code extension from a VSIX');
    assert.ok(firstRoute >= 0 && firstRoute < offlineRoute);
    assert.ok(README.includes('## Upgrade from AIRK 1.9'));
    assert.ok(README.includes('cannot use or upgrade it'));
    assert.ok(README.includes('[Download the AIRK 1.10 standalone installer](https://airk.ioka.io/#downloads)'));
    assert.ok(README.includes('choose **Check again**'));
    for (const client of CLIENTS) { assert.ok(README.includes(client), client); }
});

test('the README names only commands and settings that the extension has', () => {
    const titles = new Set(manifest.contributes.commands.map(command => `${command.category}: ${command.title}`));
    const settings = new Set(manifest.contributes.configuration.flatMap(section => Object.keys(section.properties)));
    const named = [...README.matchAll(/\*\*(AIRK: [^*]+)\*\*/g)].map(match => match[1]);
    assert.deepEqual([...new Set(named)].sort(), ['AIRK: Open Admin', 'AIRK: Open Admin in Browser', 'AIRK: Open Agent Setup', 'AIRK: Set Up or Repair AIRK', 'AIRK: VS Code and Copilot MCP Server']);
    for (const name of named) { assert.ok(titles.has(name), name); }
    for (const [, name] of README.matchAll(/`(airk\.[A-Za-z.]+)`/g)) { assert.ok(settings.has(name), name); }
});

test('the Marketplace description fits its budget', () => {
    const { description, version } = manifest;
    assert.ok(description.length <= 200, `description is ${description.length} characters`);
    for (const client of CLIENTS) { assert.ok(description.includes(client), client); }
    assert.match(description, /Install from the Marketplace or a VSIX/);
    assert.ok(description.includes(version));
    assert.equal(manifest.homepage, 'https://airk.ioka.io/');
    assert.ok(README.includes(manifest.bugs.url + '/new'));
    assert.match(README, /discord[.]gg\/hZXq6HgdYx/);
    assert.ok(!manifest.keywords.includes('semantic search'));
});
