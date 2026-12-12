// SPDX-License-Identifier: Apache-2.0
// Run a maintained private driver under the native I4 review fixture.
import assert from 'node:assert/strict';
import { isAbsolute } from 'node:path';
import { pathToFileURL } from 'node:url';

const [, capture, project, client, control, folder, catalogRoot] = process.argv;
const driver = process.env.AIRK_UI_REVIEW_DRIVER;
assert.ok(capture?.replaceAll('\\', '/').endsWith('/scripts/ui-review/capture.mjs'));
assert.ok(driver && isAbsolute(driver), 'Pass an absolute maintained driver in AIRK_UI_REVIEW_DRIVER');
assert.match(project ?? '', /^prj_[a-f0-9]{32}$/);
for (const path of [client, control, folder, catalogRoot]) assert.ok(path && isAbsolute(path));
const entry = new URL(process.env.AIRK_UI_REVIEW_ENTRY);
assert.equal(entry.hostname, '127.0.0.1');
assert.ok(entry.port, 'The I4 service must supply its own loopback port');
assert.ok(entry.protocol === 'http:' || entry.protocol === 'https:');
const { run } = await import(pathToFileURL(driver));
await run({ entry, project, client, control, folder, catalogRoot });
// Node preloads this module before the default screenshot driver.
process.exit(0);
