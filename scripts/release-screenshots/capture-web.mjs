// SPDX-License-Identifier: Apache-2.0
// Capture Admin and the browser Workbench for the fixture project through private Edge over CDP.
import { readFile } from 'node:fs/promises';
import { join } from 'node:path';
import { openPrivateEdge, privateContext } from '../integrated-suite/browser-edge.mjs';
import { mintBrowserEntry, navigateEntry } from '../integrated-suite/browser-signin.mjs';
import { command, visit } from '../integrated-suite/browser-common.mjs';
import { searchWorkbench } from '../integrated-suite/browser-workbench.mjs';

const input = JSON.parse(await readFile(process.argv[2], 'utf8'));
const forbidden = JSON.parse(await readFile(input.forbidden, 'utf8'));

async function guard(page, surface) {
  const text = (await page.evaluate(() => document.body.innerText)).toLowerCase();
  if (forbidden.some(value => text.includes(value.toLowerCase()))) {
    throw Error(surface + ' shows another catalog entry or a private path; it was not captured');
  }
}

async function shoot(page, surface, name) {
  await page.evaluate(() => document.fonts?.ready);
  await guard(page, surface);
  await page.screenshot({ path: join(input.staging, name), type: 'png' });
}

const bookmark = await command(input.airk, ['admin', 'url', '--page', 'overview', '--output', 'json'], input.fixtureRoot);
if (bookmark.code !== 0) throw Error('Installed AIRK did not report its Admin address');
const origin = new URL(JSON.parse(bookmark.stdout).url).origin;
if (!/^http:\/\/127\.0\.0\.1:[1-9][0-9]*$/.test(origin)) throw Error('Admin is not on IPv4 loopback');

const edge = await openPrivateEdge({ profile: input.profile });
let ticket;
try {
  const context = await privateContext(edge.browser, origin, { denyTurn: true });
  const page = await context.newPage();
  ticket = await mintBrowserEntry({ signInAirk: input.signInAirk, origin, cwd: input.fixtureRoot }, 'admin');
  await navigateEntry(page, ticket.entry, origin);

  await visit(page, origin, '/admin/spaces/' + input.project + '/manage/overview');
  await page.getByText(/payout-demo-/).first().waitFor({ state: 'visible' });
  await shoot(page, 'Admin', 'airk-admin-web.png');

  await visit(page, origin, '/admin/spaces/' + input.project + '/workbench/search');
  const c = { page, record: async () => null, capture: async () => {} };
  await searchWorkbench(c, { id: 'fixture', query: input.query }, { member: input.index, compare: false });
  await page.getByText('payout_export.py').first().waitFor({ state: 'visible' });
  await shoot(page, 'Workbench web', 'airk-workbench-web.png');
  await context.close();
} finally {
  await ticket?.close();
  await edge.close();
}
