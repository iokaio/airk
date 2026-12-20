// SPDX-License-Identifier: Apache-2.0
// Uses the Evidence and Context pages of the browser Workbench as a person does, against the private I4
// service. Each result is read back by another route: the request that reached the service, its reply, or
// the message that the service prepared. No agent CLI starts.
import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { promisify } from 'node:util';
import { person } from '../../packages/admin/test/person.mjs';
import { CARD, CARD_BUTTON } from '../../packages/admin/test/workbenchFileFixture.mjs';
import { MAIN_BUTTON, MAIN_HEADING, MENU_ENTRY, MESSAGE_BOX, NAME_OF, PANE_BUTTON, PANE_MENU, SEARCH_BOX } from '../../packages/admin/test/workbenchFixture.mjs';

const run = promisify(execFile);
const q = JSON.stringify;
const SHOWN = selector => `[...document.querySelectorAll(${q(selector)})].filter(node => node.checkVisibility())`;
const MAIN_TEXT = `document.querySelector('main').innerText.replace(/\\s+/g, ' ')`;
const SAYS = text => `${MAIN_TEXT}.includes(${q(text)})`;
const FIELD = name => `(${SHOWN('main input, main select, main textarea')}.find(node => ${NAME_OF}(node) === ${q(name)}))`;
const COUNT = number => `(${MENU_ENTRY('Context')} && (${MENU_ENTRY('Context')}.querySelector('.wk-count')?.textContent ?? '0') === '${number}')`;
/** One result of Evidence, or one item of Context, by a part of its text. */
const ENTRY = text => `(${SHOWN('main article.wk-evidence-row, main section.wk-context-entry')}.find(node => node.innerText.includes(${q(text)})))`;
const IN_ENTRY = (text, name) => `([...(${ENTRY(text)}?.querySelectorAll('button') ?? [])].find(node => node.checkVisibility() && ${NAME_OF}(node) === ${q(name)}))`;
const FILTER = name => `(${SHOWN('main [aria-label="Context filter"] button')}.find(node => node.textContent === ${q(name)}))`;
const ROW = path => `(${SHOWN('main ul[aria-label="Search results"] > li')}.find(node => node.querySelector('.wb-locator')?.textContent.includes(${q(path)})))`;
const ADD = path => `${ROW(path)}?.querySelector('[data-help-action=add-to-context]')`;
const SIDE = name => `(${SHOWN('aside[aria-label="Workbench menu"] button, aside[aria-label="Workbench menu"] summary')}.find(node => ${NAME_OF}(node) === ${q(name)}
  || [...node.children].some(part => part.textContent.trim() === ${q(name)})))`;

/** The definitions of the fixture that other checks collect as well. */
const passages = [{ query: 'wb_probe', path: 'api/probe.rs' }, { query: 'wb_trace_entry', path: 'api/trace.rs' }];
const bodyOf = reply => reply.members[0].result.structuredContent ?? reply.members[0].result;
const tool = name => row => row.operation === 'search.call' && row.payload.includes(`"${name}"`);

