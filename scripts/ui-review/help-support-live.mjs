// SPDX-License-Identifier: Apache-2.0
// Check the bundled Help against the disposable I4 service owned by browser_journey.rs.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { realpath, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { basename, isAbsolute, join, relative, sep } from 'node:path';
import { person } from '../../packages/admin/test/person.mjs';
import { browserHarness } from '../../packages/ui/test/browserHarness.mjs';

const root = await realpath(process.argv[2]);
const temporary = await realpath(tmpdir());
const child = relative(temporary, root);
assert.ok(child && !isAbsolute(child) && child.split(sep)[0] !== '..' && basename(root) === 'i4');

const entry = new URL(JSON.parse(readFileSync(0, 'utf8')));
assert.equal(entry.protocol, 'http:');
assert.equal(entry.hostname, '127.0.0.1');
const captureFolder = process.env.AIRK_HELP_CAPTURES;
const capturePage = process.env.AIRK_HELP_CAPTURE_PAGE;
const home = '/admin/help';
const report = '/admin/help/report-a-problem';
const community = '/admin/help/join-the-community';
const browser = await browserHarness();
const user = person(browser);

async function capture(name) {
  if (!captureFolder || (capturePage && capturePage !== name)) return;
  const { data } = await browser.call('Page.captureScreenshot', { format: 'png' });
  await writeFile(join(captureFolder, name + '.png'), Buffer.from(data, 'base64'), { flag: 'wx' });
}

async function seePage(path, title) {
  await user.see(`location.origin === ${JSON.stringify(entry.origin)} && location.pathname === ${JSON.stringify(path)}
    && location.search === "" && document.querySelector('.help-main article h2')?.textContent === ${JSON.stringify(title)}`);
}

const internalLink = path => `document.querySelector('.help-main a[href="${path}"]')`;
const externalLinks = () => browser.evaluate(`[...document.querySelectorAll('.help-main article a[href^="https:"]')]
  .map(link => [link.getAttribute('href'), link.target, link.rel])`);

try {
  await browser.call('Emulation.setDeviceMetricsOverride', { width: 1260, height: 900, deviceScaleFactor: 1, mobile: false });
  await browser.call('Page.navigate', { url: entry.href });
  await user.see(`location.origin === ${JSON.stringify(entry.origin)} && location.pathname === "${home}"
    && location.search === "" && ${internalLink(report)} && ${internalLink(community)}`);
  await capture('help-home');

  await user.press(internalLink(report));
  await seePage(report, 'Report a problem');
  assert.deepEqual(await externalLinks(), [
    ['https://github.com/iokaio/airk-feedback/issues/new', '_blank', 'noopener noreferrer'],
  ]);
  assert.match(await browser.evaluate("document.querySelector('.help-main article').innerText"), /The issue is public/);
  await capture('report-a-problem');

  await user.press(internalLink(community));
  await seePage(community, 'Join the community');
  assert.deepEqual(await externalLinks(), [
    ['https://discord.gg/hZXq6HgdYx', '_blank', 'noopener noreferrer'],
  ]);
  await capture('join-the-community');
  await user.press(internalLink(report));
  await seePage(report, 'Report a problem');

  await user.press(`document.querySelector('.help-nav a[href="${home}"]')`);
  await user.press(internalLink(community));
  await seePage(community, 'Join the community');
  console.log('Private Chromium checked Help home, both guides and their external link attributes.');
} finally {
  await browser.close();
}
