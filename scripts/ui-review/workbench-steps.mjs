// SPDX-License-Identifier: Apache-2.0
// The browser Workbench, used as a person uses it. Every step takes the visible
// name of a control and waits for what the page shows. The fixture tests, the
// captures and the driver for a real private service share these steps.
//
// `user` is `person(browser)` of packages/admin/test/person.mjs.

import assert from 'node:assert/strict';

const text = value => JSON.stringify(value);
/** The page of the Workbench, or its open dialog. */
export const WORKBENCH = `(document.querySelector('.ev dialog[open]') ?? document.querySelector('.ev'))`;
const shown = selector => `[...${WORKBENCH}.querySelectorAll(${text(selector)})].filter(node => node.checkVisibility())`;
const name = `(node => (node.getAttribute('aria-label') ?? node.innerText).trim().replace(/\\s+/g, ' '))`;
/** A button, link or tab by its exact visible name. */
export const button = label => `${shown('button, a[href]')}.find(node => ${name}(node) === ${text(label)})`;
/** A field by its label. */
export const field = label => `${shown('input, select')}.find(node => (node.getAttribute('aria-label') ?? node.closest('label')?.innerText ?? '').trim().startsWith(${text(label)}))`;
/** A result by a part of what its row shows. */
export const result = part => `${shown('.ev-row-open')}.find(node => node.innerText.includes(${text(part)}))`;
/** What the page or its dialog shows, as one line of text. */
export const TEXT = `${WORKBENCH}.innerText.replace(/\\s+/g, ' ')`;
export const says = part => `${TEXT}.includes(${text(part)})`;
/** The results have settled: no read of the list is running. */
const SETTLED = `document.querySelector('.ev [aria-label="Results"], .ev [aria-label="Overview"]')?.getAttribute('aria-busy') === 'false'`;

/** The code passage that the preview shows: its folder, path, revision, and the cited lines by their numbers. */
const PASSAGE = `(() => {
  const preview = document.querySelector('.ev-preview'), crumbs = preview.querySelector('.ev-crumbs'), [folder, ...parents] = crumbs.firstChild.textContent.split(' / ');
  const cited = [...preview.querySelectorAll('.ev-code tr.ev-cited')].filter(row => row.checkVisibility());
  return { folder, path: [...parents, preview.querySelector('#ev-preview-title').innerText].join('/'), revision: crumbs.querySelector('[title]').title, shortRevision: crumbs.querySelector('[title]').innerText,
    lines: cited.map(row => [Number(row.querySelector('th').lastChild.textContent), row.querySelector('code').textContent]) }; })()`;
/**
 * What differs between a passage on the page and one that the caller knows from the file and the service, never from
 * the page: `{ folder, path, revision, start, lines }`, with the text of each cited line. Empty when all of it agrees.
 */
export function passageDifferences(shown, { folder, path, revision, start, lines }) {
  const wanted = lines.map((line, index) => [start + index, line]), short = shown.shortRevision.replace(/^Revision /, '');
  return [
    ...[['folder', folder], ['path', path], ['revision', revision]].flatMap(([key, value]) => shown[key] === value ? [] : [`${key}: ${shown[key]}, not ${value}`]),
    ...short.length >= 7 && revision.includes(short) ? [] : [`visible revision: ${short}`],
    ...Array.from({ length: Math.max(wanted.length, shown.lines.length) }, (_, index) => [shown.lines[index], wanted[index]])
      .flatMap(([has, wants]) => JSON.stringify(has) === JSON.stringify(wants) ? [] : [`line: ${JSON.stringify(has)}, not ${JSON.stringify(wants)}`]),
  ];
}

export function workbenchSteps(user, browser) {
  const press = label => user.press(button(label)), see = part => user.see(says(part));
  const read = () => browser.evaluate(TEXT);
  const shownPassage = () => user.see(`document.querySelector('.ev-code .ev-cited') && ${PASSAGE}`);
  const steps = {
    press, see, read, shownPassage, settled: () => user.see(SETTLED),
    /** First visit: takes one of the folders or groups that the page offers. */
    async choose(scope) { await press(scope); await user.see(`${text(scope)} === document.querySelector('.ev-where-name strong')?.innerText`); },
    async tab(label) {
      await press(label);
      await user.see(`document.querySelector('.ev [role="tab"][aria-selected="true"]')?.innerText === ${text(label)}`);
    },
    /** Types a question in Find and presses Enter. */
    async find(question) { await steps.tab('Find'); await user.type(field('What to find'), question); await user.key('Enter'); await steps.settled(); },
    async map(target) { await steps.tab('Map change'); await user.type(field('What to map'), target); await user.key('Enter'); await steps.settled(); },
    async open(part) {
      await user.press(result(part));
      await user.see(`document.querySelector('.ev-preview')?.getAttribute('aria-busy') === 'false' && document.querySelector('.ev-row-current')?.innerText.includes(${text(part)}) || document.querySelector('.ev-main')?.dataset.showing === 'preview' && document.querySelector('.ev-preview')?.getAttribute('aria-busy') === 'false'`);
    },
    more: () => press('More results'),
    /** Compares the open code passage with `expected`, and proves with one wrong line that the comparison can fail. */
    async passage(expected) {
      const shown = await shownPassage();
      assert.deepEqual(passageDifferences(shown, expected), []);
      assert.notDeepEqual(passageDifferences(shown, { ...expected, start: expected.start + 1 }), [], 'A passage that is one line off must not pass');
      assert.notDeepEqual(passageDifferences(shown, { ...expected, lines: expected.lines.with(-1, `${expected.lines.at(-1)} `) }), [], 'Another text must not pass');
      return shown;
    },
    /** Excludes one location in "Where to search", applies it, and waits until the evidence that it holds is gone. */
    async exclude(location, gone) {
      await user.see(result(gone));
      await steps.where();
      await steps.place(location, 'exclude');
      await steps.apply();
      await steps.settled();
      await user.see(`document.querySelector('.ev [aria-label="Results"]') && ${says('Excluded ')} && !(${result(gone)})`);
    },
    /** Opens "Where to search" and waits for its locations. */
    async where() {
      await user.press(`document.querySelector('.ev-where-button')`);
      await user.see(`document.querySelector('.ev-where') && !/Loading locations/.test(document.querySelector('.ev-where').innerText)`);
    },
    place: (location, mode) => user.choose(field(`How to use ${location}`), mode),
    apply: () => press('Apply'),
    async close() { await user.key('Escape'); await user.see(`!document.querySelector('.ev dialog[open], .ev-where')`); },
  };
  return steps;
}

