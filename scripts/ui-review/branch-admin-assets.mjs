// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readFile } from 'node:fs/promises';
import { isAbsolute, join } from 'node:path';

const sealedManifest = new URL('../../crates/airk-cli/admin-assets/manifest.json', import.meta.url);
const sha256 = bytes => createHash('sha256').update(bytes).digest('hex');

function assetName(manifest, extension) {
  const names = Object.keys(manifest.files).filter(name => new RegExp('^app\\.[0-9a-f]{8}\\.' + extension + '$').test(name));
  assert.equal(names.length, 1, 'Exactly one Admin ' + extension + ' asset is required');
  return names[0];
}

export async function branchAdminAssets(directory, origin) {
  assert.ok(isAbsolute(directory));
  const sealed = JSON.parse(await readFile(sealedManifest, 'utf8'));
  const branch = JSON.parse(await readFile(join(directory, 'manifest.json'), 'utf8'));
  const manifestSchema = 'airk-admin-assets/1';
  assert.equal(sealed.schema, manifestSchema);
  assert.equal(branch.schema, manifestSchema);
  const shell = await readFile(join(directory, 'index.html'));
  assert.equal(sha256(shell), branch.files['index.html'].sha256);
  let html = shell.toString('utf8');
  const assets = new Map();
  for (const extension of ['js', 'css']) {
    const oldName = assetName(sealed, extension);
    const newName = assetName(branch, extension);
    const bytes = await readFile(join(directory, newName));
    assert.equal(sha256(bytes), branch.files[newName].sha256);
    assert.ok(html.includes('/admin/assets/' + newName));
    html = html.replace('/admin/assets/' + newName, '/admin/assets/' + oldName);
    assets.set('/admin/assets/' + oldName, bytes);
  }
  const patterns = ['/admin/spaces/*', ...assets.keys()]
    .map(path => ({ urlPattern: origin + path, requestStage: 'Response' }));
  const content = Buffer.from(html);
  const files = Object.fromEntries(Object.entries(branch.files).map(([name, file]) => [name, file.sha256]));

  async function respond(browser, event) {
    const url = new URL(event.request.url);
    const shellRequest = url.pathname.startsWith('/admin/spaces/');
    const bytes = shellRequest ? content : assets.get(url.pathname);
    if (url.origin !== origin || event.request.method !== 'GET' || event.responseStatusCode !== 200 || !bytes) {
      await browser.call('Fetch.continueResponse', { requestId: event.requestId });
      return;
    }
    const contentType = event.responseHeaders.find(header => header.name.toLowerCase() === 'content-type')?.value;
    const accepts = shellRequest ? /^text\/html\b/ : /^(?:text\/css|text\/javascript|application\/javascript)\b/;
    assert.match(contentType ?? '', accepts);
    const omitted = new Set(['content-length', 'content-encoding', 'etag', 'last-modified']);
    await browser.call('Fetch.fulfillRequest', {
      requestId: event.requestId, responseCode: 200, body: bytes.toString('base64'),
      responseHeaders: event.responseHeaders.filter(header => !omitted.has(header.name.toLowerCase())),
    });
  }

  return { patterns, files, respond, servedShellSha256: sha256(content) };
}
