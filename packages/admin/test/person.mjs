// SPDX-License-Identifier: Apache-2.0
// Uses a page as a person does: real pointer and key events at a human pace, on
// controls that are visible and enabled, and waits for what the page shows.
// A condition or control is a JavaScript expression that is evaluated on the page.
import assert from 'node:assert/strict';
import { pageEvents, redactBrowserAddresses } from '../../ui/test/browserCdp.mjs';

/** How long a person would wait for one result on a local page before calling it stuck. */
export const PATIENCE_MS = 15_000;
/** The gap between key presses, about twice as fast as a person types. It paces input and never stands for a wait. */
export const KEY_GAP_MS = 100;
const LOOK_MS = 40, MOVE_MS = 30;
const rest = ms => new Promise(resolve => setTimeout(resolve, ms));
const KEYS = { Tab: 9, Enter: 13, Escape: 27, ' ': 32, Home: 36, ArrowLeft: 37, ArrowUp: 38, ArrowRight: 39, ArrowDown: 40, Backspace: 8 };

/** `between` runs at each look, for a page whose replies the test itself carries. */
export function person(browser, { between = async () => {} } = {}) {
  let pointer = { x: 4, y: 4 };

  /** Waits until the expression gives a value that is not empty, and returns it. An error on the page counts as not yet. */
  async function see(expression, { patience = PATIENCE_MS } = {}) {
    const until = Date.now() + patience;
    let last;
    for (;;) {
      await between();
      // Another document can arrive during a look, which ends that look.
      last = await browser.evaluate(`(() => { try { const value = (${expression});
        return value instanceof Node ? { value: true } : { value: value ?? false };
      } catch (error) { return { error: String(error) }; } })()`).catch(error => ({ error: error.message }));
      if (last?.value) return last.value;
      if (Date.now() >= until) break;
      await rest(LOOK_MS);
    }
    // A page with no text says what it loaded and what the browser reported, so that a page that never started can be told from an empty one.
    const text = await browser.evaluate(`document.querySelector('main')?.innerText.slice(0, 1500) ?? ''`).catch(() => '');
    const page = text || await browser.evaluate(`[location.href, document.readyState, document.title,
      ...performance.getEntriesByType('resource').slice(0, 20).map(entry => entry.responseStatus + ' ' + entry.name)].join('\\n')`).catch(error => error.message) + '\n' + pageEvents(browser);
    assert.fail(redactBrowserAddresses(`After ${patience / 1000} s the page does not show: ${expression}\n${last?.error ?? 'It gave ' + JSON.stringify(last?.value)}\nThe page shows: ${page}`));
  }

  /** Where a person can press the control: shown, enabled, at rest and not covered. */
  const place = control => `(() => {
    const node = (${control});
    if (!node || !node.checkVisibility({ visibilityProperty: true }) || node.matches(':disabled') || node.getAttribute('aria-disabled') === 'true') return false;
    const at = () => { const { left, top, width, height } = node.getClientRects()[0] ?? {}; return { x: left + Math.min(width / 2, 40), y: top + height / 2, width, height }; };
    let spot = at();
    if (spot.y < 0 || spot.y > innerHeight || spot.x < 0 || spot.x > innerWidth) node.scrollIntoView({ block: 'center', inline: 'nearest' });
    let top = document.elementFromPoint((spot = at()).x, spot.y);
    if (top !== node && !node.contains(top) && !top?.closest('label')?.contains(node)) {
      // Something fixed, or the edge of a list that scrolls, can cover a control inside the window; a person scrolls it clear.
      node.scrollIntoView({ block: 'center', inline: 'nearest' });
      top = document.elementFromPoint((spot = at()).x, spot.y);
    }
    if (!spot.width || !(top === node || node.contains(top) || top?.closest('label')?.contains(node))) return false;
    return { x: spot.x, y: spot.y };
  })()`;

  async function press(control, options) {
    let spot = await see(place(control), options);
    for (;;) {
      for (const part of [0.5, 1]) {
        await browser.call('Input.dispatchMouseEvent', { type: 'mouseMoved', x: pointer.x + (spot.x - pointer.x) * part, y: pointer.y + (spot.y - pointer.y) * part });
        await rest(MOVE_MS);
      }
      pointer = spot;
      // A control that moved meanwhile is followed, not missed.
      spot = await see(place(control), options);
      if (Math.abs(spot.x - pointer.x) < 2 && Math.abs(spot.y - pointer.y) < 2) break;
    }
    const button = { ...pointer, button: 'left', clickCount: 1 };
    await browser.evaluate(`(() => {
      const node = (${control}), { top } = node.getBoundingClientRect();
      const seen = window.personPress = { node, top, clicked: false };
      // When the page moves under the pointer, the click goes to whatever holds both places.
      addEventListener('click', ({ target }) => { seen.clicked = node.contains(target) || !!target.closest?.('label')?.contains(node); }, { capture: true, once: true });
    })()`);
    await browser.call('Input.dispatchMouseEvent', { ...button, type: 'mousePressed', buttons: 1 });
    await rest(MOVE_MS);
    await browser.call('Input.dispatchMouseEvent', { ...button, type: 'mouseReleased' });
    // A press that missed is reported here, not as a missing result later. A click can also open another page.
    const missed = await browser.evaluate(`(() => {
      const { node, top, clicked } = window.personPress ?? { clicked: true };
      if (clicked) return null;
      const under = document.elementFromPoint(${pointer.x}, ${pointer.y});
      return { inPage: node.isConnected, disabled: node.matches(':disabled'), movedBy: Math.round(node.getBoundingClientRect().top - top),
        under: under?.outerHTML.slice(0, 200) };
    })()`).catch(() => null);
    if (missed !== null) assert.fail(redactBrowserAddresses(`The press did not click ${control}: ${JSON.stringify(missed)}`));
  }

  async function key(name, { modifiers = 0, commands } = {}) {
    const code = KEYS[name] ?? name.toUpperCase().charCodeAt(0), text = modifiers || name.length > 1 && name !== 'Enter' ? undefined : name === 'Enter' ? '\r' : name;
    const event = { key: name, code: KEYS[name] && name !== ' ' ? name : undefined, windowsVirtualKeyCode: code, modifiers };
    await browser.call('Input.dispatchKeyEvent', { ...event, type: text ? 'keyDown' : 'rawKeyDown', text, commands });
    await browser.call('Input.dispatchKeyEvent', { ...event, type: 'keyUp' });
    await rest(KEY_GAP_MS);
  }

  /** Presses the field, clears what it holds and types the value key by key. */
  async function type(field, value, options) {
    await press(field, options);
    await see(`document.activeElement === (${field})`, options);
    if (await browser.evaluate(`(${field}).value !== ''`)) {
      await key('a', { modifiers: 2, commands: ['selectAll'] });
      await key('Backspace');
    }
    for (const character of value) {
      await browser.call('Input.dispatchKeyEvent', { type: 'keyDown', key: character, text: character, unmodifiedText: character });
      await browser.call('Input.dispatchKeyEvent', { type: 'keyUp', key: character });
      await rest(KEY_GAP_MS);
    }
    await see(`(${field}).value === ${JSON.stringify(value)}`, options);
  }

  /** Moves to a value of a list with the arrow keys, as a keyboard user does. */
  async function choose(list, value, options) {
    await see(`(() => { const node = (${list}); return node?.checkVisibility() && !node.matches(':disabled') && [...node.options].some(option => option.value === ${JSON.stringify(value)} && !option.disabled); })()`, options);
    await browser.evaluate(`(${list}).focus()`);
    const left = `(() => { const node = (${list}), open = [...node.options].filter(option => !option.disabled);
      return open.findIndex(option => option.value === ${JSON.stringify(value)}) - open.indexOf(node.selectedOptions[0]); })()`;
    for (;;) {
      const before = await browser.evaluate(left);
      if (before === 0) return;
      await key(before > 0 ? 'ArrowDown' : 'ArrowUp');
      await see(`${left} !== ${before}`, options);
    }
  }

  /** Opens a list that acts at once on a choice, moves to the option with the arrow keys and takes it with Enter. */
  async function pick(list, value, options) {
    await see(`[...((${list})?.options ?? [])].some(option => option.value === ${JSON.stringify(value)} && !option.disabled)`, options);
    await press(list, options);
    const steps = await browser.evaluate(`(() => { const node = (${list}), open = [...node.options].filter(option => !option.disabled);
      return open.findIndex(option => option.value === ${JSON.stringify(value)}) - open.indexOf(node.selectedOptions[0]); })()`);
    for (let at = 0; at < Math.abs(steps); at++) await key(steps > 0 ? 'ArrowDown' : 'ArrowUp');
    await key('Enter');
  }

  /** Sets a check box, pressing it only when it has the other state. */
  async function check(box, wanted = true, options) {
    await see(`(${box})?.checkVisibility()`, options);
    if (await browser.evaluate(`(${box}).checked`) !== wanted) await press(box, options);
    await see(`(${box}).checked === ${wanted}`, options);
  }

  /** Opens a section with its own heading, if it is closed. */
  async function open(section, options) {
    await see(`(${section})?.checkVisibility()`, options);
    if (!await browser.evaluate(`(${section}).open`)) await press(`(${section}).querySelector('summary')`, options);
    await see(`(${section}).open`, options);
  }

  return { see, press, key, type, choose, pick, check, open };
}
