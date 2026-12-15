// SPDX-License-Identifier: Apache-2.0
// Check 9 (SCR-02): the review of an outgoing message takes the place of the search results. It shows
// what goes to the agent and what was left out, and nothing that was not reviewed can be sent.
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserSkip } from '../../ui/test/browserHarness.mjs';
import { CURRENT_ENTRIES, MAIN_BUTTON, MAIN_HEADING, MENU_ENTRY, MESSAGE_BOX, NAME_OF, PANE_BUTTON, PANE_CHECKBOX, PANE_MENU, PANE_SAYS, PANE_TEXT, SEARCH_BOX } from './workbenchFixture.mjs';
import { addPassages, attachmentOf, codex, digestOf, exporterText, owner, scopeIdentity, turnService, withTurns } from './workbenchTurnFixture.mjs';

const options = { skip: browserSkip, timeout: 120_000 };
const question = 'Which date does the payout writer use?';
const REVIEW = `[...document.querySelectorAll('main section[aria-label="Outgoing message"]')].find(node => node.checkVisibility())`;
const REVIEW_TEXT = `(${REVIEW}?.innerText.replace(/\\s+/g, ' ').trim() ?? '')`;
const REVIEW_SAYS = text => `${REVIEW_TEXT}.includes(${JSON.stringify(text)})`;
const REVIEW_BUTTON = name => `([...(${REVIEW}?.querySelectorAll('button') ?? [])].find(node => node.checkVisibility() && ${NAME_OF}(node) === ${JSON.stringify(name)}))`;
const RESULTS = `[...document.querySelectorAll('main ul[aria-label="Search results"]')].some(node => node.checkVisibility())`;
/** What the conversation says about the reviewed message, as [name, value] pairs. */
const SUMMARY = `[...document.querySelectorAll('[aria-label="Agent conversation"] dl.reviewed dt')].map(node => [node.innerText.trim(), node.nextElementSibling.innerText.trim()])`;
const summary = name => `(${SUMMARY}.find(row => row[0] === ${JSON.stringify(name)})?.[1])`;
const DETAILS = `[...(${REVIEW}?.querySelectorAll('details') ?? [])].find(node => node.querySelector('summary').textContent === 'Details')`;
const inPane = (selector, text) => `[...document.querySelectorAll('[aria-label="Agent conversation"] ${selector}')].find(node => node.checkVisibility() && node.innerText.trim().startsWith(${JSON.stringify(text)}))`;

