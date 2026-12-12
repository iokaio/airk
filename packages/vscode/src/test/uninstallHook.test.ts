// SPDX-License-Identifier: Apache-2.0
// `vscode:uninstall` removes only editor-owned storage (plan §8.5).
// The Windows ACL probe is read-only. Cleanup is confined to the extension folder.
import { strict as assert } from 'node:assert';
import { test } from 'node:test';
import * as fs from 'node:fs/promises';
import * as os from 'node:os';
import * as path from 'node:path';
import { editorUninstall, editorUserData, EXTENSION_ID, removeEditorStorage } from '../uninstallHook';

test('the editor user-data folder follows the standard per-user layouts only', () => {
    assert.equal(editorUserData('/home/u/.vscode/extensions', '/home/u', 'linux'), '/home/u/.config/Code');
    assert.equal(editorUserData('/home/u/.vscode-insiders/extensions', '/home/u', 'linux'), '/home/u/.config/Code - Insiders');
    assert.equal(editorUserData('/Users/u/.vscode/extensions', '/Users/u', 'darwin'), '/Users/u/Library/Application Support/Code');
    assert.equal(editorUserData('C:\\Users\\u\\.vscode\\extensions', 'C:\\Users\\u', 'win32', 'C:\\Users\\u\\AppData\\Roaming'), 'C:\\Users\\u\\AppData\\Roaming\\Code');
    // Portable, custom or foreign layouts are left alone.
    assert.equal(editorUserData('/opt/vscode/data/extensions', '/home/u', 'linux'), undefined);
    assert.equal(editorUserData('/home/u/.cursor/extensions', '/home/u', 'linux'), undefined);
    assert.equal(editorUserData('/home/other/.vscode/extensions', '/home/u', 'linux'), undefined);
    assert.equal(editorUserData('C:\\Users\\u\\.vscode\\extensions', 'C:\\Users\\u', 'win32'), undefined, 'no APPDATA, no guess');
});

test('only this extension\'s global storage folder is removed; a link is refused', async () => {
    const root = await fs.mkdtemp(path.join(os.tmpdir(), 'airk-uninstall-'));
    try {
        const storage = path.join(root, 'User', 'globalStorage', EXTENSION_ID), other = path.join(root, 'User', 'globalStorage', 'other.extension');
        await fs.mkdir(path.join(storage, 'workbench'), { recursive: true }); await fs.mkdir(other, { recursive: true });
        await fs.writeFile(path.join(storage, 'workbench', 'session.json'), '{}'); await fs.writeFile(path.join(other, 'keep.json'), '{}');
        assert.equal(await removeEditorStorage(root), 'removed');
        await assert.rejects(fs.lstat(storage));
        assert.equal(await fs.readFile(path.join(other, 'keep.json'), 'utf8'), '{}');
        assert.equal(await removeEditorStorage(root), 'absent');
        const target = path.join(root, 'elsewhere'); await fs.mkdir(target);
        await fs.symlink(target, storage, process.platform === 'win32' ? 'junction' : 'dir');
        assert.equal(await removeEditorStorage(root), 'refused');
        await fs.access(target);
    } finally { await fs.rm(root, { recursive: true, force: true }); }
});

test('the shipped uninstall owner removes only the storage of a disposable supported profile', async t => {
    const root = await fs.mkdtemp(path.join(os.tmpdir(), 'airk-uninstall-profile-'));
    t.after(() => fs.rm(root, { recursive: true, force: true }));
    const platform = process.platform === 'win32' || process.platform === 'darwin' ? process.platform : 'linux';
    const home = path.join(root, 'profile'), appData = path.join(home, 'AppData', 'Roaming');
    const extensions = path.join(home, '.vscode', 'extensions');
    const userData = editorUserData(extensions, home, platform, appData)!;
    const target = path.join(userData, 'User', 'globalStorage', EXTENSION_ID);
    const protectedPaths = [
        path.join(userData, 'User', 'globalStorage', 'another.extension', 'state.json'),
        path.join(root, 'service', 'install-pointer', 'current.json'),
        path.join(root, 'service', 'projects', 'catalog.sqlite3'),
        path.join(root, 'source', '.mcp.json'),
    ];
    await fs.mkdir(target, { recursive: true });
    await fs.writeFile(path.join(target, 'cache.json'), '{}');
    for (const file of protectedPaths) {
        await fs.mkdir(path.dirname(file), { recursive: true });
        await fs.writeFile(file, 'keep original');
    }
    assert.equal(await editorUninstall(extensions, home, platform, appData), 'removed');
    assert.equal(await editorUninstall(extensions, home, platform, appData), 'absent');
    for (const file of protectedPaths) assert.equal(await fs.readFile(file, 'utf8'), 'keep original');
    assert.equal(await editorUninstall(path.join(home, 'other', 'extensions'), home, platform, appData), 'unsupported');
});

