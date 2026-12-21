// SPDX-License-Identifier: Apache-2.0
// What a person does in the pages of AIRK in VS Code, compared with the public
// CLI of the same service. editor-journey.mjs runs these steps on the compiled
// pages in Chromium, and scripts/integrated-suite/extension-suite.mjs runs them
// in a private VS Code window.
//
// A page is `{ user, browser, says }`: `person(browser)`, what evaluates on the
// page, and a wait for words that it shows.
import assert from 'node:assert/strict';
import { basename, join } from 'node:path';
import { adminSteps } from './admin-steps.mjs';
import { button, field, workbenchSteps } from './workbench-steps.mjs';

/** How long the first index of a small folder may take. */
const INDEXING = { patience: 180_000 };

const span = ({ start, end }) => start === end ? `${start}` : `${start}–${end}`;
/** A position as a person reads it, written here from the reply of the CLI and not with the code of the page. */
function position({ location, cells }) {
  const { Lines: lines, Block: block, Slide: slide, TableRow: cell, WorksheetRow: row } = location ?? {};
  return lines ? span(lines) : block ? `paragraph ${block.number}` : slide ? `slide ${slide.number}` : cell ? `table ${cell.table}, row ${cell.row}`
    : row ? cells ? `${row.sheet}!${cells}` : `${row.sheet}, row ${row.row}` : assert.fail(`These steps do not know the place ${JSON.stringify(location)}. Choose another question.`);
}
/** The name of the folder that holds a place. The reply lists its folders. */
const folderOf = ({ members }, at) => members.find(({ index_id: id }) => id === at.index_id)?.name ?? assert.fail('The CLI names no folder for a result');
/** One result of `airk search` in the list: its file, its path in the source, its position and its folder. */
const found = answer => ({ at, citation }) => {
  const lines = citation?.location.Lines, place = citation ? position(citation) : '';
  return { label: basename(at.path), path: at.path.includes('/') ? at.path : '', place: lines ? `${lines.start === lines.end ? 'Line' : 'Lines'} ${place}` : place, folder: folderOf(answer, at) };
};
const placed = (name, citation) => `${name}${citation.location ? `${citation.location.Lines ? ':' : ' · '}${position(citation)}` : ''}`;
/** What the page calls each role of a change map. */
const ROLES = { edit_site: 'Edit site', requirement: 'Requirement', test: 'Test', possible_consumer: 'Possible consumer', compatibility: 'Compatibility' };
/** One relationship of `airk map`: its role, the first place that supports it and the folder of that place. */
const related = answer => ({ role, subject, citations: [first] }) =>
  ({ label: ROLES[role] ?? assert.fail(`These steps do not know the role ${role}`), path: '', place: first ? placed(basename(first.at.path), first) : '', folder: folderOf(answer, first?.at ?? subject.at) });