test('Preview opens the review in place of the results, and Send sends exactly that message', options, async () => {
  const service = turnService();
  await withTurns(service, async ({ browser, user }) => {
    await addPassages(user);
    await user.type(MESSAGE_BOX, question);
    await user.key('Enter');
    await user.see(`${MESSAGE_BOX}.value === ${JSON.stringify(question + '\n')}`);
    assert.equal(service.of('workbench.prepare_turn').length, 0, 'Enter in the message adds a line');
    await user.type(MESSAGE_BOX, question);
    await user.press(PANE_BUTTON('Preview outgoing turn'));

    await user.see(`${MAIN_HEADING} === 'Review outgoing message'`);
    await user.see(REVIEW_SAYS(question));
    assert.deepEqual(await browser.evaluate(CURRENT_ENTRIES), ['Context']);
    assert.equal(await browser.evaluate(RESULTS), false, 'the review takes the place of the results');
    const attachment = attachmentOf(service.prepared().draft), bytes = Buffer.byteLength(attachment).toLocaleString('en-US');
    assert.ok(await browser.evaluate(REVIEW_SAYS(`Included evidence 1 excerpt · ${bytes} of 8,192 bytes`)), await browser.evaluate(REVIEW_TEXT));
    assert.ok(await browser.evaluate(REVIEW_SAYS('Exporter · src/csv.rs · lines 88–89')));
    assert.equal(await browser.evaluate(`${REVIEW}.querySelector('pre').textContent`), exporterText);
    assert.ok(await browser.evaluate(REVIEW_SAYS('Left out of this message Nothing was left out.')));

    // The receipt and the digest are in Details, closed until a person opens it.
    assert.equal(await browser.evaluate(`${DETAILS}.open`), false);
    await user.open(DETAILS);
    await user.see(`${DETAILS}.innerText.includes(${JSON.stringify(digestOf(attachment))})`);

    assert.deepEqual(await browser.evaluate(SUMMARY), [
      ['Agent', 'Codex · OpenAI'], ['Working folder', 'C:\\workbench-fixture\\exporter'], ['Permission', 'Edit automatically'],
      ['Can read', 'Exporter, Importer'], ['Billing', 'Unknown'], ['Earlier messages', 'None'], ['Instructions', 'Base instruction'],
      ['Sub-agents', 'Off. The terminal Workbench can allow them with /subagents on.'],
    ]);
    assert.ok(await browser.evaluate(PANE_SAYS('This client can write elsewhere.')));
    assert.ok(await browser.evaluate(PANE_SAYS('Send this reviewed message and its evidence.')));
    assert.equal(await browser.evaluate(`${PANE_TEXT}.includes('Outgoing preview')`), false, 'there is one review');
    assert.equal(service.of('workbench.admission.claim').length, 0);

    // Back to search shows the same results and the message, and what was reviewed can still be sent.
    await user.press(REVIEW_BUTTON('Back to search'));
    await user.see(`${RESULTS} && ${MAIN_HEADING} === 'Search'`);
    assert.equal(await browser.evaluate(`${MESSAGE_BOX}.value`), question);
    assert.equal(await browser.evaluate(`${PANE_BUTTON('Send')}.disabled`), false);
    await user.press(PANE_BUTTON('Preview outgoing turn'));
    await user.see(`${MAIN_HEADING} === 'Review outgoing message'`);
    const reviewed = service.state.click;
    await user.press(PANE_BUTTON('Send'));
    await user.see(PANE_SAYS('Codex · Responding'));
    assert.deepEqual(service.of('workbench.admission.claim'), [{ conversation_id: service.prepared().conversation_id, click_id: reviewed }]);
    await user.see(`${RESULTS} && ${MAIN_HEADING} === 'Search'`);
  });
});

test('an item that was taken out is named with Restore, and a changed draft must be previewed again', options, async () => {
  const service = turnService();
  await withTurns(service, async ({ browser, user }) => {
    await addPassages(user, ['Exporter', 'Importer']);
    const importer = `[...document.querySelectorAll('main ul[aria-label="Search results"] > li')].find(node => node.innerText.includes('Importer')).querySelector('.wk-result-add')`;
    await user.press(importer);
    await user.see(`${importer}.innerText.trim() === '+ Add to context'`);
    await user.type(MESSAGE_BOX, question);
    await user.press(PANE_BUTTON('Preview outgoing turn'));
    await user.see(REVIEW_SAYS('Left out of this message Importer · src/csv.rs · lines 88–89 You removed it'));
    assert.deepEqual(service.prepared().draft.evidence.map(row => row.removed), [false], 'only the items in context go to the service');
    assert.equal(await browser.evaluate(`${PANE_BUTTON('Send')}.disabled`), false);

    // Restoring it changes the draft. The review stays, says so, and Send is off.
    await user.press(REVIEW_BUTTON('Restore'));
    await user.see(REVIEW_SAYS('The draft changed after this preview.'));
    await user.see(PANE_SAYS('The draft changed. Preview it again before sending.'));
    assert.equal(await browser.evaluate(`${PANE_BUTTON('Send')}.disabled`), true);
    assert.equal(await browser.evaluate(`Boolean(${REVIEW_BUTTON('Restore')})`), false, 'an item that is back is not offered again');
    assert.equal(await browser.evaluate(`${MESSAGE_BOX}.value`), question);
    assert.ok(await browser.evaluate(`!!${PANE_CHECKBOX('Attach selected evidence (2 items)')}`));

    await user.press(PANE_BUTTON('Preview outgoing turn'));
    await user.see(REVIEW_SAYS('Included evidence 2 excerpts'));
    await user.see(REVIEW_SAYS('Nothing was left out.'));
    assert.equal(await browser.evaluate(REVIEW_SAYS('The draft changed after this preview.')), false);
    assert.deepEqual(service.prepared().draft.evidence.map(row => row.removed), [false, false]);
    await user.see(`${PANE_BUTTON('Send')}.disabled === false`);
    assert.equal(service.of('workbench.admission.claim').length, 0);
  });
});

