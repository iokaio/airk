// SPDX-License-Identifier: Apache-2.0
// Capture the installed browser Workbench for the fixture project through private Edge over CDP.
import { readFile, writeFile } from 'node:fs/promises';
import { dirname, join } from 'node:path';
import { openPrivateEdge, privateContext } from '../integrated-suite/browser-edge.mjs';
import { mintBrowserEntry, navigateEntry, withoutEntry } from '../integrated-suite/browser-signin.mjs';
import { browserStep, command, HarnessFailure } from '../integrated-suite/browser-common.mjs';
import { searchWorkbench } from '../integrated-suite/browser-workbench.mjs';
import visibleText from './visibleText.cjs';

async function shoot(page, input, surface, name) {
  await browserStep(surface + ' fonts', () => page.evaluate(() => document.fonts.ready));
  const text = await browserStep(surface + ' privacy guard', () => page.evaluate(visibleText.captureText));
  visibleText.assertPublicText(text, input.forbidden, surface);
  await browserStep(surface + ' screenshot', () => page.screenshot({path:join(input.staging,name),type:'png'}));
}

async function retainFailure(page, directory) {
  let snapshot;
  try {
    snapshot = await browserStep('Read the failed web capture page', () => page.evaluate(() => ({
      text: document.body?.innerText ?? '',
      dom: document.documentElement.outerHTML,
    })), 5_000);
  } catch (cause) {
    const unavailable = 'Page observation unavailable. ' + withoutEntry(cause.message);
    snapshot = {text:unavailable,dom:unavailable};
  }
  await browserStep('Retain private web failure evidence', () => Promise.all([
    writeFile(join(directory,'web-failure.txt'),withoutEntry(snapshot.text),{flag:'wx'}),
    writeFile(join(directory,'web-failure.html'),withoutEntry(snapshot.dom),{flag:'wx'}),
  ]));
}

async function openProjectPage(page, path) {
  const reply = await browserStep('Open ' + path.pathname, () => page.goto(path.href,{waitUntil:'domcontentloaded'}));
  if (!reply?.ok() || page.url() !== path.href) {
    throw new HarnessFailure('Could not open the expected fixture route ' + path.pathname + ' (HTTP ' + (reply?.status() ?? 'unknown') + ')');
  }
}

export async function captureWebScreenshots(page, input, signIn) {
  const {origin, project, projectName, index, query, staging} = input;
  try {
    if (!/^prj_[a-f0-9]{32}$/.test(project) || !/^payout-demo-[a-f0-9]{6}$/.test(projectName)) {
      throw new HarnessFailure('Web captures require the exact disposable fixture project');
    }
    const base = '/admin/spaces/' + project;
    await browserStep('Set browser light appearance', () => page.emulateMedia({colorScheme:'light'}));
    await browserStep('Sign in to the private Admin page', signIn, 25_000);
    await openProjectPage(page, new URL(base + '/manage/overview',origin));
    const folders = page.getByRole('region',{name:'Folders in this project',exact:true})
      .filter({has:page.getByRole('heading',{name:projectName,exact:true,level:2})});
    await browserStep('Wait for the fixture project folders', () => folders.waitFor({state:'visible'}));

    await openProjectPage(page, new URL(base + '/manage/records',origin));
    const records = page.getByRole('region',{name:'Browse project records',exact:true});
    await browserStep('Show the installed project Records page', () => records.waitFor({state:'visible'}));
    await browserStep('Scroll to the fixture records', () => records.evaluate(el => el.scrollIntoView({block:'start'})));
    await shoot(page,input,'Admin project Records','airk-admin-web.png');

    await openProjectPage(page, new URL(base + '/workbench/search',origin));
    const c = {page,record:async () => null,capture:async () => {}};
    await browserStep('Search the fixture in Workbench', () => searchWorkbench(c,
      {id:'fixture',query},{member:index,compare:false}),30_000);
    await browserStep('Wait for the fixture payout source', () => page.getByText('payout_export.py').first().waitFor({state:'visible'}));
    await browserStep('Collapse the fixture project tree', () => page.locator('.wk-project-tree details[open]')
      .evaluateAll(branches => { for (const branch of branches) branch.open = false; }));
    await shoot(page,input,'Workbench web','airk-workbench-web.png');
  } catch (cause) {
    try { await retainFailure(page,dirname(staging)); }
    catch (error) { console.error('Could not retain private web failure evidence. ' + withoutEntry(error.message)); }
    throw cause;
  }
}

async function main() {
  const input = JSON.parse(await readFile(process.argv[2],'utf8'));
  const forbidden = JSON.parse(await readFile(input.forbidden,'utf8'));
  const bookmark = await command(input.airk,['admin','url','--page','overview','--output','json'],input.fixtureRoot);
  if (bookmark.code !== 0) throw new HarnessFailure('Installed AIRK did not report its Admin address');
  const origin = new URL(JSON.parse(bookmark.stdout).url).origin;
  if (!/^http:\/\/127\.0\.0\.1:[1-9][0-9]*$/.test(origin)) throw new HarnessFailure('Admin is not on IPv4 loopback');

  const edge = await openPrivateEdge({profile:input.profile, edge:input.edge});
  let context, ticket;
  try {
    context = await browserStep('Open the private Edge context', () => privateContext(edge.browser,origin,{denyTurn:true}));
    const page = await browserStep('Open the private Edge page', () => context.newPage());
    await captureWebScreenshots(page,{...input,origin,forbidden},async () => {
      ticket = await mintBrowserEntry({signInAirk:input.signInAirk,origin,cwd:input.fixtureRoot},'admin');
      await navigateEntry(page,ticket.entry,origin);
    });
  } finally {
    try {
      try {
        if (context) await browserStep('Close the private Edge context', () => context.close(),12_000);
      } finally {
        if (ticket) await browserStep('Close the browser entry process', () => ticket.close());
      }
    } finally {
      await edge.close();
    }
  }
}

if (import.meta.main) await main();
