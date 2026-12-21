// SPDX-License-Identifier: Apache-2.0
// What the extension may start, load and ship.
import assert from 'node:assert/strict';
import * as fs from 'node:fs';
import * as path from 'node:path';
import test from 'node:test';

const ROOT = path.resolve(__dirname, '..', '..'), SOURCE = path.join(ROOT, 'src');
const files = (folder: string): string[] => fs.readdirSync(folder, { withFileTypes: true }).flatMap(entry =>
    entry.isDirectory() ? files(path.join(folder, entry.name)) : [path.join(folder, entry.name)]);
const named = (file: string) => path.relative(SOURCE, file).replaceAll('\\', '/');
const sources = files(SOURCE).filter(file => /\.tsx?$/.test(file) && !named(file).startsWith('test/'));
const using = (pattern: RegExp) => sources.filter(file => pattern.test(fs.readFileSync(file, 'utf8'))).map(named).sort();

test('only the reviewed modules start a process', () => {
    // The uninstall hook runs alone, after VS Code removed the extension.
    assert.deepEqual(using(/node:child_process|from 'child_process'/), ['airkctl/runner.ts', 'airkctl/session.ts', 'uninstallHook.ts']);
    assert.deepEqual(using(/\bspawn\(/), ['airkctl/runner.ts', 'airkctl/session.ts']);
    assert.deepEqual(using(/shell:\s*true|\beval\(|new Function\(/), []);
});
test('nothing opens a network connection', () => {
    assert.deepEqual(using(/\bfetch\(|node:(?:https?|net|tls|dgram|http2)'|\bWebSocket\b|XMLHttpRequest/), []);
});
test('a page never reaches the host: no VS Code API, no Node module and no process', () => {
    for (const file of sources.filter(item => named(item).startsWith('webviews/'))) {
        assert.equal(/from 'vscode'|from 'node:|\brequire\(/.test(fs.readFileSync(file, 'utf8')), false, named(file));
    }
});
test('every module that the running extension loads is shipped and is one that an update accepts', () => {
    const { files: shipped } = JSON.parse(fs.readFileSync(path.join(ROOT, 'package.json'), 'utf8')) as { files: string[] };
    const allowed = (name: string) => shipped.some(pattern => pattern === name || pattern.endsWith('/*.js') && path.posix.dirname(name) === path.posix.dirname(pattern) && name.endsWith('.js'));
    const seen = new Set<string>(), pending = ['out/extension.js', 'out/serviceExtension.js'];
    while (pending.length) {
        const name = pending.pop()!;
        if (seen.has(name)) { continue; }
        seen.add(name);
        assert.ok(allowed(name), `${name} is not in the package`);
        // The name rule of extensionUpdateLoader.ts, written out here.
        assert.match(name, /^out\/(?:(?:airkctl|generated|setup|views)\/)?[A-Za-z0-9_-]+\.js$/);
        for (const [, request] of fs.readFileSync(path.join(ROOT, name), 'utf8').matchAll(/\brequire\("([^"]+)"\)/g)) {
            if (!request.startsWith('.')) { assert.match(request, /^(?:vscode|node:[a-z/_]+)$/, `${name} loads ${request}`); continue; }
            const target = path.posix.join(path.posix.dirname(name), request), file = target.endsWith('.js') ? target : `${target}.js`;
            // The update loader resolves files only, never a folder.
            assert.ok(fs.existsSync(path.join(ROOT, file)), `${name} loads ${request}`);
            pending.push(file);
        }
    }
    assert.ok(seen.size > 20 && seen.has('out/views/assets.js') && seen.has('out/adminCalls.js') && seen.has('out/setup/installer.js'));
    // Every shipped script is reachable, or it is the uninstall hook that VS Code starts itself.
    const present = ['out', 'out/airkctl', 'out/setup', 'out/views'].flatMap(folder => fs.readdirSync(path.join(ROOT, folder)).filter(name => name.endsWith('.js')).map(name => `${folder}/${name}`));
    assert.deepEqual(present.filter(name => !seen.has(name)).sort(), ['out/uninstallHook.js']);
});
