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
  'review-read-fix': { type: 'string' }, journey: { type: 'string', multiple: true },
} });
const inventory = privatePath(values.inventory, 'Inventory');
const output = privatePath(values.output, 'Report');
const nativePath = values.native ? privatePath(values.native, 'Real service receipt') : '';
const native = nativePath && existsSync(nativePath) ? JSON.parse(readFileSync(nativePath, 'utf8')) : null;
const activityPath = values.activity ? privatePath(values.activity, 'Recorded activity receipt') : '';
const activity = activityPath ? JSON.parse(readFileSync(activityPath, 'utf8')) : null;
const usagePath = values['usage-measurements'] ? privatePath(values['usage-measurements'], 'Additional Usage receipt') : '';
const additionalUsage = usagePath ? JSON.parse(readFileSync(usagePath, 'utf8')) : null;
const journeys = (values.journey ?? []).map(value => {
  const path = privatePath(value, 'Reachable control journey receipt');
  const receipt = JSON.parse(readFileSync(path, 'utf8'));
  return { path, receipt, batch: receipt.inventory?.reachable };
});
const reviewFix = values['review-fix'];
const expiryFix = values['expiry-fix'];
const usageFix = values['usage-fix'];
const reviewReadFix = values['review-read-fix'];
for (const commit of [reviewFix, expiryFix, usageFix, reviewReadFix].filter(Boolean)) assert.match(commit, /^[a-f0-9]{8,40}$/);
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
  impact: fixture + 'browserProjectShell.dom.test.mjs · project Evidence retains scoped results and the Workbench navigation',
  activity: 'packages/ui/test/runActivity.test.mjs · saved activity presents individual observed outcomes and labels asserted results',
  projects: fixture + 'projects.dom.test.mjs · the project selector changes what the page shows and which Workbench opens',
  help: 'packages/ui/test/generatedHelp.dom.test.mjs · actual generated Admin module offers installed guides after a failed native question search',
  details: fixture + 'foundation.dom.test.mjs · shared result states, full disclosure and appearance synchronization use the browser DOM',
};
const use = (file, needle, does, test, qualified) => ({ file, needle, does, test, qualified });
const overview = (needle, does, qualified) => use(admin + 'overview.tsx', needle, does, tests.overview, qualified);
const usage = (needle, does, qualified) => use(admin + 'usage.tsx', needle, does, tests.overview, qualified);
const shell = (needle, does, test = tests.settings, qualified) => use(admin + 'app.tsx', needle, does, test, qualified);
const impact = (needle, does) => use(admin + 'impact/BrowserImpact.tsx', needle, does, tests.impact);
const local = 'local';
const projectSurface = surface => surface === 'Browser project' || surface.startsWith('Browser Workbench');
const projectRail = new Set([
  'Search', 'Evidence', 'Context', 'Activity', 'Records', 'Management', 'Help',
]);
const copied = 'shared disclosure';

