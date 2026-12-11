// SPDX-License-Identifier: Apache-2.0
// Record controls present in a settled page; this observes markup, not service behavior.
const interactive = [
  'a[href]', 'button', 'input:not([type=hidden])', 'select', 'textarea', 'summary',
  '[role=menuitem]', '[role=tab]', '[role=checkbox]', '[role=switch]', '[aria-keyshortcuts]',
].join(',');

export async function observeBrowserControls(browser) {
  return browser.evaluate(`(() => {
    const shown = node => {
      if (!node.getClientRects().length || node.closest('[hidden], [aria-hidden=true], [inert]')
          || getComputedStyle(node).visibility !== 'visible') return false;
      for (let parent = node.parentElement; parent; parent = parent.parentElement) {
        if (parent.matches('details:not([open])') && !parent.querySelector(':scope > summary')?.contains(node)) return false;
      }
      return true;
    };
    const text = value => (value ?? '').replace(/\\s+/g, ' ').trim();
    const labelText = item => {
      const copy = item.cloneNode(true);
      copy.querySelectorAll('input, select, textarea, button, [aria-hidden=true]').forEach(child => child.remove());
      return copy.textContent;
    };
    const label = node => text(node.getAttribute('aria-label') ||
      node.getAttribute('aria-labelledby')?.split(/\\s+/).map(id => document.getElementById(id)?.textContent).join(' ') ||
      Array.from(node.labels ?? []).map(labelText).join(' ') || node.innerText || node.title ||
      node.getAttribute('placeholder') || node.getAttribute('name') || node.tagName.toLowerCase());
    const region = node => {
      const area = node.closest('nav,fieldset,section,aside,form,header');
      if (!area) return '';
      return text(area.getAttribute('aria-label') ||
        document.getElementById(area.getAttribute('aria-labelledby'))?.textContent ||
        area.querySelector(':scope > :is(legend,h1,h2,h3,h4)')?.textContent);
    };
    const controls = [...document.querySelectorAll(${JSON.stringify(interactive)})].filter(shown).map(node => ({
      element: node.tagName.toLowerCase(), role: node.getAttribute('role') || node.type || null,
      label: label(node), region: region(node),
      available: !node.matches(':disabled,[aria-disabled=true]'),
      shortcut: node.getAttribute('aria-keyshortcuts'),
      destination: node instanceof HTMLAnchorElement ? (node.origin === location.origin ? node.pathname + node.hash : 'external') : undefined,
      options: node instanceof HTMLSelectElement ? [...node.options].map(option => label(option)) : undefined,
    }));
    const fields = [...document.querySelectorAll('main :is(th,dt,output,progress,[data-field])')].filter(shown).map(node => ({
      element: node.tagName.toLowerCase(),
      label: node.getAttribute('data-field') || node.getAttribute('aria-label') || label(node),
      region: region(node),
    }));
    const status = [...document.querySelectorAll('main :is([role=status],[role=alert])')].filter(shown).map(node => ({
      role: node.getAttribute('role'), region: region(node), label: label(node),
    }));
    return { path: location.pathname, navigation: [...document.querySelectorAll('nav [aria-current=page]')].filter(shown).map(label),
      headings: [...document.querySelectorAll('main h1')].filter(shown).map(label), controls, fields, status };
  })()`);
}
