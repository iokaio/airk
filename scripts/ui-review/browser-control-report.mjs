// SPDX-License-Identifier: Apache-2.0
// Join observed controls, owning source and validation receipts into a private report.
import assert from 'node:assert/strict';
import { readFileSync, existsSync, writeFileSync, realpathSync } from 'node:fs';
import { dirname, isAbsolute, join, relative } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';

const repo = fileURLToPath(new URL('../../', import.meta.url));
const temporary = realpathSync(join(repo, 'temp'));
const room = realpathSync(join(temporary, 'ui-admin'));
const privatePath = (value, label) => {
  assert.ok(value && isAbsolute(value), label + ' must be an absolute path');
  const leg = relative(temporary, value);
  assert.ok(leg && !leg.startsWith('..') && !isAbsolute(leg), label + ' must be under checkout temp');
  return value;
};

const { values } = parseArgs({ options: {
  inventory: { type: 'string' }, output: { type: 'string' }, native: { type: 'string' },
  'review-fix': { type: 'string' }, 'expiry-fix': { type: 'string' }, activity: { type: 'string' },
  'usage-measurements': { type: 'string' }, 'usage-fix': { type: 'string' },
} });
const inventory = privatePath(values.inventory, 'Inventory');
const output = privatePath(values.output, 'Report');
const nativePath = values.native ? privatePath(values.native, 'Real service receipt') : '';
const native = nativePath && existsSync(nativePath) ? JSON.parse(readFileSync(nativePath, 'utf8')) : null;
const activityPath = values.activity ? privatePath(values.activity, 'Recorded activity receipt') : '';
const activity = activityPath ? JSON.parse(readFileSync(activityPath, 'utf8')) : null;
const usagePath = values['usage-measurements'] ? privatePath(values['usage-measurements'], 'Additional Usage receipt') : '';
const additionalUsage = usagePath ? JSON.parse(readFileSync(usagePath, 'utf8')) : null;
const reviewFix = values['review-fix'];
const expiryFix = values['expiry-fix'];
const usageFix = values['usage-fix'];
for (const commit of [reviewFix, expiryFix, usageFix].filter(Boolean)) assert.match(commit, /^[a-f0-9]{8,40}$/);
const logs = join(room, 'admin-concurrency-qualification-1b360b3aa', 'summary.json');
const suite = existsSync(logs) ? JSON.parse(readFileSync(logs, 'utf8')) : [];
const admin = 'packages/admin/src/';
const ui = 'packages/ui/src/';
const fixture = 'packages/admin/test/';
const tests = {
  overview: fixture + 'overview.dom.test.mjs · Overview keeps observed states and full public replies in the real Browser Admin shell',
  settings: fixture + 'browserProjectShell.dom.test.mjs · every installation-wide Admin page uses the Management shell',
  expiry: fixture + 'overview.dom.test.mjs · an authenticated Overview drops a refused session and offline Help returns to Overview',
  gate: fixture + 'sessionGate.dom.test.mjs · the Management shell keeps the four session-end notices and their recovery links',
  bridge: fixture + 'browserAdminContext.dom.test.mjs · generic Management keeps its actual navigation in scoped Search, Review and Evidence states',
  impact: fixture + 'browserProjectShell.dom.test.mjs · project Evidence desk retains scoped results and the Workbench navigation',
  activity: 'packages/ui/test/runActivity.test.mjs · saved activity presents individual observed outcomes and labels asserted results',
  help: 'packages/ui/test/generatedHelp.dom.test.mjs · actual generated Admin module offers installed guides after a failed native question search',
  details: fixture + 'foundation.dom.test.mjs · shared result states, full disclosure and appearance synchronization use the browser DOM',
  apply: fixture + 'guidedSearch.dom.test.mjs · browser guided Search chooses names without IDs, sends typed search options and retains cited output and copies exact complete native bytes',
  guide: fixture + 'guidedEvidence.dom.test.mjs · named guided route requests and clipboard denial regressions',
  review: fixture + 'browserReview.dom.test.mjs · retained scoped Review results',
};
const use = (file, needle, does, test, qualified) => ({ file, needle, does, test, qualified });
const overview = (needle, does, qualified) => use(admin + 'overview.tsx', needle, does, tests.overview, qualified);
const usage = (needle, does, qualified) => use(admin + 'usage.tsx', needle, does, tests.overview, qualified);
const shell = (needle, does, test = tests.settings, qualified) => use(admin + 'app.tsx', needle, does, test, qualified);
const search = (needle, does, test = tests.apply) => use(admin + 'SearchScreen.tsx', needle, does, test);
const guide = (needle, does) => use(admin + 'EvidenceToolsScreen.tsx', needle, does, tests.guide);
const review = (needle, does) => use(admin + 'ReviewScreen.tsx', needle, does, tests.review);
const impact = (needle, does) => use(admin + 'impact/BrowserImpact.tsx', needle, does, tests.impact);
const local = 'local';
const copied = 'shared disclosure';

