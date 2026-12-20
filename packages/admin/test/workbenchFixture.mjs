// SPDX-License-Identifier: Apache-2.0
// The browser Workbench of one project with two indexes, and how a person finds its controls.
// A test passes `answer` for the replies that it changes or holds back.
import assert from 'node:assert/strict';
import { pageEvents } from '../../ui/test/browserCdp.mjs';
import { browserHarness } from '../../ui/test/browserHarness.mjs';
import { passages, project, respond, scopeIdentity } from '../../ui/test/fixtures/workbenchSearch.mjs';
import { adminBundle } from './adminBundle.mjs';
import { person } from './person.mjs';
import { projectShellFixture } from './projectShellFixture.mjs';

const files = await adminBundle();

export { passages } from '../../ui/test/fixtures/workbenchSearch.mjs';
export * from '../../ui/test/pageControls.mjs';

/** A page of the fixture catalog, at the revision and with the members of the project that a test described. */
export function catalogPage(body, described) {
  const reply = respond('catalog.page', body);
  if (!described || described.project_id !== project || described.catalog_revision === null) return reply;
  const { kind } = body.catalog_page.request;
  return { ...reply, page: { ...reply.page, revision: described.catalog_revision, items: kind !== 'memberships' ? reply.page.items
    : described.members.filter(member => member.roots.length).map(member => ({ kind: 'membership', value: { project_id: project, index_id: member.index_id,
      rules: member.roots.map(root => ({ at: { index_id: member.index_id, source_root_id: root.id, path: '' }, mode: 'subtree' })) } })) } };
}

/** `exchange` sees every request first. It can refuse one or answer it with a live view. */
export async function withWorkbench(path, exercise, answer = () => undefined, exchange) {
  // The catalog pages belong to the project as it was described last.
  let described;
  const fixture = await projectShellFixture(files, {
    exchange,
    scopedResult: async ({ operation, body }) => {
      const own = await answer(operation, body);
      if (own !== undefined) {
        if (operation === 'project.describe') described = own;
        return own;
      }
      if (operation === 'catalog.page') return catalogPage(body, described);
      if (operation === 'project.describe') described = undefined;
      if (operation === 'catalog.detail' && described?.catalog_revision) {
        const { detail } = respond(operation, body);
        return { detail: { ...detail, revision: described.catalog_revision } };
      }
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
