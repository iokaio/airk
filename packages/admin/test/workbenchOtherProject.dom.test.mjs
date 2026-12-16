// SPDX-License-Identifier: Apache-2.0
// UT-021 and UT-031: someone changes a project in Management while this Workbench is open. A change to another
// project must not stop the person. A change to this one names what changed, and nothing is sent or saved twice.
import assert from 'node:assert/strict';
import test from 'node:test';
import { captureScene } from '../../../scripts/ui-review/capture-fixture.mjs';
import { browserSkip } from '../../ui/test/browserHarness.mjs';
import { exporterText, indexes } from '../../ui/test/fixtures/workbenchSearch.mjs';
import { MAIN_BUTTON, MAIN_HEADING, MENU_ENTRY, MESSAGE_BOX, NAME_OF, PANE_BUTTON, PANE_SAYS, SEARCH_BOX } from './workbenchFixture.mjs';
import { addPassages, livingCatalog, turnService, withTurns } from './workbenchTurnFixture.mjs';

const options = { skip: browserSkip, timeout: 120_000 };
const message = 'Which row writes the date?';
const MAIN_SAYS = text => `document.querySelector('main').innerText.replace(/\\s+/g, ' ').includes(${JSON.stringify(text)})`;
const ROWS = `([...document.querySelectorAll('main ul[aria-label="Search results"] > li')].filter(node => node.checkVisibility()))`;
const COUNT = number => `/\\b${number}$/.test(${MENU_ENTRY('Context')}?.innerText.trim() ?? '')`;
const EDITED = 'a project was renamed or added elsewhere';
const CHANGED = 'The folders of this project changed.';
/** Nothing on the page speaks of a change, of a worker or of a code. */
const QUIET = `!/changed|worker|unavailable|_[a-z]+_/i.test([...document.querySelectorAll('main [role=alert], main [role=status], main .wk-notice, #project-chat [role=alert]')]
  .filter(node => node.checkVisibility()).map(node => node.innerText).join(' '))`;

for (const refuseRead of ['scoped_read_unavailable', 'catalog_revision_changed']) {
  test(`after a change to another project, search, open and add go on by themselves (${refuseRead})`, options, async () => {
    const catalog = livingCatalog(turnService(), { refuseRead });
    await withTurns(catalog.service, async ({ browser, user }) => {
      await user.type(MESSAGE_BOX, message);
      await addPassages(user, ['Exporter']);
      const before = await browser.evaluate(`${ROWS}.length`);

      catalog.otherProjectChanges(); // EDITED
      await user.press(`${ROWS}.find(node => node.innerText.includes('Importer')).querySelector('.wk-result-add')`);
      await user.see(COUNT(2));
      assert.equal(await browser.evaluate(`${ROWS}.length`), before, 'the results stay on view');
      assert.equal(await browser.evaluate(QUIET), true, EDITED);
      assert.equal(catalog.state.describes, 2, 'one more read of the project');

      catalog.otherProjectChanges();
      await user.type(SEARCH_BOX, ' payout');
      await user.key('Enter');
      await user.see(`${ROWS}.length >= 2 && !${MAIN_SAYS('Searching')}`);
      assert.equal(await browser.evaluate(QUIET), true);
      assert.equal(await browser.evaluate(COUNT(2)), true, 'the Context stays');
      assert.equal(await browser.evaluate(`${MESSAGE_BOX}.value`), message);
      assert.equal(await browser.evaluate(`${SEARCH_BOX}.value.includes('payout')`), true);
    });
  });
}

test('several requests that another project stopped share one read of the project', options, async () => {
  const catalog = livingCatalog();
  await withTurns(catalog.service, async ({ browser, user }) => {
    await addPassages(user, []);
    catalog.otherProjectChanges();
    catalog.state.hold = Promise.withResolvers();
    await user.press(`${ROWS}[0].querySelector('.wk-result-add')`);
    await user.press(`${ROWS}[1].querySelector('.wk-result-add')`);
    await user.see(`${ROWS}.length >= 2`);
    while (catalog.state.refused.length < 2) await new Promise(resolve => setTimeout(resolve, 20));
    catalog.state.hold.resolve();
    await user.see(COUNT(2));
    assert.equal(catalog.state.describes, 2);
    assert.equal(await browser.evaluate(QUIET), true);
  });
});

