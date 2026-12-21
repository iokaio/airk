// SPDX-License-Identifier: Apache-2.0
// Local trust plan C and U110: an AI agent reads over local HTTP without a
// credential, so no page offers one, and none asks for certificate trust.
import assert from 'node:assert/strict';
import test from 'node:test';
import { readdir, readFile } from 'node:fs/promises';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const src = resolve(dirname(fileURLToPath(import.meta.url)), '../src');

test('no Admin page offers a credential, a connection ID, certificate trust or an issuer rotation', async () => {
  const files = (await readdir(src, { recursive: true })).filter(file => /\.tsx?$/.test(file)).map(file => file.replaceAll('\\', '/'));
  for (const page of ['manage/AgentSetup.tsx', 'manage/Sharing.tsx', 'manage/Diagnostics.tsx', 'operations.ts']) assert.ok(files.includes(page), page);
  for (const file of files) {
    const source = await readFile(resolve(src, file), 'utf8');
    for (const forbidden of [/Authorization:/, /headersHelper/, /http_headers_helper/, /<connection-id>/, /agents credential/, /agentsRevoke/, /--connection-id/, /airkToken_/,
      /NODE_EXTRA_CA_CERTS/, /CODEX_CA_CERTIFICATE/, /(?:airk|airkctl) service trust/, /trustStatus/, /rotationStatus/, /https\.trust_status/, /http_trust/, /issuer[-_]rotation/, /ca_sha256/,
      /https:\/\/127\.0\.0\.1/, /certificate trust/i]) {
      assert.doesNotMatch(source, forbidden, `${file} ${forbidden}`);
    }
  }
});