test('the review shows the edited excerpt, the chosen instructions and a message without evidence', options, async () => {
  const service = turnService(), replacement = 'The writer uses submitted_at.';
  await withTurns(service, async ({ browser, user }) => {
    await addPassages(user);
    await user.type(MESSAGE_BOX, question);
    await user.press(PANE_BUTTON('Preview outgoing turn'));
    await user.see(REVIEW_SAYS(question));

    // Edit selection closes the review and opens the items of this message.
    await user.press(REVIEW_BUTTON('Edit selection'));
    await user.see(`${MAIN_HEADING} === 'Context'`);
    await user.press(MAIN_BUTTON('Edit excerpt'));
    await user.type('document.querySelector(\'main section[aria-label="Edit csv.rs"] textarea\')', replacement);
    await user.press(MAIN_BUTTON('Save excerpt'));
    await user.see(PANE_SAYS('The draft changed. Preview it again before sending.'));
    await user.press(PANE_BUTTON('Preview outgoing turn'));
    await user.see(`${REVIEW}?.querySelector('pre').textContent === ${JSON.stringify(replacement)}`);
    assert.deepEqual(service.prepared().draft.evidence[0].edit, { replace: replacement });
    assert.equal(service.prepared().draft.evidence[0].original_text, exporterText);

    await user.press(REVIEW_BUTTON('Back to search'));
    await user.open(inPane('details', 'Instructions and saved permission'));
    await user.check(PANE_CHECKBOX('Include base instruction'), false);
    await user.choose(inPane('label', 'Activity skill') + '.querySelector("select")', 'Search');
    await user.check(PANE_CHECKBOX('Attach selected evidence (1 item)'), false);
    await user.press(PANE_BUTTON('Preview outgoing turn'));
    await user.see(`${summary('Instructions')} === 'Search'`);
    await user.see(REVIEW_SAYS('No evidence goes with this message.'));
    const { draft } = service.prepared();
    assert.equal(draft.context_enabled, false);
    assert.deepEqual(draft.evidence, []);
    assert.ok(draft.skill.text.includes('Check coverage before interpreting a hit.'));
    assert.equal(draft.skill.text.includes('Act only on the instruction the person sends.'), false);
    // The words that go to the agent can be read before sending.
    await user.open(DETAILS);
    await user.see(`${DETAILS}.innerText.includes('Check coverage before interpreting a hit.')`);
  });
});