test('a preview goes on after a change to another project, and a refused Send asks the person again', options, async () => {
  const catalog = livingCatalog();
  await withTurns(catalog.service, async ({ browser, user }) => {
    await addPassages(user, ['Exporter']);
    await user.type(MESSAGE_BOX, message);
    catalog.otherProjectChanges();
    await user.press(PANE_BUTTON('Preview outgoing turn'));
    await user.see(`${MAIN_SAYS('Included evidence')} && ${PANE_BUTTON('Send')}?.disabled === false`);
    assert.equal(await browser.evaluate(QUIET), true);

    catalog.otherProjectChanges();
    await user.press(PANE_BUTTON('Send'));
    await user.see(PANE_SAYS('Nothing was sent. The list of projects in AIRK changed after the preview, and the folders of this project are the same. Check the new preview, then press Send.'));
    await user.see(`${MAIN_SAYS('Included evidence')} && ${PANE_BUTTON('Send')}?.disabled === false`);
    await captureScene(browser, 'browser-send-refused-other-project');
    assert.equal(catalog.sent('workbench.admission.claim').length, 0, 'the refused Send was not repeated');
    assert.equal(catalog.sent('workbench.prepare_turn').length, 2);
    await user.press(PANE_BUTTON('Send'));
    await user.see(PANE_SAYS('Responding'));
    assert.equal(catalog.sent('workbench.admission.claim').length, 1);

    // The turn keeps its activity after one more change.
    catalog.otherProjectChanges();
    await user.see(`!${PANE_SAYS('different scope')} && !${PANE_SAYS('Nothing was sent')}`);
  });
});

test('a change to this project names what was added and removed, and keeps the message and the search words', options, async () => {
  const catalog = livingCatalog();
  await withTurns(catalog.service, async ({ browser, user }) => {
    await addPassages(user, ['Exporter', 'Importer']);
    await user.type(MESSAGE_BOX, message);
    Object.assign(catalog.state, { revision: 8, folders: indexes.slice(1, 3) });
    const searches = catalog.sent('airk_read_file').length;
    await user.press(`${ROWS}[0].querySelector('.wk-result-name, button')`);
    await user.see(MAIN_SAYS(`${CHANGED} Added: Payments. Removed: Exporter. Your message was kept; 1 context item from the old folders was removed. Search again.`));
    await captureScene(browser, 'browser-project-changed');
    assert.equal(catalog.sent('airk_read_file').length, searches, 'the refused read was not repeated in the new folders');
    assert.equal(await browser.evaluate(COUNT(1)), true);
    assert.equal(await browser.evaluate(`${MESSAGE_BOX}.value`), message);
    assert.equal(await browser.evaluate(`${SEARCH_BOX}.value.length > 0`), true);
    await user.choose(`[...document.querySelectorAll('main select')].find(node => ${NAME_OF}(node) === 'Scope')`, indexes[1].id);
    await user.press(SEARCH_BOX);
    await user.key('Enter');
    await user.see(`${ROWS}.length === 1 && ${ROWS}[0].innerText.includes('Importer')`);
  });
});

test('a smaller included folder is a change of this project, also when its folders are the same', options, async () => {
  const catalog = livingCatalog();
  await withTurns(catalog.service, async ({ browser, user }) => {
    await addPassages(user, ['Exporter', 'Importer']);
    Object.assign(catalog.state, { revision: 8, scope: { [indexes[0].id]: 'docs' } });
    await user.press(`${ROWS}[0].querySelector('.wk-result-name, button')`);
    await user.see(MAIN_SAYS(`${CHANGED} Changed: Exporter. 1 context item was removed because the project no longer includes its file. Search again.`));
    assert.equal(await browser.evaluate(COUNT(1)), true);
  });
});

test('a preview on view closes when the folders of its project change, and nothing is sent', options, async () => {
  const catalog = livingCatalog();
  await withTurns(catalog.service, async ({ browser, user }) => {
    await addPassages(user, ['Exporter', 'Importer']);
    await user.type(MESSAGE_BOX, message);
    await user.press(PANE_BUTTON('Preview outgoing turn'));
    await user.see(`${MAIN_SAYS('Included evidence')} && ${PANE_BUTTON('Send')}?.disabled === false`);
    Object.assign(catalog.state, { revision: 8, folders: indexes.slice(1, 2) });
    await user.press(PANE_BUTTON('Send'));
    await user.see(MAIN_SAYS(`${CHANGED} Removed: Exporter. Your message was kept; 1 context item from the old folders was removed.`));
    await user.see(PANE_SAYS('The folders of this project changed. Preview again before you send.'));
    assert.equal(await browser.evaluate(MAIN_SAYS('Included evidence')), false);
    assert.equal(catalog.sent('workbench.admission.claim').length, 0);
    assert.equal(catalog.sent('workbench.prepare_turn').length, 1, 'the page does not prepare a message for other folders by itself');
  });
});

