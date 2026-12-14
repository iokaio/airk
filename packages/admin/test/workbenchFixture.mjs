// SPDX-License-Identifier: Apache-2.0
// The browser Workbench of one project with two indexes, and how a person finds its controls.
// A test passes `answer` for the replies that it changes or holds back.
import assert from 'node:assert/strict';
import { pageEvents } from '../../ui/test/browserCdp.mjs';
import { browserHarness } from '../../ui/test/browserHarness.mjs';
import { indexes, project, respond, scopeIdentity } from '../../ui/test/fixtures/workbenchSearch.mjs';
import { adminBundle } from './adminBundle.mjs';
import { person } from './person.mjs';
import { projectShellFixture } from './projectShellFixture.mjs';

const files = await adminBundle();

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

/** Passages for the selected indexes, with an origin that the project's grant accepts. */
export function passages(operation, request) {
  const value = respond(operation, request);
  const body = value.result.structuredContent;
  body.ranking = request.selection.index_ids.map((id, position) => {
    const index = indexes.find(row => row.id === id);
    const member = body.members[position].result.structuredContent;
    member.scope_observation.members[0].source_root_ids = [index.rootId];
    member.scope_observation.members[0].memberships = [{ project_id: project }];
    return {
      index_id: id,
      result_pointer: '/members/' + position + '/result/structuredContent/hits/0',
      origin: {
        index_id: id,
        source_root_id: index.rootId,
        project_ids: [project],
        source_relative_path: member.hits[0].citation.path,
        publication_ref: { member: position },
      },
    };
  });
  value.result.content = [{ type: 'text', text: JSON.stringify(body) }];
  return value;
}

/** `exchange` sees every request first. It can refuse one or answer it with a live view. */
export async function withWorkbench(path, exercise, answer = () => undefined, exchange) {
  const fixture = await projectShellFixture(files, {
    exchange,
    scopedResult: async ({ operation, body }) => {
      const own = await answer(operation, body);
      if (own !== undefined) return own;
      // The project has two indexes, Exporter and Importer.
      if (['project.describe', 'catalog.detail', 'catalog.page', 'files.browse'].includes(operation)) return respond(operation, body);
      if (operation === 'workbench.capabilities') {
        return {
          status: 'capabilities',
          owner_generation: 'aa'.repeat(16),
          clients: [{
            adapter_id: 'codex',
            adapter_version: '1.0',
            available: true,
            executable: 'C:\\Tools\\codex.exe',
            destination: 'Codex · OpenAI',
            edit_modes: ['ask_before_editing', 'automatic', 'read_only'],
            write_root_enforced: false,
            status_label: 'Ready',
          }],
        };
      }
      if (operation === 'workbench.scoring_status') {
        return { scoring: { search_enabled: false, verification: 'not_installed', availability: 'not_installed' } };
      }
      if (operation === 'workbench.scope') {
        return {
          ...body,
          identity: '78'.repeat(32),
          selection: { owner: 'admin', scope_identity: scopeIdentity, catalog_revision: body.expected_catalog_revision },
        };
      }
      if (operation === 'search.call') {
        const tool = body.method?.tools_call?.tool;
        if (tool === 'airk_outline') {
          return { status: 'tool_result', result: { isError: true, structuredContent: { error: { code: 'not_available', message: 'No outline.' } }, content: [] } };
        }
        if (tool === 'airk_search') return passages(operation, body);
        if (tool === 'airk_find_code' || tool === 'airk_document_facts' || tool === 'airk_read_file' || tool === 'airk_query_scope') {
          return respond(operation, body);
        }
        if (tool === 'workbench_read_work_list') {
          return {
            status: 'tool_result',
            result: {
              isError: false,
              structuredContent: {
                schema: 'airk.workbench.read-work-list/2',
                result: { project_id: project, disclosure: 'titles_only', records: [], next_cursor: null },
              },
            },
          };
        }
        if (tool === 'workbench_trail_sessions') {
          return {
            status: 'tool_result',
            result: {
              isError: false,
              structuredContent: {
                schema: 'airk.workbench.trail-sessions/1',
                index_id: body.selection.index_ids[0],
                sessions: [],
                next_after: null,
                scan_limited: false,
              },
            },
          };
        }
      }
      return undefined;
    },
  });
  let browser;
  const violations = [];
  try {
    browser = await browserHarness((method, params) => {
      if (method === 'Runtime.bindingCalled' && params.name === 'reportViolation') violations.push(params.payload);
    });
    // Every page that opens from here on reports what its Content Security Policy refused.
    await browser.call('Runtime.enable');
    await browser.call('Runtime.addBinding', { name: 'reportViolation' });
    await browser.call('Page.addScriptToEvaluateOnNewDocument', { source: `addEventListener('securitypolicyviolation',
      event => reportViolation(event.violatedDirective + ' ' + event.blockedURI + ' ' + event.sourceFile + ':' + event.lineNumber));` });
    await browser.call('Emulation.setDeviceMetricsOverride', { width: 1280, height: 800, deviceScaleFactor: 1, mobile: false });
    // The browser answers a navigation that it gave up with a reason, and then keeps the empty page.
    const { errorText } = await browser.call('Page.navigate', { url: fixture.origin + path });
    assert.equal(errorText, undefined, `The page did not open: ${errorText}\n${pageEvents(browser)}`);
    await exercise({ browser, fixture, user: person(browser) });
    assert.deepEqual(violations, [], 'the page stays within its Content Security Policy');
  } finally {
    try { await browser?.close(); } finally { await fixture.close(); }
  }
}