export async function verifyEvidenceAndContext(modes, ctx) {
  const { browser, entry, project, client, control, folder, check, compareRead, requests, publicCase, startOwner } = ctx;
  const user = person(browser);
  const network = values => browser.call('Network.emulateNetworkConditions', { offline: false, latency: 0, downloadThroughput: -1, uploadThroughput: -1, ...values });
  const open = async () => {
    await browser.call('Page.navigate', { url: entry.origin + '/admin/spaces/' + project + '/workbench/search' });
    await user.see(SEARCH_BOX);
  };
  const go = async page => { await user.press(MENU_ENTRY(page)); await user.see(`${MAIN_HEADING} === ${q(page)}`); };
  const searchFor = async text => {
    await user.type(SEARCH_BOX, text);
    await user.key('Enter');
    await user.see(`${SHOWN('main ul[aria-label="Search results"] > li')}.length > 0 && !document.querySelector('[data-help-action=search]:disabled')`);
  };
  const callsOf = (name, after) => requests.slice(after).filter(tool(name)).map(row => JSON.parse(row.payload).method.tools_call.arguments);
  const chooseFolder = async name => user.choose(FIELD('Folder'), await user.see(`[...(${FIELD('Folder')}?.options ?? [])].find(option => option.text === ${q(name)})?.value`));

  if (modes.has('evidence')) {
    await check('Evidence: find, inspect, open, add and pin', async () => {
      await open();
      await go('Evidence');
      assert.equal(await browser.evaluate(`${MAIN_BUTTON('Find passages')}.disabled`), true);
      const after = requests.length;
      await user.type(FIELD('Search query'), 'wb_probe');
      await user.press(MAIN_BUTTON('Find passages'));
      const found = await compareRead('Find passages asks for the typed words', row => tool('airk_search')(row) && row.payload.includes('"query":"wb_probe"'), 'api/probe.rs', after);
      await user.see(ENTRY('api/probe.rs'));
      publicCase('Coverage of the same read on the page', { page: await browser.evaluate(`document.querySelector('main section[aria-label="Passages"] > p.muted').innerText`),
        folders: found.members.map(member => member.outcome), partial: found.partial, truncated: found.truncated });

      const read = requests.length;
      await user.press(IN_ENTRY('api/probe.rs', 'Inspect passage'));
      const inspected = await compareRead('Inspect passage reads the indexed lines', tool('airk_read_file'), 'wb_probe', read);
      await user.see(`${ENTRY('api/probe.rs')}.querySelector('.passage')`);
      publicCase('The passage on the page is the indexed text', {
        same: await browser.evaluate(`${ENTRY('api/probe.rs')}.querySelector('.passage pre').textContent.trim()`) === bodyOf(inspected).hits[0].text.trim() });

      await user.press(IN_ENTRY('api/probe.rs', 'Pin to brief'));
      await user.see(`${COUNT(1)} && ${IN_ENTRY('api/probe.rs', 'Unpin from brief')}`);
      await user.press(`${ENTRY('api/probe.rs')}.querySelector('.passage [data-help-action=open-evidence-file]')`);
      await user.see(`${CARD}?.querySelector('h2')?.textContent === 'api/probe.rs'`);
      await user.press(CARD_BUTTON('Back to Evidence'));
      await user.see(`${MAIN_HEADING} === 'Evidence' && ${IN_ENTRY('api/probe.rs', '✓ In context · Remove')}`);
      await go('Context');
      await user.see(`${ENTRY('api/probe.rs')}.innerText.includes('Pinned')`);
      publicCase('A passage that Evidence pinned is pinned in Context');
    });

    await check('Evidence: check a citation, a report and the other tasks', async () => {
      await go('Evidence');
      const after = requests.length;
      await user.press(IN_ENTRY('api/probe.rs', 'Check citation'));
      await user.press(`${SHOWN('main section[aria-label="Check citation"] button[type=submit]')}[0]`);
      const native = await compareRead('Check citation reads the file again', tool('airk_file_info'), 'api/probe.rs', after);
      await user.see(`${SHOWN('main section[aria-label="Checked citation"] [role=status], main section[aria-label="Checked citation"] [role=alert]')}.length > 0 && !${SAYS('Checking this citation')}`);
      const said = await browser.evaluate(`document.querySelector('main section[aria-label="Checked citation"]').innerText`);
      const states = bodyOf(native).source_verification?.sources?.map(row => row.state);
      assert.equal(said.includes('Citation verified against'), states?.includes('matched') === true, 'the page says what the service found: ' + states);
      publicCase('Outcome of the citation check', { states });
      await user.press(MAIN_BUTTON('Back to Evidence'));

      await user.press(`${SHOWN('main .wk-evidence-page > .row-actions button')}.find(node => node.textContent === 'Check citation')`);
      await user.choose(FIELD('Passage to check'), '');
      const report = 'Check api/probe.rs:2 and C:/outside/private.rs:8.';
      await user.type(FIELD('Report text'), report);
      await user.press(`${SHOWN('main section[aria-label="Check citation"] button[type=submit]')}[0]`);
      await user.see(`${SAYS('api/probe.rs:2')} && ${SAYS('Outside the selected folders')}`);
      publicCase('A report is checked citation by citation, and a path outside the folders is named as that');
      await user.press(MAIN_BUTTON('Back to Find evidence'));

      await chooseFolder('combined2');
      for (const [task, field, value, operation, sentinel] of [['airk_references', 'Identifier', 'wb_probe', 'airk_references', 'api/'],
        ['airk_outline', 'File path', 'api/probe.rs', 'airk_outline', 'wb_probe'], ['airk_file_info', 'File path', 'api/probe.rs', 'airk_file_info', 'api/probe.rs']]) {
        await user.choose(FIELD('Task'), task);
        const input = `${SHOWN('main form.wk-evidence-form input')}[0]`;
        publicCase('Field of ' + task, { label: await browser.evaluate(`${NAME_OF}(${input})`), expected: field });
        await user.type(input, value);
        const from = requests.length;
        await user.press(`${SHOWN('main section[aria-label="Find evidence"] button[type=submit]')}[0]`);
        await compareRead('Evidence task ' + task, tool(operation), sentinel, from);
        await user.see(`${SHOWN('main article.wk-evidence-row')}.length > 0 && ${SHOWN('main section[aria-label="Find evidence"] button[type=submit]')}[0].getAttribute('aria-busy') !== 'true'`);
      }
    });

    await check('Evidence: the next page, a failed read and Retry', async () => {
      await user.choose(FIELD('Task'), 'airk_symbols');
      const input = `${SHOWN('main form.wk-evidence-form input')}[0]`, submit = `${SHOWN('main section[aria-label="Find evidence"] button[type=submit]')}[0]`;
      await user.type(input, 'wb_page');
      const start = requests.length;
      await user.press(submit);
      await compareRead('The first page of many symbols', tool('airk_symbols'), 'workbench-sweep/', start);
      await user.see(MAIN_BUTTON('Continue results'));
      const ROWS = `${SHOWN('main article.wk-evidence-row')}.length`, count = await browser.evaluate(ROWS), next = requests.length;
      await user.press(MAIN_BUTTON('Continue results'));
      await compareRead('Continue results asks with the cursor', row => tool('airk_symbols')(row) && row.payload.includes('"cursor":"'), 'workbench-sweep/', next);
      const both = await user.see(`${ROWS} > ${count} && ${ROWS}`);
      await network({ offline: true });
      try {
        await user.type(input, 'wb_probe');
        await user.press(submit);
        await user.see(`${SAYS('The previous result is still shown.')} && ${MAIN_BUTTON('Retry')}`);
        assert.equal(await browser.evaluate(ROWS), both);
      } finally { await network(); }
      const again = requests.length;
      await user.press(MAIN_BUTTON('Retry'));
      await compareRead('Retry repeats the same read', row => tool('airk_symbols')(row) && row.payload.includes('"wb_probe"'), 'api/probe.rs', again);
      await user.see(`!${MAIN_BUTTON('Retry')} && ${ENTRY('api/probe.rs')}`);
      publicCase('Evidence keeps its rows, adds the next page and recovers without a reload', { first: count, both });
    });

    await check('Evidence: Impact of pasted changes, and the way back', async () => {
      await user.press(MAIN_BUTTON('Impact and agent facts'));
      await chooseFolder('combined2');
      await user.type(FIELD('Review pasted changes'), 'api/trace.rs');
      const after = requests.length;
      await user.press(MAIN_BUTTON('Read impact'));
      const impact = await compareRead('Read impact reviews the pasted path', tool('review_changes'), 'api/trace.rs', after);
      await user.see(SAYS('related file'));
      publicCase('Impact on the page', { said: await browser.evaluate(`${MAIN_TEXT}.match(/(No|\\d+) related files? (were |was )?found\\.?/)?.[0]`), files: impact.files?.length });
      await user.press(MAIN_BUTTON('Back to Evidence'));
      await user.see(`${ENTRY('api/probe.rs')} && ${FIELD('Task')}.value === 'airk_symbols'`);
      publicCase('Evidence is as it was before Impact');
    });
  }

  if (modes.has('context')) {
    const prepared = async action => {
      const after = requests.length;
      await user.press(PANE_BUTTON('Preview outgoing turn'));
      const { outcome } = await compareRead(action, row => row.operation === 'workbench.prepare_turn', undefined, after);
      const { draft } = JSON.parse(requests.slice(after).find(row => row.operation === 'workbench.prepare_turn').payload);
      if (outcome.status === 'ready') await user.see(`${MAIN_HEADING} === 'Review outgoing message'`);
      const text = outcome.attachment_utf8 ?? '';
      // The attachment has its own limit, so a passage is either in it or named as left out for its size.
      return { outcome, draft, text, excerpts: text ? JSON.parse(text).items.map(row => row.text) : [], left: (outcome.receipt?.omissions ?? []).filter(row => row.reason === 'budget').length };
    };
    const agentReady = async () => {
      await user.see(`${PANE_BUTTON('Preview outgoing turn')} || ${PANE_BUTTON('Check again')}`);
      if (await browser.evaluate(`Boolean(${PANE_BUTTON('Check again')})`)) { await startOwner(); await user.press(PANE_BUTTON('Check again')); }
      await user.see(`${PANE_MENU('Agent')}?.disabled === false && ${PANE_MENU('Agent')}.value`);
      await user.choose(PANE_MENU('Permission'), 'ask_before_editing');
    };

    await check('Context: a pin during a slow add makes one pinned item', async () => {
      await open();
      await searchFor(passages[0].query);
      const after = requests.length;
      await network({ latency: 2500 });
      try {
        await user.press(ADD(passages[0].path));
        await user.see(`${ROW(passages[0].path)}.innerText.includes('Adding')`);
        const pin = `[...${ROW(passages[0].path)}.querySelectorAll('button')].find(node => ${NAME_OF}(node) === 'Pin to brief')`;
        if (await browser.evaluate(`Boolean(${pin})`)) await user.press(pin);
        else publicCase('Search offers Pin only on an open passage');
        await user.see(COUNT(1));
      } finally { await network(); }
      const reads = callsOf('airk_read_file', after);
      assert.equal(reads.length, 1, 'one add reads its passage once');
      await searchFor(passages[1].query);
      await user.press(ADD(passages[1].path));
      await user.see(COUNT(2));
      await go('Context');
      await user.see(`${ENTRY(passages[0].path)} && ${ENTRY(passages[1].path)}`);
      publicCase('Two searches leave two items', { reads: reads.length });
    });

    await check('Context: every excerpt control changes what the service prepares', async () => {
      const [first, second] = passages.map(row => row.path);
      await agentReady();
      await user.type(MESSAGE_BOX, 'Check these passages.');
      const plain = await prepared('Preview carries both passages');
      assert.equal(plain.draft.evidence.length, 2);
      const originals = plain.draft.evidence.map(row => row.original_text);
      assert.ok(plain.excerpts.length > 0 && plain.excerpts.every(text => originals.includes(text)));
      assert.equal(plain.excerpts.length + plain.left, 2);
      await go('Context');

      await user.press(IN_ENTRY(first, 'Edit excerpt'));
      const area = `${SHOWN('main section.wk-context-entry textarea')}[0]`;
      await user.type(area, 'Never kept.');
      await user.press(MAIN_BUTTON('Cancel'));
      await user.press(IN_ENTRY(first, 'Edit excerpt'));
      await user.type(area, 'A shorter excerpt.');
      await user.press(MAIN_BUTTON('Save excerpt'));
      await user.see(SAYS('Excerpt saved in this draft.'));
      await user.press(IN_ENTRY(second, 'Pin'));
      await user.see(IN_ENTRY(second, 'Unpin'));
      const edited = await prepared('Preview carries the edited excerpt and the pin');
      assert.deepEqual(edited.draft.evidence.map(row => [row.edit, row.pinned]), [[{ replace: 'A shorter excerpt.' }, plain.draft.evidence[0].pinned], ['original', true]]);
      assert.ok(edited.excerpts.length + edited.left === 2 && !edited.text.includes('Never kept.'));
      assert.ok(edited.excerpts.includes('A shorter excerpt.'));

      await go('Context');
      await user.press(IN_ENTRY(first, 'Restore original excerpt'));
      await user.see(SAYS('Original excerpt restored.'));
      await user.press(IN_ENTRY(first, 'Trim excerpt'));
      await user.press(area);
      await user.key('Home', { modifiers: 2 });
      for (let at = 0; at < 6; at++) await user.key('ArrowRight', { modifiers: 8 });
      const kept = await browser.evaluate(`(node => node.value.slice(node.selectionStart, node.selectionEnd))(${area})`);
      assert.ok(kept.length > 0, 'the keyboard selected part of the excerpt');
      await user.press(MAIN_BUTTON('Keep selection'));
      await user.see(SAYS('Selection kept in this draft.'));
      const trimmed = await prepared('Preview carries the trimmed excerpt');
      const { trim } = trimmed.draft.evidence[0].edit;
      assert.equal(Buffer.from(originals[0]).subarray(trim.start, trim.end).toString(), kept);
      assert.ok(trimmed.excerpts.includes(kept));

      await go('Context');
      await user.press(IN_ENTRY(first, 'Remove item'));
      await user.see(`${COUNT(1)} && ${SAYS('removed.')} && ${ENTRY(second)}`);
      const one = await prepared('Preview leaves the removed item out');
      assert.deepEqual(one.draft.evidence.filter(row => !row.removed).length, 1);
      assert.ok(!one.excerpts.includes(kept));
      await go('Context');
      await user.press(FILTER('Removed'));
      await user.press(`${SHOWN('main ul[aria-label="Removed items"] button')}[0]`);
      await user.see(`${COUNT(2)} && ${SAYS('restored to context.')}`);
      publicCase('Trim, edit, restore, pin and remove reach the prepared message', { bytes: [plain, edited, trimmed, one].map(row => Buffer.byteLength(row.text)) });
    });

    await check('Context: Open file after another search, and Back', async () => {
      await go('Search');
      await searchFor('wb_page');
      await go('Context');
      const after = requests.length;
      await user.press(IN_ENTRY(passages[0].path, 'Open file'));
      await compareRead('Open file reads the file of the held item', tool('airk_read_file'), 'wb_probe', after);
      await user.see(`${CARD}?.querySelector('h2')?.textContent === ${q(passages[0].path)}`);
      await user.press(CARD_BUTTON('Back to Context'));
      await user.see(`${MAIN_HEADING} === 'Context' && ${ENTRY(passages[0].path)}`);
    });

    await check('Context: 128 active and 32 removed items', async () => {
      // Single lines of one long file: each is an item of its own.
      await user.press(SIDE('Browse files'));
      await user.press(SIDE('combined2'));
      await user.press(SIDE('workbench-sweep/lines.md'));
      const set = (name, value) => `(() => { const node = ${FIELD(name)}; Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(node, ${q(value)}); node.dispatchEvent(new Event('input', { bubbles: true })); return true; })()`;
      await user.see(CARD_BUTTON('+ Add lines to context'));
      const add = async (line, expected) => {
        await browser.evaluate(set('From line', String(line)));
        await browser.evaluate(set('To line', String(line)));
        await user.press(CARD_BUTTON('+ Add lines to context'));
        await user.see(expected, { patience: 20_000 });
      };
      for (let line = 1; line <= 32; line++) await add(line, COUNT(2 + line));
      await go('Context');
      for (let left = 33; left >= 2; left--) {
        await user.press(`${SHOWN('main section.wk-context-entry')}.at(-1).querySelector('[data-help-action=remove-or-restore-item]')`);
        await user.see(COUNT(left));
      }
      await user.see(SAYS('2 in context · 32 removed'));
      await user.press(SIDE('workbench-sweep/lines.md'));
      await user.see(CARD_BUTTON('+ Add lines to context'));
      for (let line = 33; line <= 158; line++) await add(line, COUNT(line - 30));
      const refused = await browser.evaluate(MAIN_TEXT);
      await add(159, `${MAIN_TEXT} !== ${q(refused)} && ${SAYS('128')}`);
      const said = await browser.evaluate(`${SHOWN('main [role=alert], main .refused, main .coverage')}.map(node => node.innerText).join(' | ')`);
      assert.equal(await browser.evaluate(COUNT(128)), true);
      await go('Context');
      await user.see(SAYS('128 in context · 32 removed'));
      const after = requests.length;
      await user.press(PANE_BUTTON('Preview outgoing turn'));
      const tooLarge = await user.see(`/This turn needs [\\d.]+ KB to prepare\\. The browser can send 64 KB at once\\./.exec(${MAIN_TEXT})?.[0]`);
      assert.equal(requests.slice(after).filter(row => row.operation === 'workbench.prepare_turn').length, 0, 'a request over the limit stays on the page');
      assert.equal(await browser.evaluate(COUNT(128)), true);
      const needs = Number(/needs ([\d.]+) KB/.exec(tooLarge)[1]), excess = Math.ceil(128 * (needs - 60) / needs);
      for (let left = 127; left >= 128 - excess; left--) {
        await user.press(`${SHOWN('main section.wk-context-entry')}.at(-1).querySelector('[data-help-action=remove-or-restore-item]')`);
        await user.see(COUNT(left));
      }
      const fits = await prepared('Preview after items were removed');
      assert.equal(fits.draft.evidence.length, 128 - excess);
      publicCase('The request limit comes before the 128 items', { tooLarge, sent: 128 - excess, bytes: Buffer.byteLength(JSON.stringify(fits.draft)) });
      await go('Context');
      await user.see(SAYS(`${128 - excess} in context · 32 removed`));
      await user.press(FILTER('Removed'));
      await user.press(MAIN_BUTTON('Forget removed items'));
      await user.press(MAIN_BUTTON('Forget removed items'));
      await user.see(SAYS(`${128 - excess} in context · 0 removed`));
      publicCase('The limit counts active items, and removed ones are kept apart', { said });
    });

    await check('Context: a message prepared for the old folders cannot be sent', async () => {
      const before = await prepared('Preview for the present folders');
      assert.equal(before.outcome.status, 'ready');
      const index = before.draft.evidence[0].origin.index_id;
      const cli = async (...args) => JSON.parse((await run(client, ['--service-runtime-dir', control, '--output', 'json', ...args],
        { cwd: folder, windowsHide: true, timeout: 30000, maxBuffer: 4194304 })).stdout);
      const { detail: { item: { value: set } } } = await cli('library', 'show', '--set', project);
      const rows = await cli('library', 'list', '--kind', 'memberships', '--all');
      const find = node => node && typeof node === 'object' ? Array.isArray(node.rules) && node.index_id ? [node] : Object.values(node).flatMap(find) : [];
      const members = find(rows), drafts = list => list.flatMap(member => member.rules.map(({ at, mode }) => ({ at, mode })));
      const own = members.filter(member => member.project_id === project), elsewhere = members.find(member => member.index_id !== index);
      assert.ok(elsewhere, 'The review needs a second indexed folder, because a project cannot be empty');
      const change = (revision, rules) => cli('library', 'change', '--operation',
        JSON.stringify({ operation: 'set_group_rules', id: project, expected_scope_revision: revision, rules }), '--yes', '--confirm', set.name);
      await change(set.scope_revision, drafts([elsewhere]));
      try {
        const after = requests.length;
        await user.press(PANE_BUTTON('Send'));
        const main = await user.see(`${SAYS('Your message was kept;')} && ${MAIN_TEXT}`, { patience: 30_000 });
        publicCase('Send after the project lost the folder', { requests: requests.slice(after).map(row => row.operation), main: main.slice(0, 900) });
        await go('Context');
        await user.see(`${COUNT(0)} && !${SAYS('api/probe.rs')}`);
        publicCase('The items of the folder left Context', { main: (await browser.evaluate(MAIN_TEXT)).slice(0, 700) });
      } finally {
        const now = (await cli('library', 'show', '--set', project)).detail.item.value;
        await change(now.scope_revision, drafts(own));
      }
    });
  }
}
