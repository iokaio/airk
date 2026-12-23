// SPDX-License-Identifier: Apache-2.0
// The cases of the extension suite that need no AIRK, on the compiled extension
// of this checkout. They open private VS Code windows, so they run only when
// AIRK_TEST_EDITOR names Code.exe:
//   npm run compile --prefix packages/vscode
//   node --test scripts/integrated-suite/extension-suite.test.mjs
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { cp, glob, mkdir, mkdtemp, readFile, realpath, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import test from 'node:test';
import { createRequire } from 'node:module';
import { EXTENSION } from './editor-window.mjs';
import { CASES, EITHER, nextVersion, register, runCases, WITHOUT_AIRK } from './extension-suite.mjs';

const SOURCE = fileURLToPath(new URL('../../packages/vscode/', import.meta.url)), editor = process.env.AIRK_TEST_EDITOR;
const sha = bytes => createHash('sha256').update(bytes).digest('hex');
/** The compiled extension with the files that its manifest puts in the package, without the bundled installer. */
async function staged(to) {
  const manifest = JSON.parse(await readFile(join(SOURCE, 'package.json'), 'utf8')), package_manifest = JSON.stringify(manifest), files = { 'package.json': sha(package_manifest) };
  await mkdir(to, { recursive: true });
  await writeFile(join(to, 'package.json'), package_manifest);
  for await (const entry of glob(manifest.files, { cwd: SOURCE })) {
    await cp(join(SOURCE, entry), join(to, entry), { recursive: true });
    const name = entry.replaceAll('\\', '/');
    if (name === 'images/airk.svg' || /^out\/.+\.js$/.test(name)) files[name] = sha(await readFile(join(to, entry)));
  }
  await writeFile(join(to, 'airk-update.json'), JSON.stringify({ schema: 'airk-extension-update/1', version: manifest.version, files, package_manifest }));
  return manifest.version;
}
/** The installer of a package, by its description. It is no program, and these cases do not run it. */
async function withInstaller(extension, version) {
  const { BYTES, forThisComputer } = createRequire(import.meta.url)('../../packages/vscode/out/test/setupPackage.js'), description = JSON.parse(JSON.stringify(forThisComputer()).replaceAll('1.9.201', version));
  await mkdir(join(extension, 'installer'));
  for (const [name, content] of [['setup.json', JSON.stringify(description)], ['guide.md', '# AIRK'], [description.installer.file, BYTES]]) await writeFile(join(extension, 'installer', name), content);
}
async function privateFolder(t) {
  const directory = await mkdtemp(join(await realpath(tmpdir()), 'airk-editor-'));
  t.after(async () => { assert.ok(!relative(await realpath(tmpdir()), directory).startsWith('..')); await rm(directory, { recursive: true, force: true, maxRetries: 5, retryDelay: 500 }); });
  return directory;
}

test('the next version of an extension is sealed again and marks its pages', async t => {
  const directory = await privateFolder(t), first = join(directory, 'first'), second = join(directory, 'second'), version = await staged(first);
  await nextVersion(first, second, '9.9.9');
  const inventory = JSON.parse(await readFile(join(second, 'airk-update.json'), 'utf8'));
  assert.deepEqual([JSON.parse(await readFile(join(second, 'package.json'), 'utf8')).version, inventory.version], ['9.9.9', '9.9.9']);
  for (const [name, digest] of Object.entries(inventory.files)) assert.equal(sha(await readFile(join(second, name))), digest, name);
  assert.match(await readFile(join(second, 'out/views/assets.js'), 'utf8'), /dataset\.version = \\"9\.9\.9\\"/);
  await writeFile(join(directory, 'extensions.json'), JSON.stringify([{ identifier: { id: 'other.one' }, version: '1.0.0' }]));
  await register(directory, first, version);
  await register(directory, second, '9.9.9');
  assert.deepEqual(JSON.parse(await readFile(join(directory, 'extensions.json'), 'utf8')).map(({ identifier, relativeLocation }) => [identifier.id, relativeLocation]), [['other.one', undefined], [EXTENSION, 'second']]);
});

test('the suite has one case for each duty of a real window', () => {
  assert.deepEqual(Object.keys(CASES), ['setup', 'update', 'views', 'investigation', 'search-expression', 'service', 'review', 'removal', 'map-change', 'upgrade']);
  assert.deepEqual([WITHOUT_AIRK, EITHER], [['setup', 'update'], ['review']]);
});

for (const name of WITHOUT_AIRK) {
  test(`${name}, in a private VS Code window`, { skip: editor ? false : 'AIRK_TEST_EDITOR does not name Code.exe', timeout: 300_000 }, async t => {
    const directory = await privateFolder(t);
    const install = async own => {
      const version = JSON.parse(await readFile(join(SOURCE, 'package.json'), 'utf8')).version, extension = join(own.extensions, `${EXTENSION}-${version}`);
      await staged(extension);
      // In the setup case VS Code runs the folder in test mode, and an installed copy would run beside it.
      if (name === 'setup') await withInstaller(extension, version);
      else await register(own.extensions, extension, version);
      return { extension, version };
    };
    const [receipt] = await runCases([name], { editor: resolve(editor), directory, install });
    if (process.env.AIRK_TEST_EDITOR_CAPTURES) await cp(join(directory, name), join(process.env.AIRK_TEST_EDITOR_CAPTURES, name), { recursive: true, filter: from => !/[\\/](?:profile|extensions|shared|home|next)$/.test(from) });
    assert.equal(receipt.result, 'passed', receipt.error);
  });
}
