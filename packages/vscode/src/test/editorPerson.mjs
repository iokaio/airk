// SPDX-License-Identifier: Apache-2.0
// Human-paced input and visible control selectors for the VS Code Workbench page, built on person.mjs.
import assert from 'node:assert/strict';
import { KEY_GAP_MS, PATIENCE_MS, person } from '../../../admin/test/person.mjs';
import {
  CURRENT_ENTRIES, DARK_SWITCH, MAIN_BUTTON, MAIN_HEADING, MENU_ENTRY, MESSAGE_BOX,
  NAME_OF, NAV_ITEMS, PANE_BUTTON, PANE_CHECKBOX, PANE_MENU, PANE_SAYS, PANE_TEXT,
  SEARCH_BOX, SEARCH_BOXES, SIDE_NAV, TITLE_BAR,
} from '../../../ui/test/pageControls.mjs';

export {
  CURRENT_ENTRIES, DARK_SWITCH, KEY_GAP_MS, MAIN_BUTTON, MAIN_HEADING, MENU_ENTRY, MESSAGE_BOX,
  NAME_OF, NAV_ITEMS, PANE_BUTTON, PANE_CHECKBOX, PANE_MENU, PANE_SAYS, PANE_TEXT, PATIENCE_MS,
  person, SEARCH_BOX, SEARCH_BOXES, SIDE_NAV, TITLE_BAR,
};

const WORK = `[...document.querySelectorAll('main *')].filter(node => node.checkVisibility() && !node.closest('[aria-label="Agent conversation"]'))`;
const PANE = `document.querySelector('[aria-label="Agent conversation"]')`;
const SIDE = `[...document.querySelectorAll('aside[aria-label="Workbench menu"] *')].filter(node => node.checkVisibility())`;

export const WORK_BUTTON = name => `(${WORK}.find(node => node.matches('button') && ${NAME_OF}(node) === ${JSON.stringify(name)}))`;
export const WORK_MENU = name => `(${WORK}.find(node => node.matches('select') && ${NAME_OF}(node) === ${JSON.stringify(name)}))`;
export const WORK_ALERTS = `(${WORK}.filter(node => node.matches('[role=alert]')))`;
export const WORK_SAYS = text => `(${WORK}.some(node => node.children.length === 0 && node.textContent.includes(${JSON.stringify(text)})) || (document.querySelector('main')?.innerText.replace(/\\s+/g, ' ').includes(${JSON.stringify(text)}) ?? false))`;

export const ROWS = `([...document.querySelectorAll('main ul[aria-label="Search results"] > li')].filter(node => node.checkVisibility()))`;
export const ROW = match => typeof match === 'number'
  ? `(${ROWS}[${match}])`
  : `(${ROWS}.find(node => node.innerText.includes(${JSON.stringify(match)})))`;
export const IN_ROW = (match, name) => `([...(${ROW(match)}?.querySelectorAll('button') ?? [])].find(node => node.checkVisibility() && ${NAME_OF}(node) === ${JSON.stringify(name)}))`;
export const ROW_TEXT = match => `(${ROW(match)}?.innerText.replace(/\\s+/g, ' ') ?? '')`;

export const REVIEW = `document.querySelector('main section[aria-label="Outgoing message"]')`;
export const ASK = `document.querySelector('[aria-label="Permission request"]')`;
export const ASK_CHOICES = `[...(${ASK}?.querySelectorAll('button') ?? [])]`;
export const ASK_CHOOSABLE = `${ASK_CHOICES}.length === 2 && ${ASK_CHOICES}.every(node => !node.disabled)`;
export const REPLY = `document.querySelector('[role="log"]')`;
export const PANE_ALERTS = `[...(${PANE}?.querySelectorAll('[role="alert"]') ?? [])].filter(node => node.checkVisibility()).map(node => node.innerText.replace(/\\s+/g, ' ').trim()).join(' ')`;
export const LATEST = `document.querySelector('[aria-label="Latest tool activity"]')`;
export const ACTIVITY = `document.querySelector('[aria-label="Recorded tool activity"]')`;
export const OPTIONS_DRAWER = `(${PANE}?.querySelector('details.wk-conversation-options, details'))`;

export const PROJECT_MENU = `(${SIDE}.find(node => node.matches('select') && ${NAME_OF}(node) === 'Project'))`;
export const SIDE_CONTROL = name => `(${SIDE}.find(node => node.matches('button, summary, a') && (${NAME_OF}(node) === ${JSON.stringify(name)}
  || node.matches('summary') && [...node.children].some(part => part.textContent.trim() === ${JSON.stringify(name)}))))`;
export const SIDE_SAYS = text => `(document.querySelector('aside[aria-label="Workbench menu"]')?.innerText.replace(/\\s+/g, ' ').includes(${JSON.stringify(text)}) ?? false)`;
export const CONTEXT_COUNT = n => n === 0
  ? `!/\\d$/.test(${MENU_ENTRY('Context')}?.innerText.replace(/\\s+/g, ' ').trim() ?? '')`
  : `/^Context\\s+${n}$/.test(${MENU_ENTRY('Context')}?.innerText.replace(/\\s+/g, ' ').trim() ?? '')`;

/** Waits for a host-side condition with a user-scale deadline, never a fixed sleep. */
export async function waitUntil(check, label, patience = PATIENCE_MS) {
  const until = Date.now() + patience;
  while (!check()) {
    assert.ok(Date.now() < until, `Timed out after ${patience / 1000} s waiting for: ${label}`);
    await new Promise(resolve => setTimeout(resolve, 20));
  }
}

export async function searchFor(user, query, status) {
  await user.type(SEARCH_BOX, query);
  await user.key('Enter');
  if (status) await user.see(WORK_SAYS(status));
}

export async function addPassages(user, query, matches = ['Exporter']) {
  await searchFor(user, query);
  for (const [at, match] of matches.entries()) {
    await user.press(IN_ROW(match, '+ Add to context'));
    await user.see(CONTEXT_COUNT(at + 1));
  }
}

export async function previewAndSend(user, message) {
  await user.type(MESSAGE_BOX, message);
  await user.press(PANE_BUTTON('Preview outgoing turn'));
  await user.see(`${PANE_BUTTON('Send')}?.disabled === false`);
  await user.press(PANE_BUTTON('Send'));
}