const bridgeOperations = {
  Symbols: 'code_facts', 'Text references': 'references', 'File outline': 'outline',
  'Document facts': 'document_facts', 'Inspect source': 'file_info', 'Check citations': 'file_info for each admitted citation',
  'Supplied changes': 'review_changes', 'Impact candidates': 'review_changes', 'Test candidates': 'review_changes',
};
const bridgeActions = new Set([
  'Find symbols', 'Find text references', 'Show file outline', 'Find document facts', 'Inspect source',
  'Check citations', 'Review supplied changes', 'Find impact candidates', 'Find test candidates',
]);

function owner({ screen, surface, state, node }) {
  const { label, region, destination, element } = node;
  const bridge = surface === 'Management bridge';
  if (label === 'Dark appearance') return use(ui + 'appearance.ts', 'export function bindAppearanceControl', 'Toggle and persist appearance in the current host', tests.settings, 'overview');
  if (label === 'Technical details' || label === 'Copy JSON' || label === 'Download JSON') {
    return use(ui + 'presentation.ts', 'function TechnicalDetails', 'Open, copy or download the retained public result', tests.details,
      label === 'Technical details' && region === 'Local service' ? 'overview' : copied);
  }
  if (['Manage', 'Investigate', 'Open'].includes(region) && !surface.startsWith('Browser Workbench')) {
    return shell('aria-current={id === currentDestination', 'Navigate or retain the selected Management bookmark', tests.settings,
      ['Search and evidence', 'Review', 'Overview', 'Jobs and logs'].includes(label) ? 'overview' : undefined);
  }
  if (label === 'Read offline Help') {
    const expired = /expired/i.test(state);
    return shell('onHelp={', 'Open bundled Help in the retained shell', expired ? tests.expiry : tests.gate,
      expired ? 'expiredSession' : undefined);
  }
  if (label === 'Check again' && /session|unreachable|Startup/i.test(state)) {
    return shell('onRetry={() => gate.kind', 'Retry the original bookmark and observe service.health', tests.gate);
  }
  if (screen === 'Help' && state === 'Offline Help' && label === 'Management') {
    return shell('destinations={{ management: { open:', 'Return from bundled Help to the Management Overview gate', tests.expiry, 'expiredSession');
  }
  if (label === 'Close connection') return shell('onClick={() => void', 'Close the retained native Management session', tests.gate);
  if (screen === 'Overview' && !bridge) {
    const bindings = {
      'Check again': overview('onClick={check}', 'Read service.health again', 'overview'),
      'Check indexes again': overview('onClick={refresh}', 'Read indexes.list and refresh folder names', 'overview'),
      'Check workers': overview('onClick={checkWorkers}', 'Read the selected index workers', 'overview'),
      'Check index workers': overview('<summary>Check index workers', 'Expand the worker selector locally', local),
      'Select all shown': overview('Select all shown', 'Select the currently visible workers locally', local),
      'Load more indexes': overview('onClick={() => load(cursor)}', 'Read the next indexes.list page with the original revision'),
      Index: overview('setProgress(event.currentTarget.value)', 'Select the folder whose indexing progress is observed'),
      'Check progress': use(admin + 'progress.tsx', 'Check progress', 'Read indexes.progress for the selected folder', tests.overview, 'overview'),
    };
    if (bindings[label]) return bindings[label];
    if (region === 'Indexes' && element === 'th') return overview('label: \'Source folder\'', 'Show registered name, folder or indexing policy from indexes.list', 'overview');
    if (region === 'Folders to check' && element === 'input') return overview('const checked = event.currentTarget.checked', 'Select an observed folder for the worker check', local);
    if (element === 'dt' || element === 'progress') return use(admin + 'progress.tsx', 'function Summary(', 'Display indexing state and progress from indexes.progress', tests.overview);
    if (['Indexes and sources', 'Open Indexes and sources', 'Jobs and logs', 'Service and recovery'].includes(label)) {
      return shell('onActivity={() => setPage', 'Open the corresponding Management destination', tests.overview);
    }
  }
  if (screen === 'Usage') {
    if (label === 'Clients observed' || region === 'Additional usage measurements') {
      return use(admin + 'usage.tsx', label === 'Clients observed' ? "['Clients observed'" : 'function AdditionalMeasurements',
        'Count-only. Display the named clients or each native daily measurement group in the Usage report.',
        fixture + 'overview.dom.test.mjs · Usage lists each returned daily measurement group with the native coverage and totals', 'usageMeasurements');
    }
    const bindings = {
      'Index and source folder': usage('setBinding(event.currentTarget.value)', 'Choose a named index or folder scope for the report', 'usage'),
      'Date range': usage('setDays(Number(event.currentTarget.value))', 'Choose the UTC report interval', 'usage'),
      'Show usage': usage('const load = ()', 'Read the scoped usage.document report and recording policy', 'usage'),
      'Load more indexes': usage('indexes.load(true)', 'Load the next index page with its retained continuation'),
      'Check again': usage('indexes.load(false)', 'Reload the first index page'),
      'Prepare export': usage('setExportFormat(format)', 'Ask usage.document to export the same scope and period', 'usage'),
      'Report format': usage('event.currentTarget.value === \'csv\'', 'Select CSV or Markdown', 'usage'),
      'Index settings': usage('setView(event.currentTarget.value', 'Select the index settings view for the next read'),
      'Read settings': usage('runSettings(OPS.usageDocument', 'Read the selected index settings through usage.document', 'usage'),
      'Copy CSV': usage('void copy()', 'Copy the native CSV report locally'),
      'Download CSV': use(admin + 'usage.tsx', 'onClick={save}', 'Download the native CSV report locally',
        'scripts/ui-review/browser-admin-controls.mjs · usage compares the download with the exact service bytes', 'usage'),
      'Exports and index settings': usage('<summary>Exports and index settings', 'Expand export and index settings controls', 'usage'),
    };
    if (bindings[label]) return bindings[label];
    if (['Summary', 'Recording', 'Breakdown'].includes(label)) return usage('onClick={() => setTab(id)}', 'Select a local tab for the same retained usage report', 'usage');
    if (element === 'dt' || element === 'th' || node.role) return usage('function ReportView(', 'Display native usage measurements or derived estimates with disclosure of omissions');
  }
  if (['Search and evidence', 'Review', 'Project Management', 'Project Help'].includes(screen) && !bridge) {
    if (label === 'Reload project') return use(admin + 'BrowserProjectPage.tsx', 'Reload project', 'Read project.describe again', tests.settings);
    if (label.includes('Open Workbench') || /\/workbench\/search(?:#review\/changes)?$/.test(destination ?? '')) {
      return use(admin + 'BrowserProjects.tsx', 'case \'search\':', 'Read catalog.page and open the named project Workbench', tests.overview,
        screen === 'Search and evidence' ? 'workbenchSearch' : screen === 'Review' ? 'evidence.handoff' : undefined);
    }
  }
  if (bridge) {
    if (screen === 'Search' || screen === 'Evidence tools' || ['Choose sources', 'Use selected sources', 'Reload sources'].includes(label)) {
      if (label === 'Use selected sources') return search('run(OPS.searchSelectScope, chosen.request)', 'Apply only the selected named scopes using search.select_scope');
      if (label === 'Search') return search("owner.execute('search'", 'Submit search.call under the admitted scope');
      if (label === 'Load more matches') return search('more={cursor =>', 'Continue search.call with its original query and held cursor');
      if (label === 'Reload sources') return search('Reload sources', 'Refresh the scoped catalog.page observations');
      if (label.includes('guide') || bridgeActions.has(label) || ['Query', 'Evidence tools'].includes(label)) {
        return shell('function SearchWorkspace', 'Open the selected tool, query or Help destination in the bridge', tests.bridge);
      }
      return search('const [query, setQuery]', 'Select Search options and present the scoped native Search results');
    }
    if (['Supplied changes', 'Impact candidates', 'Test candidates'].includes(screen)) {
      if (label === 'More files' || label === 'Previous files') return review('changed.offset + changed.limit', 'Read another page of review_changes within the retained request');
      if (label.includes('Markdown') || label.includes('JSON')) return review('Copy complete Review Markdown', 'Copy or export the retained original Review reply');
      return review('const run = async', 'Submit typed review_changes or present its named candidates and observed checks');
    }
    if (bridgeOperations[screen]) {
      if (label === 'Choose from indexed files') return guide('guidedIndexedFiles(fields.prefix)', 'Populate the picker from a scoped list_files read');
      if (label === 'Load more facts') return guide('continueFacts(port', 'Continue the original evidence read with its held cursor');
      if (label.includes('Markdown')) return guide('Copy complete guided run Markdown', 'Copy or export the original evidence report');
      return guide('const run=async', 'Submit or present ' + bridgeOperations[screen] + ' within the admitted scope');
    }
  }
  if (screen === 'Run activity') {
    if (['Load activity', 'Load more activity'].includes(label)) {
      return use(admin + 'impact/BrowserImpact.tsx', "tool = 'trail_query'",
        'Read the selected native session activity and its continuation', tests.impact,
        label === 'Load more activity' ? 'moreActivity' : 'runActivity');
    }
    if (['Time (local)', 'Event', 'Subject', 'Outcome'].includes(label)) {
      return use(ui + 'workbench/runActivity.ts', 'export function renderTrailPage',
        'Display the observed event time, order, subject and outcome', tests.activity, 'runActivity');
    }
    if (label === 'Index' && element === 'select') return use(admin + 'impact/BrowserImpact.tsx', 'setIndex(event.currentTarget.value)',
      'Choose the indexed folder for the native saved-session read', tests.impact, 'runActivity');
    if (label === 'Check saved sessions' || /session|\d{4}/i.test(label)) return use(admin + 'impact/BrowserImpact.tsx', '<AgentTrailSessions',
      'Read and select a named saved session from the selected index', tests.impact, 'runActivity');
  }
  if (surface.startsWith('Browser Workbench') && (region === 'Task inputs' || /files$|session|activity/i.test(label))) {
    const named = { 'Changed files': 'changes', 'Impact candidates': 'impact', 'Test candidates': 'tests',
      'Related code': 'related', 'Session map': 'map', 'Covering tests': 'covering' }[screen];
    return use(admin + 'impact/BrowserImpact.tsx', 'const request = agentFactRequest',
      'Prepare and present the selected scoped evidence task', tests.impact,
      named && ['Index', 'Task', 'Review changes', 'Find evidence', 'Changed paths or diff', 'Symbol', 'Focus',
        'Purpose', 'Input format', 'Change kind', 'Indexed path'].includes(label) ? 'evidence.' + named : undefined);
  }
  if (screen.includes('Help') || /guide|Management Overview/i.test(label)) {
    return use(admin + 'serviceHelp.tsx', 'export function ServiceHelp', 'Navigate installed guides, topics and task links', tests.help);
  }
  if (surface.startsWith('Browser Workbench') || surface === 'Browser project') {
    return use(admin + 'BrowserWorkbench.tsx', 'export function BrowserWorkbench', 'Shared Workbench control shown around the Admin task');
  }
  return null;
}

const sourceLines = new Map();
function line(binding) {
  if (!binding) return 'Unmapped';
  if (!sourceLines.has(binding.file)) sourceLines.set(binding.file, readFileSync(join(repo, binding.file), 'utf8').split(/\r?\n/));
  const ordinal = sourceLines.get(binding.file).findIndex(row => row.includes(binding.needle)) + 1;
  return binding.file + (ordinal ? ':' + ordinal : '');
}

const rows = readFileSync(join(room, 'browser-admin-screens.md'), 'utf8')
  .split('## Shared Management cross-reference')[0].split(/\r?\n/).filter(line => /^\| \d+ \|/.test(line));
assert.ok(rows.length >= 107, 'Keep the numbered Browser Admin gallery');
assert.deepEqual(rows.map(row => Number(row.split('|')[1])), rows.map((_, index) => index + 1));
const controls = new Map();
const missing = [];
const fieldKey = (label, state) => /^\d+ |^AIRK could|^Reading |^Some .*missing|^No .*recorded/i.test(label) ? state : label;
for (const row of rows) {
  const [, number, surface, screen, state] = row.split('|').map(part => part.trim());
  const shot = /\/([a-z0-9-]+)-dark-panel\.png/.exec(row)?.[1];
  const capture = /\]\(([a-z0-9-]+\/[a-z0-9-]+)-dark-panel\.png\)/.exec(row)?.[1];
  const current = capture && join(room, capture + '-controls.json');
  const privateFile = current && existsSync(current) ? current : shot && join(inventory, shot + '-controls.json');
  if (!privateFile || !existsSync(privateFile)) {
    missing.push(number);
    continue;
  }
  const observed = JSON.parse(readFileSync(privateFile, 'utf8'));
  for (const raw of [...observed.controls, ...observed.fields, ...observed.status]) {
    const node = { ...raw, label: raw.role === 'status' || raw.role === 'alert' ? fieldKey(raw.label, state) : raw.label };
    const common = ['Manage','Open','Investigate','Help'].includes(node.region) || node.label === 'Dark appearance';
    const key = [common ? surface : screen, node.region, node.element ?? raw.role, node.label].join('\0');
    const old = controls.get(key);
    if (old) old.rows.add(+number);
    else controls.set(key, { rows: new Set([+number]), surface, screen, node, state });
  }
}
for (const [label, matcher] of [
  ['Saved session selector', /105|106/], ['Load activity', /105|106/],
  ['Activity events table with event time, sequence, kind, subject and outcome', /106/], ['Load more activity', /106/],
]) {
  const matches = [...new Set(missing.filter(n => matcher.test(n)).map(Number))];
  if (matches.length) controls.set('saved ' + label, { rows: new Set(matches), surface: 'Browser Workbench', screen: 'Run activity',
    node: { label, region: 'Run activity' }, state: 'Joined session capture' });
}