test('a preview that is refused or cannot be verified gives its reason, keeps the results and cannot be sent', options, async () => {
  let damage = 'pins';
  const service = turnService({ alter: (reply, body) => damage === 'pins'
    ? { ...reply, click_id: null, outcome: { status: 'blocked', reason: 'oversized_pins', required_bytes: 9000, attachment_budget_bytes: 8192,
      pin_ids: [body.draft.evidence[0].id], omissions: [] } }
    : damage === 'digest' ? { ...reply, outcome: { ...reply.outcome, receipt: { ...reply.outcome.receipt, packet_sha256: 'ab'.repeat(32) } } } : reply });
  await withTurns(service, async ({ browser, user }) => {
    await addPassages(user);
    await user.type(MESSAGE_BOX, question);
    for (const [problem, text] of [
      ['pins', 'Pinned items need 9,000 bytes and the limit is 8,192. Trim or unpin an item, then preview again.'],
      ['digest', 'The service returned a different or invalid composer observation.'],
    ]) {
      damage = problem;
      await user.press(PANE_BUTTON('Preview outgoing turn'));
      await user.see(`[...document.querySelectorAll('[aria-label="Agent conversation"] [role="alert"]')].some(node => node.innerText.includes(${JSON.stringify(text)}))`);
      // Pinned evidence that is too large opens the list where it can be made to fit.
      if (problem === 'pins') {
        await user.see(`${MAIN_HEADING} === 'Context' && !${REVIEW}`);
        await user.press(MENU_ENTRY('Search'));
      }
      await user.see(`${RESULTS} && ${MAIN_HEADING} === 'Search' && !${REVIEW}`);
      assert.equal(await browser.evaluate(`${PANE_BUTTON('Send')}.disabled`), true, problem);
      assert.equal(await browser.evaluate(`${MESSAGE_BOX}.value`), question);
    }
    damage = '';
    await user.press(PANE_BUTTON('Preview outgoing turn'));
    await user.see(`${MAIN_HEADING} === 'Review outgoing message' && ${PANE_BUTTON('Send')}.disabled === false`);
    assert.equal(service.of('workbench.admission.claim').length, 0);
  });
});

test('the review keeps scoring lines, stale excerpt warnings, earlier messages, budget and redaction omissions, and moves focus', options, async () => {
  let annotate = false;
  const service = turnService({
    alter: (reply, body) => {
      if (!annotate || reply.outcome.status !== 'ready') return reply;
      const [first, second] = body.draft.evidence;
      const single = attachmentOf({ ...body.draft, evidence: [first] });
      return {
        ...reply,
        evidence_warnings: [{ item_id: first.id, status: 'changed' }],
        screen_context_scoring: {
          ordinary_selected_item_ids: [first.id],
          scoring: { state: 'disabled' },
        },
        outcome: {
          status: 'ready',
          attachment_utf8: single,
          receipt: {
            ...reply.outcome.receipt,
            packet_sha256: digestOf(single),
            attachment_bytes: Buffer.byteLength(single),
            included_item_ids: [first.id],
            omissions: [
              { item_id: second.id, reason: 'budget', secret_rule: null },
              { item_id: second.id, reason: 'secret_redaction', secret_rule: 'api_key' },
            ],
          },
        },
      };
    },
    async stream({ event }) {
      event({ kind: 'output', text: 'Earlier reply text.' });
      Object.assign(service.state, { phase: 'terminal', terminal: 'completed', stop: 'stopped' });
      event({ kind: 'turn', turn: { phase: 'terminal', terminal_kind: 'completed', stop_status: 'stopped',
        receipt: { owner_id: owner, adapter_id: 'codex', read_scope_id: scopeIdentity,
          conversation_id: service.prepared().conversation_id, click_id: service.state.click } } });
    },
  });
  await withTurns(service, async ({ browser, user }) => {
    await addPassages(user, ['Exporter', 'Importer']);
    await user.type(MESSAGE_BOX, 'First turn question');
    await user.press(PANE_BUTTON('Preview outgoing turn'));
    await user.see(`${MAIN_HEADING} === 'Review outgoing message'`);
    assert.equal(await browser.evaluate(`document.activeElement === document.querySelector('main h1')`), true, 'opening review focuses the heading');
    await user.press(PANE_BUTTON('Send'));
    await user.see(PANE_SAYS('Codex · Completed'));

    // Keep both earlier messages so they travel with the next turn.
    await user.press(PANE_BUTTON('Curate messages'));
    const historyChecks = `[...document.querySelectorAll('[aria-label="Earlier messages"] input')]`;
    await user.see(`${historyChecks}.length === 2`);
    await user.check(historyChecks + '[0]');
    await user.check(historyChecks + '[1]');

    annotate = true;
    await user.type(MESSAGE_BOX, question);
    await user.press(PANE_BUTTON('Preview outgoing turn'));
    await user.see(`${MAIN_HEADING} === 'Review outgoing message'`);
    assert.equal(await browser.evaluate(`document.activeElement === document.querySelector('main h1')`), true);
    assert.equal(await browser.evaluate(summary('Earlier messages')), '2 messages');
    assert.ok(await browser.evaluate(REVIEW_SAYS('Earlier messages')));
    assert.ok(await browser.evaluate(REVIEW_SAYS('First turn question')));
    assert.ok(await browser.evaluate(REVIEW_SAYS('Earlier reply text.')));
    assert.ok(await browser.evaluate(REVIEW_SAYS('Screen context scoring is off.')));
    assert.ok(await browser.evaluate(REVIEW_SAYS('May be out of date')));
    assert.ok(await browser.evaluate(REVIEW_SAYS('Importer · src/csv.rs · lines 88–89 Outside the attachment budget')));
    assert.ok(await browser.evaluate(REVIEW_SAYS('Sensitive content · api key')));

    await user.press(REVIEW_BUTTON('Back to search'));
    await user.see(`${RESULTS} && ${MAIN_HEADING} === 'Search'`);
    assert.equal(await browser.evaluate(`document.activeElement === ${SEARCH_BOX}`), true, 'closing review returns focus to Search');
  });
});

