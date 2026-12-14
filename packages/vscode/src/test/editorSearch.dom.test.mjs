// SPDX-License-Identifier: Apache-2.0
// Search in a VS Code window, as a person uses it.
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserSkip } from '../../../ui/test/browserHarness.mjs';
import { indexes, project, query, revision, scopeIdentity } from '../../../ui/test/fixtures/workbenchSearch.mjs';
import { readReply, withEditor } from './editorFixture.mjs';

const options = { skip: browserSkip, timeout: 60_000 };

test('a definition and its use in the same lines are one Code result, and the other scores stay', options, async () => {
  // AIRK scores four rows: the definition, its use, a row that the window cannot verify, and the other file.
  const scoring = { state: 'scored', scope: { owner: 'window', scope_identity: scopeIdentity, catalog_revision: revision }, availability: 'verified',
    profile_sha256: '09'.repeat(32), ordinary_count: 4, eligible_count: 4,
    scored: [{ ordinary_rank: 2, score: 0.9 }, { ordinary_rank: 3, score: 0.8 }, { ordinary_rank: 4, score: 0.7 }, { ordinary_rank: 1, score: 0.4 }] };
  await withEditor(async ({ browser, user, panel }) => {
    await user.see('!!document.querySelector("main")');
    panel.received.fire({ type: 'search', query });
    await user.see(`document.querySelectorAll('ul[aria-label="Search results"] > li').length === 4`);
    const shown = await browser.evaluate(`[...document.querySelectorAll('ul[aria-label="Search results"] > li')].map(row => row.innerText.replace(/\\s+/g, ' '))`);
    for (const text of ['tests/payout.rs', 'fn reads_v1_payout()', '0.90']) assert.ok(shown[0].includes(text), 'the definition stays, with the best score: ' + shown[0]);
    for (const text of ['src/csv.rs', '0.40']) assert.ok(shown[1].includes(text), shown[1]);
    assert.equal(shown.filter(row => row.includes('tests/payout.rs')).length, 1);
    assert.ok(shown.slice(2).every(row => !/0\.\d\d/.test(row)));
  }, { answer: async (tool, args) => {
    if (tool !== 'airk_find_code') return undefined;
    const reply = readReply(tool, args), body = reply.structuredContent;
    const rows = body.members[1].result.structuredContent.results, { locations } = body.agent_evidence.members[1];
    rows.push({ ...rows[0], kind: 'uses', signature: undefined }, { ...rows[0], kind: 'text' });
    rows[0].signature = 'fn reads_v1_payout()';
    locations.push({ ...locations[0], result_pointer: '/members/1/result/structuredContent/results/1' });
    indexes.forEach((index, position) => Object.assign(body.members[position].result.structuredContent.scope_observation.members[0],
      { source_root_ids: [index.rootId], memberships: [{ project_id: project }] }));
    body.ranking = [[0, 0], [1, 0], [1, 1], [1, 2]].map(([position, row]) => ({ index_id: indexes[position].id,
      result_pointer: '/members/' + position + '/result/structuredContent/results/' + row,
      origin: { index_id: indexes[position].id, project_ids: [project], source_root_id: indexes[position].rootId,
        source_relative_path: ['src/csv.rs', 'tests/payout.rs'][position], publication_ref: { member: position } } }));
    return { ...reply, content: [{ type: 'text', text: JSON.stringify(body) }], _meta: { 'airk.workbench.search-scoring/1': scoring } };
  } });
});