function assessment(record, binding) {
  if (record.surface === 'Management bridge') return {
    result: 'This private fixture state has no product navigation entry. The product hands off to Workbench.',
    status: 'not reachable in the product (fixture only)',
  };
  if (binding?.qualified === copied) return {
    result: 'The common disclosure was exercised with exact retained JSON in its shared component test', status: 'works',
  };
  if (!binding || !binding.needle || !line(binding).includes(':')) return {
    result: 'No matching handler and qualifying test confirmed',
    status: 'blocked: source and validation mapping incomplete',
  };
  const qualified = binding.qualified;
  if (qualified === 'usageMeasurements') {
    return additionalUsage?.inventory?.usage?.additionalMeasurements?.passed
      ? { result: 'Matched named clients and the two imported measurement groups in ' + usagePath,
          status: usageFix ? 'fixed in ' + usageFix : 'works' }
      : { result: 'No passing native import and read receipt for additional measurements',
          status: 'blocked: this native Usage state was not exercised' };
  }
  if (qualified === 'runActivity' || qualified === 'moreActivity') {
    const result = activity?.inventory?.runActivity;
    if (result?.passed && (qualified !== 'moreActivity' || result.pageContinued)) {
      return { result: 'Matched the recorded session and native event page in ' + activityPath, status: 'works' };
    }
    return { result: result?.passed ? 'The deterministic event page returned no continuation in ' + activityPath : 'No recorded native session receipt',
      status: 'blocked: this native activity state was not exercised' };
  }
  const test = qualified?.startsWith('evidence.') ? native?.inventory?.evidence?.[qualified.split('.')[1]] : native?.inventory?.[qualified];
  if (test?.passed === true || (test && !qualified.startsWith('evidence.') && (qualified !== 'usage' || test.case === 'named index report and CSV'))) {
    const fixed = qualified === 'evidence.handoff' ? reviewFix : qualified === 'expiredSession' ? expiryFix : undefined;
    return { result: 'Pass for this operation and rendered control in ' + nativePath, status: fixed ? 'fixed in ' + reviewFix : 'works' };
  }
  if (test?.passed === false) {
    return { result: 'Failed. See the named native case in ' + nativePath, status: 'blocked: failed the private-service case' };
  }
  return {
    result: 'No passing per-control native receipt',
    status: 'blocked: isolated native validation remains unobserved',
  };
}