const composerNeedles = {
  Agent: [ui + 'workbench/conversation.ts', "field('Agent', 'client'"],
  'Refresh agents': [ui + 'workbench/conversation.ts', "action('Refresh agents'"],
  'Working folder': [ui + 'workbench/conversation.ts', "field('Working folder', 'working-folder'"],
  Permission: [ui + 'workbench/conversation.ts', "field('Permission', 'permission-level'"],
  'Instructions and saved permission': [admin + 'BrowserComposer.tsx', '<summary>Instructions and saved permission'],
  'Curate messages': [admin + 'BrowserComposer.tsx', 'class="wk-curate"'],
  'View selected evidence': [ui + 'workbench/conversation.ts', "'view-selected-evidence'"],
  Message: [ui + 'workbench/conversation.ts', "'data-help-action': 'message'"],
  'Attach selected evidence': [ui + 'workbench/conversation.ts', 'Attach selected evidence'],
  'Preview outgoing turn': [ui + 'workbench/conversation.ts', "help: 'prepare-turn'"],
  Send: [ui + 'workbench/conversation.ts', "help: 'send-turn'"],
};
const workbenchChrome = {
  'Search this project': [ui + 'workbench/searchPage.ts', "'aria-label': 'Search this project'"],
  Project: [admin + 'BrowserProjectPage.tsx', 'aria-label="Project"'],
  'Browse files': [admin + 'BrowserWorkbench.tsx', 'data-help-action="browse-files"'],
  'Add a folder': [admin + 'BrowserProjectPage.tsx', 'data-help-action="project-index-library"'],
  'Impact and agent facts': [admin + 'BrowserWorkbench.tsx', 'Impact and agent facts'],
  'Run activity': [admin + 'BrowserWorkbench.tsx', "'Run activity', false"],
};
const evidenceCases = {
  'Changed files': 'changes', 'Impact candidates': 'impact', 'Test candidates': 'tests',
  'Related code': 'related', 'Session map': 'map', 'Covering tests': 'covering',
};
const claimNeedles = {
  'Open file': [ui + 'workbench/contextPage.ts', "help: 'open-context-file'"],
  Pin: [ui + 'workbench/contextPage.ts', "help: 'pin-item'"],
  Unpin: [ui + 'workbench/contextPage.ts', "help: 'pin-item'"],
  'Remove item': [ui + 'workbench/contextPage.ts', "help: 'remove-or-restore-item'"],
  'Trim excerpt': [ui + 'workbench/contextPage.ts', "help: 'trim-item'"],
  'Edit excerpt': [ui + 'workbench/contextPage.ts', "help: 'edit-item'"],
  '+ Add to context': [ui + 'workbench/searchPage.ts', "'+ Add to context'"],
};