test('uninstall refuses links at the user-data, User and globalStorage boundaries', async t => {
    const root = await fs.mkdtemp(path.join(os.tmpdir(), 'airk-uninstall-boundary-'));
    t.after(() => fs.rm(root, { recursive: true, force: true }));
    const segments = ['Code', 'User', 'globalStorage', EXTENSION_ID];
    for (const offset of [0, 1, 2]) {
        const home = path.join(root, String(offset));
        const linkedParent = path.join(home, ...segments.slice(0, offset + 1));
        const service = path.join(root, 'service-' + offset);
        const unrelated = path.join(service, ...segments.slice(offset + 1), 'receipt.json');
        await fs.mkdir(path.dirname(linkedParent), { recursive: true });
        await fs.mkdir(path.dirname(unrelated), { recursive: true });
        await fs.writeFile(unrelated, 'keep original');
        await fs.symlink(service, linkedParent, process.platform === 'win32' ? 'junction' : 'dir');
        assert.equal(await removeEditorStorage(path.join(home, 'Code')), 'refused', segments[offset]);
        assert.equal(await fs.readFile(unrelated, 'utf8'), 'keep original');
    }
});

test('uninstall allows a redirected parent above the owned editor profile', async t => {
    const root = await fs.mkdtemp(path.join(os.tmpdir(), 'airk-uninstall-redirection-'));
    t.after(() => fs.rm(root, { recursive: true, force: true }));
    const platform = process.platform === 'win32' || process.platform === 'darwin' ? process.platform : 'linux';
    const home = path.join(root, 'home');
    const extensions = path.join(home, '.vscode', 'extensions');
    const appData = path.join(home, 'AppData', 'Roaming');
    const profile = editorUserData(extensions, home, platform, appData)!;
    const redirected = path.join(root, 'redirected');
    const storage = path.join(redirected, path.basename(profile), 'User', 'globalStorage');
    const owned = path.join(storage, EXTENSION_ID);
    const neighbor = path.join(storage, 'another.extension', 'keep.json');
    await fs.mkdir(owned, { recursive: true });
    await fs.writeFile(path.join(owned, 'remove.json'), '{}');
    await fs.mkdir(path.dirname(neighbor), { recursive: true });
    await fs.writeFile(neighbor, 'keep the redirected neighbor');

    const ancestor = path.dirname(profile);
    await fs.mkdir(path.dirname(ancestor), { recursive: true });
    await fs.symlink(redirected, ancestor, platform === 'win32' ? 'junction' : 'dir');

    assert.equal(await editorUninstall(extensions, home, platform, appData), 'removed');
    await assert.rejects(fs.lstat(owned), { code: 'ENOENT' });
    assert.equal(await fs.readFile(neighbor, 'utf8'), 'keep the redirected neighbor');
    assert.equal((await fs.lstat(ancestor)).isSymbolicLink(), true);
});

test('uninstall refuses a relative APPDATA or profile path', async () => {
    const home = 'C:\\Users\\u';
    const extensions = path.win32.join(home, '.vscode', 'extensions');
    for (const appData of ['AppData\\Roaming', 'C:AppData\\Roaming', '\\AppData\\Roaming', 'C:\\AppData\\..\\Roaming']) {
        assert.equal(editorUserData(extensions, home, 'win32', appData), undefined);
        assert.equal(await editorUninstall(extensions, home, 'win32', appData), 'unsupported');
    }
    assert.equal(editorUserData('.vscode/extensions', '.', 'linux'), undefined);
    assert.equal(await removeEditorStorage('relative-profile'), 'refused');
});

test('uninstall removes nested link entries and leaves their targets untouched', async t => {
    const root = await fs.mkdtemp(path.join(os.tmpdir(), 'airk-uninstall-nested-link-'));
    t.after(() => fs.rm(root, { recursive: true, force: true }));
    const profile = path.join(root, 'Code');
    const storage = path.join(profile, 'User', 'globalStorage', EXTENSION_ID, 'nested');
    const outside = path.join(root, 'protected');
    const original = path.join(outside, 'keep.json');
    const linked = path.join(storage, 'links', 'outside');
    await fs.mkdir(path.dirname(linked), { recursive: true });
    await fs.mkdir(outside);
    await fs.writeFile(original, 'keep the original target');
    await fs.symlink(outside, linked, process.platform === 'win32' ? 'junction' : 'dir');
    assert.equal((await fs.lstat(linked)).isSymbolicLink(), true);

    assert.equal(await removeEditorStorage(profile), 'removed');
    await assert.rejects(fs.lstat(linked), { code: 'ENOENT' });
    assert.equal(await fs.readFile(original, 'utf8'), 'keep the original target');
});

test('the hook starts no AIRK service or agent command', async () => {
    const source = await fs.readFile(path.resolve(__dirname, '..', '..', 'src', 'uninstallHook.ts'), 'utf8');
    assert.doesNotMatch(source, /spawn\(|runtime uninstall|airkctl/);
});