test('a message of several lines keeps them, and every way out of the review leads to the page it names', options, async () => {
  const service = turnService();
  await withTurns(service, async ({ browser, user }) => {
    await addPassages(user);
    await user.type(MESSAGE_BOX, 'First line');
    await user.key('Enter');
    for (const character of 'two') await user.key(character);
    await user.see(`${MESSAGE_BOX}.value === 'First line\\ntwo'`);
    await user.press(MENU_ENTRY('Records'));
    await user.see(`${MAIN_HEADING} === 'Records'`);
    await user.press(PANE_BUTTON('Preview outgoing turn'));
    await user.see(`${MAIN_HEADING} === 'Review outgoing message'`);
    assert.ok(await browser.evaluate(`${REVIEW}.innerText.includes('First line\\ntwo')`), 'the lines are shown as they were typed');
    await user.open(DETAILS);
    await user.see(REVIEW_SAYS('csv.rs Indexed version 1'));
    assert.ok(await browser.evaluate(REVIEW_SAYS('Prepared message as JSON')));

    // Opened from Records, "Back to search" still shows the search.
    await user.press(REVIEW_BUTTON('Back to search'));
    await user.see(`${RESULTS} && ${MAIN_HEADING} === 'Search' && document.activeElement === ${SEARCH_BOX}`);
    assert.deepEqual(await browser.evaluate(CURRENT_ENTRIES), ['Search']);

    // The browser's Back button leaves the review too.
    await user.press(PANE_BUTTON('Preview outgoing turn'));
    await user.see(`${MAIN_HEADING} === 'Review outgoing message'`);
    await browser.evaluate('history.back()');
    await user.see(`${MAIN_HEADING} === 'Records' && !${REVIEW}`);
    assert.deepEqual(await browser.evaluate(CURRENT_ENTRIES), ['Records']);
    assert.equal(await browser.evaluate(`${PANE_BUTTON('Send')}.disabled`), false, 'the draft is still the one that was reviewed');

    // A menu entry leaves it as well, and the reviewed message can still be sent.
    await user.press(PANE_BUTTON('Preview outgoing turn'));
    await user.see(`${MAIN_HEADING} === 'Review outgoing message'`);
    await user.press(MENU_ENTRY('Search'));
    await user.see(`${RESULTS} && ${MAIN_HEADING} === 'Search'`);
    assert.equal(service.of('workbench.admission.claim').length, 0);
  });
});