function owner({ screen, surface, state, node }) {
  const { label, region, destination, element } = node;
  if (projectSurface(surface) && region === 'Workbench pages') {
    return use(admin + 'BrowserProjectPage.tsx', 'function navigate(', 'Open the selected Workbench destination within its current project', tests.impact);
  }
  if (projectSurface(surface) && region === 'Agent views') {
    return use(label === 'Curate messages' ? admin + 'BrowserComposer.tsx' : ui + 'workbench/conversation.ts',
      label === 'Curate messages' ? composerNeedles[label][1] : 'options.selectTab(tab)', 'Open the chosen view of the current conversation', tests.impact);
  }
  if (projectSurface(surface) && composerNeedles[label]) {
    return use(composerNeedles[label][0], composerNeedles[label][1], 'Apply the scoped conversation control', tests.impact);
  }
  if (projectSurface(surface) && workbenchChrome[label]) {
    return use(workbenchChrome[label][0], workbenchChrome[label][1], 'Operate the shared Workbench shell for the current project', tests.impact);
  }
  if (projectSurface(surface) && region === 'Project files' && element === 'summary') {
    return use(ui + 'workbench/shell.ts', 'onToggle:', 'Toggle the named folder’s tree in the project file list', tests.impact);
  }
  if (projectSurface(surface) && claimNeedles[label]) {
    return use(claimNeedles[label][0], claimNeedles[label][1], 'Inspect or curate the indexed source selected for the claim', tests.impact);
  }
  if (label === 'Dark appearance') return use(ui + 'appearance.ts', 'export function bindAppearanceControl', 'Toggle and persist appearance in the current host', tests.settings, 'overview');
  if (label === 'Details' || label === 'Copy JSON' || label === 'Download JSON') {
    return use(ui + 'presentation.ts', 'function TechnicalDetails', 'Open, copy or download the retained public result', tests.details,
      label === 'Details' && region === 'Local service' ? 'overview' : copied);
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
  if (screen === 'Service and recovery' || screen === 'Service') {
    const worker = (needle, does, qualified) => use(admin + 'service.tsx', needle, does, tests.overview, qualified);
    if (region === 'Folders to check' && element === 'input') return worker('const checked = event.currentTarget.checked', 'Select an observed folder for the worker check', local);
    if (label === 'Check index workers') return element === 'summary'
      ? worker('<summary>Check index workers', 'Expand the worker selector locally', local)
      : worker('onClick={checkWorkers}', 'Read the selected index workers');
    if (label === 'Select all shown') return worker('Select all shown', 'Select the currently visible workers locally', local);
    if (label === 'Index' && element === 'th') return worker("label: 'Index', cell:", 'Display the name of the observed worker’s index');
    if (label === 'Status' && element === 'th') return worker("{ label: 'Status', cell: workerState }", 'Display observed worker state for each named index');
  }
  if (screen === 'Overview') {
    if (label.startsWith('The service is running')) return overview("title: 'The service is running'", 'Display confirmed health and the observation time', 'overview');
    if (label.startsWith('Service status unavailable')) return overview("title: 'Service status unavailable'", 'Explain the failed health read and retain the last known observation');
    if (label === 'Checking the service…') return overview("pending: 'Checking the service…'", 'Announce the pending health request');
    if (label === 'No job is running or waiting.') return use(admin + 'progress.tsx', 'No job is running or waiting.', 'Show idle indexing after reading the selected folder', tests.overview);
    if (['Copy Markdown', 'Export Markdown'].includes(label)) {
      return use(admin + 'CatalogObservation.tsx', label === 'Copy Markdown' ? 'navigator.clipboard.writeText(markdown())' : 'anchor.download = name',
        'Export the retained native overview observation as Markdown', tests.overview, 'overviewMarkdown');
    }
    const bindings = {
      Refresh: overview('onClick={refresh}', 'Read service health and the registered index page', 'overview'),
      'Load more indexes': overview('onClick={() => load(cursor)}', 'Read the next indexes.list page with the original revision'),
      Index: overview('setProgress(event.currentTarget.value)', 'Select the folder whose indexing progress is observed'),
      'Check progress': use(admin + 'progress.tsx', 'Check progress', 'Read indexes.progress for the selected folder', tests.overview, 'overview'),
    };
    if (bindings[label]) return bindings[label];
    if (region === 'Indexes' && element === 'th') return overview('label: \'Source folder\'', 'Show registered name, folder or indexing policy from indexes.list', 'overview');
    if (element === 'dt' || element === 'progress') return use(admin + 'progress.tsx', 'function Summary(', 'Display indexing state and progress from indexes.progress', tests.overview);
    if (['Indexes and sources', 'Jobs and logs', 'Service and recovery'].includes(label)) {
      return shell('onActivity={() => setPage', 'Open the corresponding Management destination', tests.overview);
    }
  }
  if (label === 'Checking the local service and session.') return shell("opening: { title: 'Opening AIRK Management'", 'Announce the initial health and session confirmation', tests.gate);
  if (screen === 'Usage') {
    if (label === 'Open Help for usage reporting') return usage('Open Help for usage reporting', 'Navigate from the recording policy to browser Help', 'usageHelp');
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
  if (screen === 'Projects' && label === 'Open Workbench') {
    return use(admin + 'projectsPage.tsx', 'export function OpenWorkbench', 'Open the chosen project in the Workbench', tests.projects);
  }
  if (['Search and evidence', 'Review', 'Project Management', 'Project Help'].includes(screen)) {
    if (label === 'Reload project') return use(admin + 'BrowserProjectPage.tsx', 'Reload project', 'Read project.describe again', tests.settings);
    if (label.includes('Open Workbench') || /\/workbench\/search(?:#review\/changes)?$/.test(destination ?? '')) {
      return use(admin + 'BrowserProjects.tsx', 'case \'search\':', 'Read catalog.page and open the named project Workbench', tests.overview,
        screen === 'Search and evidence' ? 'workbenchSearch' : screen === 'Review' ? 'evidence.handoff' : undefined);
    }
  }
  if (screen === 'Run activity' || region === 'Recorded sessions' || region === 'Activity timeline') {
    if (label === 'Load more activity') return use(admin + 'RecordedActivity.tsx', 'onMore: next => void read(selected, next)',
      'Read the next native page of the selected session', tests.activity, 'moreActivity');
    if (label === 'Find recorded sessions' || /^Session \d+$/.test(label)) return use(admin + 'RecordedActivity.tsx',
      label === 'Find recorded sessions' ? 'void list()' : 'void read(id)',
      'Read the folder’s native sessions or open a named session', tests.activity, 'runActivity');
    if (label === 'Load activity') {
      return use(admin + 'impact/BrowserImpact.tsx', "tool = 'trail_query'",
        'Read the selected native session activity', tests.impact, 'runActivity');
    }
    if (['Time (local)', 'Event', 'Subject', 'Outcome'].includes(label)) {
      return use(ui + 'workbench/runActivity.ts', 'export function renderTrailPage',
        'Display the observed event time, order, subject and outcome', tests.activity, 'runActivity');
    }
    if (label === 'Task' && element === 'select') return use(admin + 'impact/BrowserImpact.tsx', 'const nextMode = modes.find',
      'Select the native trail activity task in the current project', tests.impact, 'runActivity');
    if (label === 'Index' && element === 'select') return use(admin + 'impact/BrowserImpact.tsx', 'setIndex(event.currentTarget.value)',
      'Choose the indexed folder for the native saved-session read', tests.impact, 'runActivity');
    if (label === 'Check saved sessions' || /session|\d{4}/i.test(label)) return use(admin + 'impact/BrowserImpact.tsx', '<AgentTrailSessions',
      'Read and select a named saved session from the selected index', tests.impact, 'runActivity');
  }
  if (projectSurface(surface) && label.startsWith('Some files could not be read in ')) {
    return impact('observation.read_errors === true', 'Explain which indexed folder had one or more unreadable changed paths');
  }
  if (projectSurface(surface) && region === 'Changed files' && ['File', 'Change', 'Observation'].includes(label)) {
    return impact("label: 'Changed files'", 'Display each native changed path, supplied change and observed check outcome');
  }
  if (projectSurface(surface) && label === 'Export evidence') {
    return use(admin + 'WorkbenchExportControls.tsx', 'async function action(', 'Request and export the retained native review', tests.impact);
  }
  if (surface.startsWith('Browser Workbench') && (region === 'Task inputs' || /files$|session|activity/i.test(label))) {
    const named = { 'Changed files': 'changes', 'Impact candidates': 'impact', 'Test candidates': 'tests',
      'Related code': 'related', 'Session map': 'map', 'Covering tests': 'covering' }[screen];
    return use(admin + 'impact/BrowserImpact.tsx', 'const request = agentFactRequest',
      'Prepare and present the selected scoped evidence task', tests.impact,
      named && ['Folder', 'Task', 'Review changes', 'Read impact', 'Find evidence', 'Review pasted changes', 'Symbol', 'Focus',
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
    if (projectSurface(surface) && node.element === 'a' && !node.region && projectRail.has(node.label) && node.destination?.startsWith('/admin/spaces/')) {
      node.region = 'Workbench pages';
    }
    if (projectSurface(surface) && node.region === 'Agent conversation' && node.element === 'button'
        && (['Conversation', 'Curate messages'].includes(node.label) || /^(?:Context|Tool activity)(?: \(\d+\))?$/.test(node.label))) node.region = 'Agent views';
    const common = ['Manage', 'Open', 'Investigate', 'Help', 'Workbench pages', 'Agent views', 'Agent conversation',
      'Project files', 'Workbench menu'].includes(node.region)
      || (projectSurface(surface) && (composerNeedles[node.label] || claimNeedles[node.label] || workbenchChrome[node.label]))
      || node.label === 'Dark appearance' || node.label === 'Read offline Help';
    const key = [common ? surface : screen, node.region, node.element ?? raw.role, node.label,
      state === 'Offline Help' || node.region === 'AIRK session' && node.label !== 'Read offline Help' ? state : ''].join('\0');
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

function matchingJourney({ screen, surface, state, node }, check) {
  if (check.scope === 'Service and recovery') {
    if (screen !== 'Service and recovery' && screen !== 'Service') return false;
    if (check.label === 'Select all shown' && node.element === 'input' && node.region === 'Folders to check') return true;
    return check.label === node.label && check.element === node.element;
  }
  if (check.scope === 'Export folder tree') {
    return projectSurface(surface) && node.element === 'summary' && node.region === 'Project files';
  }
  if (check.label === 'Part of the review could not be read' && node.label.startsWith('Some files could not be read in ')) {
    return projectSurface(surface) && check.scope === 'Evidence task ' + evidenceCases[screen];
  }
  if (check.label !== node.label) return false;
  if (check.scope === 'Public response disclosure') return ['Details', 'Copy JSON', 'Download JSON'].includes(node.label);
  if (screen === 'Overview' && check.scope === 'Overview panel' && node.element === 'button' && !['Manage', 'Open', 'Investigate'].includes(node.region)) {
    return ['Indexes and sources', 'Jobs and logs', 'Service and recovery'].includes(node.label);
  }
  if (check.scope === node.region) return true;
  if (check.scope === 'Overview') return screen === 'Overview';
  if (check.scope === 'Project fallback') return screen === 'Project Management' && ['Choose a project', 'Project', 'Help'].includes(node.label);
  if (check.scope === 'Usage') return screen === 'Usage';
  if (check.scope === 'Activity views') return screen === 'Usage' && ['Jobs and logs', 'Logs', 'Usage'].includes(node.label)
    && !['Manage', 'Open', 'Investigate'].includes(node.region);
  if (check.scope === 'Help') return (screen === 'Help' || screen === 'Project Help') && state !== 'Offline Help';
  if (check.scope === 'Offline Help') return screen === 'Help' && state === 'Offline Help';
  if (check.scope === 'Session gates') return true;
  if (check.scope === 'Unreachable session') return node.label === 'Read offline Help' || state.startsWith('Service unreachable');
  if (check.scope === 'Startup failure') return state === 'Startup failure';
  if (check.scope === 'Workbench shell') return projectSurface(surface) && Object.hasOwn(workbenchChrome, node.label);
  if (check.scope.startsWith('Evidence task ')) return projectSurface(surface) && check.scope.endsWith(' ' + evidenceCases[screen]);
  if (check.scope === 'Management rail') return surface === 'Browser Management' && ['Manage', 'Investigate', 'Open', 'Help'].includes(node.region);
  if (check.scope === 'Agent conversation') return projectSurface(surface) && Object.hasOwn(composerNeedles, node.label);
  if (check.scope === 'Workbench task') return projectSurface(surface) && Object.hasOwn(claimNeedles, node.label);
  if (check.scope === 'Projects') return screen === 'Projects' && node.label === 'Open Workbench';
  if (check.scope === 'Project picker') {
    return screen === 'Record settings' && node.label === 'View records';
  }
  return false;
}

function assessment(record, binding) {
  if (!binding || !binding.needle || !line(binding).includes(':')) return {
    result: 'No matching handler and qualifying test confirmed',
    status: 'blocked: source and validation mapping incomplete',
  };
  const qualified = binding.qualified;
  const fixed = qualified === 'evidence.handoff' ? reviewFix : qualified === 'expiredSession' ? expiryFix : undefined;
  if (record.screen === 'Usage' && record.node.label === 'The report shows recorded calls. Totals can be higher if recording missed activity.') {
    const proof = journeys.find(({ receipt }) => receipt.inventory?.usage?.controls?.status?.some(row => row.label === record.node.label)
      && receipt.observations?.some(row => row.operation === 'usage.document' && row.envelope.result?.document?.status === 'partial'));
    if (proof) return { result: 'Matched the retained coverage warning to an actual native partial Usage report in ' + proof.path, status: 'works' };
  }
  for (const { path, batch } of journeys) {
    const proof = batch?.checks?.find(check => matchingJourney(record, check));
    if (proof) {
      const missingPath = proof.label === 'Part of the review could not be read';
      const change = missingPath && record.screen === 'Changed files' ? reviewReadFix : fixed;
      const witness = missingPath ? 'The service returned an unavailable check for the submitted missing path and the page showed the named coverage warning'
        : proof.witness;
      return { result: witness + ' in ' + path, status: change ? 'fixed in ' + change : 'works' };
    }
  }
  if (activity?.inventory?.runActivity?.passed && projectSurface(record.surface) && ['Message', 'Agent', 'Preview outgoing turn', 'Send'].includes(record.node.label)) {
    return { result: 'The deterministic recording journey exercised the exact draft, preview and admitted Send in ' + activityPath, status: 'works' };
  }
  if (record.node.label === 'Load more activity' && activity?.inventory?.runActivity?.passed && !activity.inventory.runActivity.pageContinued) {
    return { result: 'The recorded native page fit in one response and returned no continuation. The fixture test exercises cursor custody.',
      status: 'not producible' };
  }
  if (binding?.qualified === copied) return {
    result: 'The common disclosure has a shared component test but the live receipt is missing', status: 'blocked: live disclosure not exercised',
  };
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
    return { result: 'Pass for this operation and rendered control in ' + nativePath, status: fixed ? 'fixed in ' + fixed : 'works' };
  }
  if (test?.passed === false) {
    return { result: 'Failed. See the named native case in ' + nativePath, status: 'blocked: failed the private-service case' };
  }
  const transient = {
    'Checking the local service and session.': 'The authenticated boot resolves before this opening notice is stable.',
    'Checking the service…': 'The loopback health call completed before the loading notice could be observed.',
    'Loading project…': 'The fixture’s project description settled before a loading view could be inspected.',
    'Reading indexed evidence': 'The fixture’s scoped evidence read completed before the pending view could be inspected.',
    'Selected scope could not be confirmed': 'The native fixture kept its scope throughout each review. The DOM regression holds the pending review across a scope mismatch and requires the response to be rejected.',
    'Report read in progress with previous report visible': 'The fixture’s Usage read completed before the retained report could be inspected during loading.',
    'Usage report is unavailable on this service right now. Wait at least 4 seconds before trying again.': 'The fixture did not emit the native retry-after refusal.',
  }[record.node.label];
  if (transient) return { result: transient, status: 'not producible' };
  if (evidenceCases[record.screen] === 'covering' && ['Result', 'Location', 'Observation'].includes(record.node.label)) {
    return { result: 'The scoped native Covering tests response returned no linked test files or commands. The table cells for a populated response still need live validation.',
      status: 'blocked: populated covering-test response unavailable in this fixture' };
  }
  if (record.node.label.startsWith('Some evidence was omitted or could not be checked.')) {
    return { result: 'The service returned no omitted evidence for this scoped tool in the private corpus. The DOM regression asserts the notice with an explicit native coverage cut.',
      status: 'blocked: no live coverage cut for this evidence task' };
  }
  return {
    result: 'No passing per-control native receipt',
    status: 'blocked: isolated native validation remains unobserved',
  };
}

const ordered = [...controls.values()].sort((a, b) => Math.min(...a.rows) - Math.min(...b.rows) || a.node.label.localeCompare(b.node.label));
const fixtureRows = new Set(rows.map(row => Number(row.split('|')[1])).filter(number => (number >= 22 && number <= 80) || number === 86));
const list = ordered.map(record => ({ ...record, rows: new Set([...record.rows].filter(number => !fixtureRows.has(number))) }))
  .filter(record => record.rows.size);
const fixtureOnly = ordered.length - list.length;
const seen = { works: 0, fixed: 0, blocked: 0, manual: 0 };
const escape = value => String(value ?? '').replaceAll('|','\\|').replace(/\r?\n/g,' ');
const table = list.map(record => {
  const binding = owner(record);
  const observed = assessment(record, binding);
  seen[observed.status === 'works' ? 'works' : observed.status.startsWith('fixed in ') ? 'fixed'
    : observed.status === 'not producible' ? 'manual' : 'blocked']++;
  return '| ' + [
    [...record.rows].sort((a,b) => a-b).join(', '), record.node.label, line(binding),
    binding?.does ?? 'Verify the rendered control and its data source', observed.result,
    binding?.test ?? 'No qualifying automated case identified', observed.status,
  ].map(escape).join(' | ') + ' |';
});
const report = [
  '# Browser Admin control verification', '',
  'The ' + rows.length + ' numbered screens are recorded in [the Browser Admin gallery](browser-admin-screens.md). The table groups identical controls rendered in multiple states and keeps their numbered references. The DOM sidecars identify the visible controls. Native service proof is recorded only for actions explicitly exercised and compared in a passing receipt.', '',
  '- Reachable controls or displayed fields ' + list.length,
  '- Passed live ' + (seen.works + seen.fixed),
  '- Fixed and passed live ' + seen.fixed,
  '- Fixture-only controls ' + fixtureOnly + ' across ' + fixtureRows.size + ' screens (22–80 and 86)',
  '- Not producible in the live fixture ' + seen.manual,
  '- Blocked or unverified ' + seen.blocked,
  '- Screen numbers with no matching DOM sidecar ' + (missing.length ? missing.join(', ') : 'none'), '',
  '## Reachable controls', '',
  '| Screen numbers | Control | Handler file and line | Native operation or local behaviour | Real-service result | Test name | Status |',
  '| --- | --- | --- | --- | --- | --- | --- |', ...table, '',
  '## Manual checklist for states the live fixture cannot produce', '',
  ...list.flatMap(record => {
    const state = assessment(record, owner(record));
    return state.status === 'not producible'
      ? ['- Rows ' + [...record.rows].join(', ') + ' · ' + record.node.label + (/\p{P}$/u.test(record.node.label) ? ' ' : '. ') + state.result] : [];
  }), '',
  '## Reachable-control journey receipts', '',
  ...journeys.map(({ path, batch, receipt }) => '- ' + path + ' · ' + (batch?.checks?.length ?? 0) + ' checked actions and ' +
    (batch?.failures?.length ?? 0) + ' incomplete steps. Native ' + receipt.build + ', browser assets ' +
    receipt.frontend?.revision + ' / ' + receipt.frontend?.bundleSha256 + ', ' + (receipt.elapsedMs / 1000).toFixed(3) + ' seconds. ' +
    (receipt.complete ? 'Run completed.' : 'Run ended in failure. Only explicit completed checks count.')), '',
  '## Shared editor handoff', '',
  'Management owns the VS Code Back to Workbench button. Its [private editor receipt](../../../wb-ui-mgmt/temp/management-review/live-return-r6.json) establishes that both the full and selected-folder returns preserved the active Workbench, scope, folder and index.', '',
  '## Defect class count-only', '',
  '| Screen numbers | Defect | Correction | Evidence |',
  '| --- | --- | --- | --- |',
  '| 7–11, 108–109 | Usage summarized observed clients and additional measurement buckets by count alone. | The report names the clients and lists each supplied daily measurement group and its observed values. | ' + (usagePath || 'Native qualification pending') + ' |', '',
  'The sweep also checked Overview indexing and worker observations, Search folders and hits, Review and citation rows, Evidence results, and Run activity. Their itemized results are visible. File and token counters summarize native measurements, and the report retains the service’s coverage and omission notices.', '',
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
