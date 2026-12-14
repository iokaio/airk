// SPDX-License-Identifier: Apache-2.0
// How a person finds the controls of the Workbench, in the browser and in VS Code. Each is a JavaScript expression for the page.

/** Accessible name of a control without relying on CSS classes. */
export const NAME_OF = `(node => {
  const aria = node.getAttribute('aria-label')?.trim();
  if (aria) return aria;
  const labelledBy = node.getAttribute('aria-labelledby');
  if (labelledBy) return labelledBy.trim().split(/\\s+/).map(id => document.getElementById(id)?.textContent?.trim() ?? '').join(' ').trim();
  const labels = [...(node.labels ?? [])];
  if (labels.length) return labels.map(label => {
    const copy = label.cloneNode(true);
    copy.querySelectorAll('input, textarea, select, button').forEach(el => el.remove());
    return copy.textContent.replace(/\\s+/g, ' ').trim();
  }).join(' ').trim();
  return (node.innerText || node.textContent || '').replace(/\\s+/g, ' ').trim();
})`;

export const TITLE_BAR = `([...document.querySelectorAll('header')].find(node => !node.closest('main') && node.checkVisibility()))`;
export const SIDE_NAV = `([...document.querySelectorAll('nav')].find(node => !node.closest('main') && node.checkVisibility()))`;
export const NAV_ITEMS = `((() => { const nav = ${SIDE_NAV}; return nav ? [...nav.querySelectorAll('a, button')].filter(node => node.checkVisibility()) : []; })())`;
export const MENU_ENTRY = name => `(${NAV_ITEMS}.find(node => {
  const label = ${NAME_OF}(node);
  const text = (node.innerText || '').replace(/\\s+/g, ' ').trim();
  return label === ${JSON.stringify(name)} || text.replace(/\\s*\\d+$/, '') === ${JSON.stringify(name)};
}))`;
export const CURRENT_ENTRIES = `(${NAV_ITEMS}.filter(node => node.getAttribute('aria-current') === 'page').map(node => {
  const text = (node.innerText || '').replace(/\\s+/g, ' ').trim();
  return text.replace(/\\s*\\d+$/, '') || ${NAME_OF}(node);
}))`;
export const MAIN_HEADING = `([...document.querySelectorAll('main h1')].find(node => node.checkVisibility())?.textContent?.trim() ?? null)`;
export const DARK_SWITCH = `((() => { const bar = ${TITLE_BAR}; return bar ? [...bar.querySelectorAll('[role="switch"]')].find(node => node.checkVisibility() && /^Dark(\\s+appearance)?$/.test(${NAME_OF}(node))) : null; })())`;
export const SEARCH_BOXES = `([...document.querySelectorAll('input[type="search"], [role="searchbox"]')].filter(node => node.checkVisibility()))`;
export const SEARCH_BOX = `(${SEARCH_BOXES}[0])`;
export const MAIN_BUTTON = name => `([...document.querySelectorAll('main button')].find(node => node.checkVisibility() && ${NAME_OF}(node) === ${JSON.stringify(name)}))`;
const PANE = `document.querySelector('[aria-label="Agent conversation"]')`;
const IN_PANE = `[...(${PANE}?.querySelectorAll('*') ?? [])].filter(node => node.checkVisibility())`;
/** Controls and text of the conversation beside the page. */
export const PANE_BUTTON = name => `(${IN_PANE}.find(node => node.matches('button') && ${NAME_OF}(node) === ${JSON.stringify(name)}))`;
export const PANE_MENU = name => `(${IN_PANE}.find(node => node.matches('select') && ${NAME_OF}(node) === ${JSON.stringify(name)}))`;
export const PANE_CHECKBOX = prefix => `(${IN_PANE}.find(node => node.matches('input[type="checkbox"]') && ${NAME_OF}(node).startsWith(${JSON.stringify(prefix)})))`;
export const PANE_TEXT = `(${PANE}?.innerText?.replace(/\\s+/g, ' ').trim() ?? '')`;
export const PANE_SAYS = text => `${PANE_TEXT}.includes(${JSON.stringify(text)})`;
export const MESSAGE_BOX = `([...document.querySelectorAll('textarea')].find(node => node.checkVisibility() && ${NAME_OF}(node) === 'Message'))`;