test('a project whose folders cannot be confirmed says so, and Check again continues', options, async () => {
  const catalog = livingCatalog();
  await withTurns(catalog.service, async ({ browser, user }) => {
    await addPassages(user, ['Exporter']);
    catalog.otherProjectChanges();
    catalog.state.deaf = true;
    const add = `${ROWS}.find(node => node.innerText.includes('Importer')).querySelector('.wk-result-add')`;
    await user.press(add);
    await user.see(`${MAIN_SAYS('AIRK could not confirm the folders of this project.')} && ${MAIN_BUTTON('Check again')}`);
    await captureScene(browser, 'browser-project-unconfirmed');
    assert.equal(await browser.evaluate(`${ROWS}.length >= 2`), true, 'the results stay');
    catalog.state.deaf = false;
    await user.press(MAIN_BUTTON('Check again'));
    await user.see(`!${MAIN_BUTTON('Check again')}`);
    await user.press(add);
    await user.see(COUNT(2));
  });
});

test('a project that is gone offers the list of projects', options, async () => {
  const catalog = livingCatalog();
  await withTurns(catalog.service, async ({ user }) => {
    await addPassages(user, ['Exporter']);
    Object.assign(catalog.state, { revision: 8, gone: true });
    await user.press(`${ROWS}[1].querySelector('.wk-result-add')`);
    await user.see(`${MAIN_HEADING} === 'Project not found' && ${MAIN_SAYS('Choose a project')}`);
  });
});

test('a refusal with another cause is not repeated, and says what to do', options, async () => {
  const catalog = livingCatalog(), { exchange } = catalog.service;
  let reads = 0;
  catalog.service.exchange = request => request.operation === 'search.call' && request.body.method.tools_call.tool === 'airk_search' && ++reads
    ? { status: 409, envelope: { ok: false, error: { class: 'refused', code: 'scoped_read_unavailable', retryable: false } } } : exchange(request);
  await withTurns(catalog.service, async ({ user }) => {
    await user.type(SEARCH_BOX, 'payout date');
    await user.key('Enter');
    await user.see(MAIN_SAYS('AIRK refused this request, and the folders of this project did not change. Try again. If AIRK refuses it again, check the indexes of this project in Management.'));
    assert.equal(reads, 1);
  });
});

test('a new project name is shown, and is no change of its folders', options, async () => {
  const catalog = livingCatalog();
  await withTurns(catalog.service, async ({ browser, user }) => {
    await addPassages(user, ['Exporter']);
    Object.assign(catalog.state, { revision: 8, name: 'Payout service' });
    await user.press(`${ROWS}.find(node => node.innerText.includes('Importer')).querySelector('.wk-result-add')`);
    await user.see(COUNT(2));
    await user.see(`document.querySelector('aside[aria-label="Workbench menu"]').innerText.includes('Payout service')`);
    assert.equal(await browser.evaluate(MAIN_SAYS(CHANGED)), false);
    assert.equal(await browser.evaluate(`document.querySelector('main').textContent.includes(${JSON.stringify(exporterText.slice(0, 20))})`), true);
  });
});

test('a Decision save that another project stopped is not sent again by the page, and the form keeps everything', options, async () => {
  const saves = [], own = turnService();
  const { state, service, otherProjectChanges } = livingCatalog({ ...own, exchange: async request => {
    if (request.operation !== 'workbench.record.disposition') return own.exchange(request);
    saves.push(request.body);
    return { envelope: { result: { status: 'saved', id: request.body.id, evidence: [], evidence_omitted: false } } };
  } });
  const field = name => `document.querySelector('[data-decision-field="${name}"]')`;
  await withTurns(service, async ({ browser, user }) => {
    await user.press(MENU_ENTRY('Records'));
    await user.press(MAIN_BUTTON('New decision'));
    await user.choose(field('index'), indexes[1].id);
    await user.type(field('author'), 'Maya');
    await user.type(field('note'), 'Check retry limits.');
    otherProjectChanges();
    await user.press(MAIN_BUTTON('Save recommendation'));
    await user.see(MAIN_SAYS('Nothing was saved, because the list of projects in AIRK changed. The folders of this project are the same. Try again.'));
    assert.equal(saves.length, 0);
    assert.equal(state.refused.filter(row => row.operation === 'workbench.record.disposition').length, 1, 'the page sent the save once');
    assert.equal(await browser.evaluate(`${field('note')}.value`), 'Check retry limits.');
    await user.press(MAIN_BUTTON('Save recommendation'));
    await user.see(MAIN_SAYS('Decision saved.'));
    assert.equal(saves.length, 1);
    assert.equal(saves[0].selection.expected_catalog_revision, state.revision);
  });
});