/** The text of the open copy dialog. */
const COPY = `document.querySelector('.ev dialog[open] pre')?.innerText`;
const ROWS = `[...document.querySelectorAll('.ev-row')].map(row => { const words = part => row.querySelector(part)?.textContent.trim() ?? ''; return { label: words('.ev-role'), path: words('.ev-path'), place: words('.ev-locator'), folder: words('.ev-row-foot span') }; })`;
/** Each place in a copied list of citations: its row, its file with the alias of its source root, its folder and its revision. */
const COPIED = /^(?:- (.+?): |  - (Supported by) )\[?(`+) ?(.+?) ?\3(?:\]\(\S*\))? in (.+?) · revision ([0-9a-f]{7})(?:\.|$)/gm;
const copied = text => [...text.matchAll(COPIED)].map(([, label, more, , place, folder, revision]) => ({ label: label ?? more, place, folder: folder.replace(/\\(.)/g, '$1'), revision }));
/** The folders of the open Details dialog, each with its revision. */
const REVISIONS = `[...document.querySelectorAll('.ev dialog[open] dt')].flatMap(name => { const revision = /Revision (\\S+)/.exec(name.nextElementSibling.innerText)?.[1]; return revision ? [[name.innerText, revision]] : []; })`;

/**
 * `cli(...args)` gives the `data` of one public command. `journey` names what the service holds:
 * `scope` (`group:Payments`), `question`, `target`, and for Map change `folder`, `source`, `line` and `symbol`.
 * `unserved` holds `map` when this service does not answer Map change yet. Then the page has to say so.
 */
export function editorSteps(cli, journey) {
  const unserved = new Set(journey.unserved);
  /** The page says that the service does not serve this view, and the CLI is refused too. */
  async function notServed({ user, browser }, name, ...command) {
    await workbenchSteps(user, browser).see(`${name} is not yet available`);
    await assert.rejects(cli(...command), `The CLI answers ${command[0]}, so it is no longer unserved`);
  }
  const names = async () => (await cli('folder', 'list')).folders.map(({ index }) => index.name);
  /** A narrow page shows the preview in the place of the list. */
  async function backToList({ user, browser }) {
    if (!await browser.evaluate(`document.querySelector('.ev-preview [data-focus=back]')?.checkVisibility() === true`)) return;
    await user.press(`document.querySelector('.ev-preview [data-focus=back]')`);
    await user.see(`document.querySelector('.ev-row')?.checkVisibility()`);
  }
  async function list(page, answer) {
    await backToList(page);
    assert.deepEqual(await page.browser.evaluate(ROWS), answer.results.map(found(answer)), 'Find and the CLI show the same places in the same order');
  }
  /** Selects every row and compares the copied citations: the source root, the folder and the revision of each place. */
  async function citations({ user, browser }, answer, rows) {
    const roots = new Map();
    for (const { name } of answer.members) for (const source of (await cli('folder', 'show', name)).folder.sources) roots.set(source.id, source);
    const written = ({ source_root_id: id, path }) => { const { owner, aliases } = roots.get(id) ?? assert.fail('The CLI lists no folder with this source root'); return owner ? path : `@${aliases[0]}/${path}`; };
    const cited = (label, citation) => ({ label, place: placed(written(citation.at), citation), folder: folderOf(answer, citation.at), revision: citation.revision.split(':').at(-1).slice(0, 7) });
    const boxes = await browser.evaluate(`document.querySelectorAll('.ev-row-check input').length`);
    for (let at = 0; at < boxes; at++) await user.check(`document.querySelectorAll('.ev-row-check input')[${at}]`);
    await user.press(`[...document.querySelectorAll('.ev button')].find(node => /^Preview \\d+ citations?$/.test(node.innerText.trim()) && node.checkVisibility())`);
    assert.deepEqual(copied(await user.see(COPY)), rows.flatMap(([label, first, ...more]) => first ? [cited(label, first), ...more.map(citation => cited('Supported by', citation))] : []), 'The citations name the source, the folder and the revision of the CLI');
    await workbenchSteps(user, browser).close();
  }
  /** Details name the revision of each folder and the coverage. */
  async function details({ user, browser }, answer) {
    const steps = workbenchSteps(user, browser);
    await steps.press('Details');
    await steps.see('About this answer');
    assert.deepEqual(await browser.evaluate(REVISIONS), answer.members.map(({ name, revision }) => [name, revision]), 'Details name the revision of each folder');
    const words = await steps.read();
    assert.ok(words.includes(answer.coverage === 'complete' && !answer.coverage_gaps?.length ? 'Every selected location was examined.' : 'Part of the selected locations was not examined.'), `Details and the CLI name the same coverage: ${words}`);
    await steps.close();
  }
  /** The map on the page is a map with evidence, and the same one as the CLI's. */
  async function mapped(page, target, scope) {
    if (unserved.has('map')) return notServed(page, 'Map change', 'map', target, '--in', scope);
    const answer = await cli('map', target, '--in', scope), { relationships } = answer;
    assert.ok(relationships.length, `The CLI maps nothing for ${target}. Choose another symbol.`);
    assert.deepEqual(await page.browser.evaluate(ROWS), relationships.map(related(answer)), 'Map change and the CLI show the same roles and places in the same order');
    await citations(page, answer, relationships.map(({ role, citations: own, target_citations: others }) => [ROLES[role], ...own, ...others]));
  }
  const cited = (page, answer) => citations(page, answer, answer.results.map(({ at, citation }) => [basename(at.path), citation]));
  return {
    names,
    /** The folder list names what the CLI lists. */
    async folders({ says }) { for (const name of await names()) await says(name); },
    /** Presses one folder of the list, which opens the Workbench. */
    folder: ({ user }, name) => user.press(`[...document.querySelectorAll('.row')].find(row => row.querySelector('.name').innerText === ${JSON.stringify(name)})`),
    chosen: ({ user }, name) => user.see(`document.querySelector('.ev-where-name strong')?.innerText === ${JSON.stringify(name)}`),
    /**
     * Overview, Find, preview, citations, the command and Map change show what the CLI answers. `scope` is null when it
     * is chosen already. It ends at the results of Find and returns the CLI's reply to the same question.
     */
    async investigate({ user, browser }, { choose = true } = {}) {
      const answer = await cli('search', journey.question, '--in', journey.scope), { results } = answer, steps = workbenchSteps(user, browser);
      assert.ok(results.length, 'The question has no result');
      const file = basename(results[0].at.path);
      if (choose) await steps.choose(journey.scope.replace(/^(folder|group):/, ''));
      await steps.settled();
      assert.ok(await browser.evaluate(`document.querySelector('.ev [aria-label="Overview"]')?.innerText.trim().length > 0`), 'The overview is empty');
      await steps.find(journey.question);
      await steps.open(file);
      assert.ok(await browser.evaluate(`document.querySelector('.ev-preview-body').innerText.trim().length > 0 && !document.querySelector('.ev-inline-problem')`), 'The preview shows no source');
      await backToList({ user, browser });
      await cited({ user, browser }, answer);
      await steps.press('Copy CLI command');
      assert.match(await user.see(COPY), /^airk search /);
      await steps.close();
      await steps.map(journey.target);
      await mapped({ user, browser }, journey.target, journey.scope);
      await steps.tab('Find');
      await steps.settled();
      await list({ user, browser }, answer);
      await details({ user, browser }, answer);
      return answer;
    },
    /** The list of Find is the reply of the CLI: the same files, folders and positions in the same order. */
    list, cited, details,
    /**
     * Another process answers. The page starts as on a first visit and keeps only the words in the box, so the user says
     * where to search and submits them again.
     */
    async again({ user, browser }, options) {
      const steps = workbenchSteps(user, browser), scope = journey.scope.replace(/^(folder|group):/, ''), question = field('What to find');
      await user.see(`${button(scope)} !== undefined`, options);
      await steps.choose(scope);
      await steps.tab('Find');
      assert.equal(await user.see(`${question}?.value`), journey.question, 'The page keeps the question');
      await user.press(question);
      await user.key('Enter');
      await user.see(`document.querySelector('.ev-row') !== null`, options);
      await steps.settled();
    },
    /**
     * Opens the original of the first result of `answer` that has lines, and returns where the editor has to be.
     * `textOf(file)` gives the text of the file as it was indexed. The preview has to show its cited lines.
     */
    async original(page, answer, textOf) {
      const at = answer.results.findIndex(({ citation }) => citation?.location.Lines), steps = workbenchSteps(page.user, page.browser);
      assert.ok(at >= 0, 'No result has lines, so its original has no place in an editor. Choose another question.');
      const { citation } = answer.results[at], owner = answer.members.find(({ index_id: id }) => id === citation.at.index_id);
      const { sources } = (await cli('folder', 'show', owner.name)).folder, root = sources.find(({ id }) => id === citation.at.source_root_id);
      await backToList(page);
      await page.user.press(`document.querySelectorAll('.ev-row-open')[${at}]`);
      await page.user.see(`document.querySelectorAll('.ev-row')[${at}].classList.contains('ev-row-current') && document.querySelector('.ev-preview')?.getAttribute('aria-busy') === 'false'`);
      const file = join(root.canonical_path.replace(/^\\\\\?\\/, ''), ...citation.at.path.split('/')), { start, end } = citation.location.Lines;
      await steps.passage({ folder: owner.name, path: citation.at.path, revision: citation.revision, start, lines: (await textOf(file)).split(/\r?\n/).slice(start - 1, end) });
      await steps.press('Open original');
      return { citation, file, lines: { start, end } };
    },
    /** What Map change shows for a place in a source file: where it started, unsaved changes and the map of the saved index. */
    async mapped({ user, browser }, { unsaved }) {
      const steps = workbenchSteps(user, browser);
      await steps.see(`${journey.symbol} from ${basename(journey.source)}:${journey.line}.${unsaved ? ' This file has unsaved changes. The results cover the saved index, so lines can differ.' : ''}`);
      await user.see(`document.querySelector('.ev-where-name strong')?.innerText === ${JSON.stringify(journey.folder)}`);
      await steps.settled();
      await mapped({ user, browser }, journey.symbol, `folder:${journey.folder}`);
    },
    /** Admin lists the folders, the state of the service and one Help topic. */
    async admin({ user, says }) {
      const steps = adminSteps(user);
      for (const name of await names()) await says(name);
      await steps.tab('Diagnostics');
      await says('Index health');
      await says('Running');
      await steps.press('More actions');
      await steps.press('Help');
      await steps.searchHelp('exclusions');
    },
    /** Approves one new folder on the open Add folder page and waits until it can be searched. `storage` is for a service without an installation. */
    async addFolder({ user }, { path, name, watch, storage }) {
      const steps = adminSteps(user);
      if (storage) await steps.type('Private index storage', storage);
      await steps.reviewFolder({ path, name, watch });
      await steps.press('Approve and index');
      await steps.see(`${name} is approved`);
      await steps.press('Follow progress in Folders');
      await user.see(`[...document.querySelectorAll('.cards > li')].some(row => row.innerText.includes(${JSON.stringify(name)}) && row.innerText.includes('Ready'))`, INDEXING);
      assert.ok((await names()).includes(name), 'The CLI lists the folder that Admin approved');
    },
  };
}