/**
 * Exercise the expression editor through the installed host. The comparison
 * pages are from a field-based search of the same fixture.
 */
export async function workbenchExpressionJourney(user, browser, scope, first, second) {
  const steps = workbenchSteps(user, browser);
  const input = field('What to find');
  const rows = "document.querySelectorAll('.ev-row-open')";
  const matches = page => page.map(hit => hit.path.split('/').at(-1));
  let action = 'validate the comparison pages';
  try {
    assert.equal(first.length, 4);
    assert.ok(second.length > 0);
    const cited = first[0].citation;
    assert.ok(cited.location.Lines?.start > 0);
    action = 'select the fixture';
    const selected = `document.querySelector('.ev-where-name strong')?.innerText === ${text(scope)}`;
    const initial = await user.see(`(${selected}) ? 'selected' : (${button(scope)}) ? 'choose' : false`);
    if (initial === 'choose') await steps.choose(scope);
    action = 'open Find';
    await steps.tab('Find');
    action = 'correct the expression';
    await user.choose(field('Input'), 'expression');
    await user.type(input, 'root kind:text language:python not ext:.md');
    await steps.press('Search');
    await user.see("document.querySelector('.ev-expression-error mark')?.textContent === 'not'");
    await steps.press('Replace with NOT');
    await user.see(`(${input}).value.endsWith(' NOT ext:.md') && ${rows}.length === 0`);
    action = 'compare the first page';
    await steps.press('Search');
    await steps.settled();
    await user.choose(field('Per page'), '4');
    await steps.settled();
    const pageMatches = expected => `[...${rows}].length === ${expected.length} &&
      ${text(matches(expected))}.every((file, i) => ${rows}[i].innerText.includes(file))`;
    await user.see(pageMatches(first));
    action = 'compare the second page';
    await steps.more();
    await steps.settled();
    await user.see(pageMatches([...first, ...second]));
    action = 'open the cited line';
    await steps.open(matches(first)[0]);
    const passage = await steps.shownPassage();
    assert.equal(passage.path, cited.at.path);
    assert.equal(passage.revision, cited.revision);
    assert.equal(passage.lines[0][0], cited.location.Lines.start);
  } catch {
    // The page can show the expression and its correction. Record only the failed step.
    throw new Error(`Installed expression search could not ${action}.`);
  }
}

/**
 * The investigation of docs/drastically-simplify against any service: overview, find, preview, citations,
 * map change, the command and Help and back. It returns what each view showed, for the caller to check
 * against the service's own answers. In VS Code Help opens in another tab, so `help: false` ends before it.
 *
 * `passage` is the code that the result of `file` cites, as the caller knows it from the file and the service (see
 * `passageDifferences`). `exclude` is `{ location, gone }`: a location that the page offers, and a part of a result
 * that it holds. The question is asked again without that location, and the result must be gone.
 */
export async function workbenchJourney(user, browser, { scope, question, target, file, passage, exclude, help = true }) {
  const steps = workbenchSteps(user, browser), seen = {};
  if (scope) await steps.choose(scope);
  await steps.tab('Overview');
  await steps.settled();
  seen.overview = await steps.read();
  await steps.find(question);
  seen.find = await steps.read();
  await steps.open(file);
  seen.preview = await browser.evaluate(`document.querySelector('.ev-preview').innerText`);
  if (passage) seen.passage = await steps.passage(passage);
  await user.press(`${shown('button')}.find(node => /^Preview \\d+ citations?$/.test(${name}(node)))`);
  seen.citations = await user.see(`document.querySelector('.ev dialog[open] pre')?.innerText`);
  await steps.close();
  await steps.press('Copy CLI command');
  seen.command = await user.see(`document.querySelector('.ev dialog[open] pre')?.innerText`);
  await steps.close();
  await steps.map(target);
  seen.map = await steps.read();
  if (exclude || help) await steps.tab('Find');
  if (exclude) {
    await steps.exclude(exclude.location, exclude.gone);
    seen.excluded = await steps.read();
  }
  if (!help) return seen;
  await steps.press('Help');
  await user.see(`!document.querySelector('.ev')`);
  await browser.evaluate('history.back()');
  await user.see(`document.querySelector('.ev')`);
  await steps.settled();
  seen.returned = await steps.read();
  return seen;
}