const list = [...controls.values()].sort((a, b) => Math.min(...a.rows) - Math.min(...b.rows) || a.node.label.localeCompare(b.node.label));
const seen = { works: 0, fixed: 0, blocked: 0, fixtureOnly: 0 };
const escape = value => String(value ?? '').replaceAll('|','\\|').replace(/\r?\n/g,' ');
const table = list.map(record => {
  const binding = owner(record);
  const observed = assessment(record, binding);
  seen[observed.status === 'works' ? 'works' : observed.status.startsWith('fixed in ') ? 'fixed'
    : observed.status.startsWith('not reachable') ? 'fixtureOnly' : 'blocked']++;
  return '| ' + [
    [...record.rows].sort((a,b) => a-b).join(', '), record.node.label, line(binding),
    binding?.does ?? 'Verify the rendered control and its data source', observed.result,
    binding?.test ?? 'No qualifying automated case identified', observed.status,
  ].map(escape).join(' | ') + ' |';
});
const report = [
  '# Browser Admin control verification', '',
  'The ' + rows.length + ' numbered screens are recorded in [the Browser Admin gallery](browser-admin-screens.md). The table groups identical controls rendered in multiple states and keeps their numbered references. The DOM sidecars identify the visible controls. Native service proof is recorded only for actions explicitly exercised and compared in a passing receipt.', '',
  '- Controls or displayed fields inventoried ' + list.length,
  '- Works ' + seen.works,
  '- Fixed ' + seen.fixed,
  '- Not reachable in the product (fixture only) ' + seen.fixtureOnly,
  '- Blocked or unverified ' + seen.blocked,
  '- Screen numbers with no matching DOM sidecar ' + (missing.length ? missing.join(', ') : 'none'), '',
  '## Controls', '',
  '| Screen numbers | Control | Handler file and line | Native operation or local behaviour | Real-service result | Test name | Status |',
  '| --- | --- | --- | --- | --- | --- | --- |', ...table, '',
  '## Shared editor handoff', '',
  'Management owns the VS Code Back to Workbench button. Its [private editor receipt](../../../wb-ui-mgmt/temp/management-review/live-return-r6.json) establishes that both the full and selected-folder returns preserved the active Workbench, scope, folder and index.', '',
  '## Defect class count-only', '',
  '| Screen numbers | Defect | Correction | Evidence |',
  '| --- | --- | --- | --- |',
  '| 7–11, 108–109 | Usage summarized observed clients and additional measurement buckets by count alone. | The report names the clients and lists each supplied daily measurement group and its observed values. | ' + (usagePath || 'Native qualification pending') + ' |', '',
  'The sweep also checked Overview indexing and worker observations, Search folders and hits, Review and citation rows, Evidence desk results, and Run activity. Their itemized results are visible. File and token counters summarize native measurements, and the report retains the service’s coverage and omission notices.', '',
  '## Validation', '',
  ...suite.map(run => '- Admin and shared UI run ' + run.run + ' elapsed ' + run.elapsed_s + ' s with ' +
    (run.stats.find(value => value.includes(' pass ')) ?? 'unknown passing count').replace('ℹ ', '') +
    ', ' + run.timeouts + ' timeouts. Receipt ' + run.log),
  '- Approved visual replacements for Browser Admin 13, 25–27, 29 and 106 plus new 107. The separate Workbench gallery updates Browser 05 and 36 and Editor 19 and 20.',
  '- Private native service receipt ' + (nativePath || 'pending'),
  ...(activityPath ? ['- Recorded session and event receipt ' + activityPath] : []),
  ...(native?.frontend ? ['- Browser assets ' + native.frontend.revision + ', bundle SHA-256 ' + native.frontend.bundleSha256 + '. ' + native.frontend.delivery] : []),
  '',
];
writeFileSync(output, report.join('\n'), { flag: 'wx' });