test('evidence that cannot be split by item is shown whole, as it was prepared', options, async () => {
  const whole = 'A later release may prepare evidence in another form.';
  const service = turnService({ alter: reply => ({ ...reply, outcome: { ...reply.outcome, attachment_utf8: whole,
    receipt: { ...reply.outcome.receipt, packet_sha256: digestOf(whole), attachment_bytes: Buffer.byteLength(whole) } } }) });
  await withTurns(service, async ({ browser, user }) => {
    await addPassages(user);
    await user.type(MESSAGE_BOX, question);
    await user.press(PANE_BUTTON('Preview outgoing turn'));
    await user.see(`${MAIN_HEADING} === 'Review outgoing message'`);
    assert.deepEqual(await browser.evaluate(`[...${REVIEW}.querySelectorAll('pre')].filter(node => node.checkVisibility()).map(node => node.textContent)`), [whole]);
    assert.ok(await browser.evaluate(REVIEW_SAYS('Exporter · src/csv.rs · lines 88–89')));
  });
});

test('the conversation gives the size to send only for the preview it came from', options, async () => {
  // The service's own number: the review and the conversation repeat it, whatever the text measures.
  const held = Promise.withResolvers();
  let hold = false;
  const service = turnService({ clients: [codex, { ...codex, adapter_id: 'claude', destination: 'Claude · Anthropic' }], alter: reply => hold ? held.promise.then(() => reply) : reply });
  const selected = PANE_SAYS('90 bytes of selected text'), sent = `/\\d bytes will be sent/.test(${PANE_TEXT})`;
  const added = `[...document.querySelectorAll('main ul[aria-label="Search results"] > li')].find(node => node.innerText.includes('Exporter')).querySelector('.wk-result-add')`;
  const preview = async user => {
    await user.press(PANE_BUTTON('Preview outgoing turn'));
    await user.see(REVIEW_SAYS('1 excerpt · 711 of 8,192 bytes'));
    await user.press(REVIEW_BUTTON('Back to search'));
    await user.see(PANE_SAYS('711 bytes will be sent'));
  };
  try {
    await withTurns(service, async ({ browser, user }) => {
      await addPassages(user);
      await user.type(MESSAGE_BOX, question);
      await user.see(selected);
      assert.equal(await browser.evaluate(sent), false, 'a size to send is not known before a preview');

      // The message, the switch, the agent and the selection each end the preview at once.
      await preview(user);
      await user.type(MESSAGE_BOX, 'Why?');
      await user.see(selected);
      assert.equal(await browser.evaluate(sent), false);
      await preview(user);
      await user.check(PANE_CHECKBOX('Attach selected evidence'), false);
      await user.see(PANE_SAYS('0 bytes will be sent · 90 bytes kept in the draft'));
      await user.check(PANE_CHECKBOX('Attach selected evidence'), true);
      await user.see(selected);
      assert.equal(await browser.evaluate(sent), false);
      await preview(user);
      await user.choose(PANE_MENU('Agent'), 'claude');
      await user.see(selected);
      assert.equal(await browser.evaluate(sent), false);
      await preview(user);
      await user.press(added);
      await user.see(`!${PANE_TEXT}.includes('Attach selected evidence')`);
      await user.press(added);
      await user.see(selected);
      assert.equal(await browser.evaluate(sent), false);

      // A reply for an older selection says nothing about this one.
      hold = true;
      await user.press(PANE_BUTTON('Preview outgoing turn'));
      await user.see(PANE_SAYS('Preparing preview…'));
      await user.press(added);
      await user.see(`!${PANE_TEXT}.includes('Attach selected evidence')`);
      await user.press(added);
      await user.see(selected);
      held.resolve();
      await user.see(PANE_SAYS('The draft changed. Prepare a new preview.'));
      assert.ok(await browser.evaluate(selected));
      assert.equal(await browser.evaluate(sent), false);
      assert.equal(await browser.evaluate(`${RESULTS} && !${REVIEW} && ${PANE_BUTTON('Send')}.disabled`), true);
      hold = false;
      await preview(user);
    });
  } finally {
    held.resolve();
  }
});
