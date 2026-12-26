// SPDX-License-Identifier: Apache-2.0
// What a person does in the header, Admin and Help. Each step uses names that
// the page shows and waits for a visible result. The captures use it with
// fixture replies, and the browser journeys use it with a private service.

/** The visible control or heading with this name. `within` narrows the search to the part of the page with that name. */
export const named = (name, within = '') => `(() => {
  const shown = node => node.checkVisibility({ visibilityProperty: true });
  const called = node => (node.getAttribute('aria-label') ?? node.innerText ?? '').replace(/\\s+/g, ' ').trim();
  const part = ${JSON.stringify(within)}, all = selector => [...document.querySelectorAll(selector)].filter(shown);
  const areas = part === '' ? [document] : all('[aria-label], li, article, section').filter(node => called(node) === part || node.querySelector('h2, h3, h4, strong')?.firstChild?.textContent.trim() === part);
  const controls = (areas.at(-1) ?? document.createElement('p')).querySelectorAll('button, a, input, select, summary');
  return [...controls].filter(shown).find(node => called(node) === ${JSON.stringify(name)} || [node.labels?.[0], node.labels?.[0]?.querySelector('span')].some(label => label?.innerText.trim() === ${JSON.stringify(name)})) ?? null;
})()`;
export const text = words => `document.body.innerText.replace(/\\s+/g, ' ').includes(${JSON.stringify(words)})`;

export function adminSteps(user) {
  const press = (name, within) => user.press(named(name, within));
  const see = words => user.see(text(words));
  const type = (name, value, within) => user.type(named(name, within), value);
  return {
    press, see, type,
    choose: (name, value, within) => user.choose(named(name, within), value),
    /** Workbench, Admin or Help in the header. */
    page: name => press(name, 'AIRK'),
    /** Folders, Groups, Diagnostics or Agent setup. */
    tab: name => press(name, 'Admin'),
    /** One action in the row of a folder or group. The row is opened first when it is closed. */
    async row(name, action) {
      const more = `(document.querySelector(${JSON.stringify(`[aria-label="Actions for ${name}"]`)}) ?? document.querySelector(${JSON.stringify(`[aria-label="More for ${name}"]`)}))`;
      if (await user.see(`${more}?.getAttribute('aria-expanded')`) === 'false') await user.press(more);
      await press(action, name);
    },
    async appearance(name) { await user.press(`document.querySelector('.appearance > button')`); await press(name, ''); },
    /** Reviews one folder with its exclusions, up to the question whether to approve it. */
    async reviewFolder({ path, name, exclude = [], watch = true }) {
      await see('Approve a folder');
      await type('Source folder', path);
      if (name) await type('Name', name);
      if (exclude.length) {
        await press('Edit exclusions');
        for (const item of exclude) { await type('Folder or file to exclude', item); await press('Exclude'); await see(item); }
        await press('Done');
      }
      if (!watch) await press('Watch for saved changes');
      await press('Review folder');
      await see('Approve and index');
    },
    async searchHelp(words) { await type('Search Help', words); await user.key('Enter'); await see(`for “${words}”`); },
  };
}
