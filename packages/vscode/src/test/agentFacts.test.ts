// SPDX-License-Identifier: Apache-2.0
// Step 5.2: the agent facts for people. Expected requests, argv and view fields are written out here
// from the Rust contracts (`airk.agent.tests/1`, `airk.agent.related/1`, `airk.agent.map/1`, the
// `airkctl agents sessions` document), never derived from the code under test. Recorded replies stand in
// for a live service: they prove request shape, mapping and rendering, not that a running service
// serves these tools.
import { strict as assert } from 'node:assert';
import { createRequire } from 'node:module';
import Module from 'node:module';
import * as path from 'node:path';
import * as vm from 'node:vm';
import { test } from 'node:test';
import { buildSync } from 'esbuild';
import { AirkctlToolSession, evidenceSelection } from '../airkctl/tools';
import { agentFactRequest, agentFactView, agentFactViewOfTurn, AgentFactInputError, AGENT_REQUEST_SCHEMA, recordedAgentFactRequest, sessionsView, type AgentFactView } from '../agentFacts';
import { runAgentFact } from '../explorerAgentFacts';
import { EvidenceClient, EvidenceFailure } from '../explorerEvidence';
import { parseWebviewMessage } from '../explorerContracts';
import { parseWorkbenchMessage } from '../workbenchContracts';
import { markdown } from '../workbenchRender';
import type { LaunchSpec } from '../model';

const project = 'ab'.repeat(32), hash = 'cd'.repeat(32);

// ---- Recorded replies, shaped as the Rust owners serialize them.
const SETTINGS = { profile: '', digest: 'ab12cd34ef56ab78cd90', label: 'trial 4' };
const testsReply = () => ({
    schema: 'airk.agent.tests/1', target: { path: 'src/App/Widget.cs', symbol: 'Widget' }, role: 'source', language: 'csharp', catalog_entry: 'dotnet', symbols: ['Widget'],
    links: [
        { path: 'tests/App.Tests/WidgetTests.cs', evidence: 'reference', confidence: 'high', uses: ['Widget'], tests: ['Widget_renders', 'Widget_clears'], framework: 'xunit' },
        { path: 'tests/App.Tests/WidgetNaming.cs', evidence: 'naming', confidence: 'low', uses: [] },
    ],
    more_links: 3,
    commands: [{ command: 'dotnet test tests/App.Tests/App.Tests.csproj --filter "FullyQualifiedName~WidgetTests"', trust: 'verified', project: 'tests/App.Tests/App.Tests.csproj',
        selects: ['tests/App.Tests/WidgetTests.cs'], preconditions: ['Needs the .NET SDK 9'] }],
    note: 'One linked test project has no catalog command.', examined: 12, examination_truncated: true, settings: SETTINGS,
});
const relatedReply = () => ({
    schema: 'airk.agent.related/1', purpose: 'change', revision: 'airk-r1:abc', outcome: 'found',
    target: { path: 'src/App/Widget.cs', range: { start: 10, end: 40 }, name: 'Widget' },
    locations: [
        { path: 'src/App/Widget.cs', range: { start: 10, end: 40 }, name: 'Widget', role: 'definition', file_role: 'source', why: 'The definition.', basis: 'fact', live: 'current' },
        { path: 'src/App/Host.cs', range: { start: 5, end: 9 }, name: 'Host.Run', role: 'caller', file_role: 'source', why: 'Calls Widget.Render', basis: 'candidate', live: 'unchecked' },
    ],
    more: 2, tests: [{ path: 'tests/App.Tests/WidgetTests.cs', evidence: 'reference', tests: ['Widget_renders'] }],
    commands: [{ command: 'dotnet test tests/App.Tests/App.Tests.csproj', trust: 'consistent', selects: ['tests/App.Tests/WidgetTests.cs'] }],
    changed: ['src/App/Host.cs'], order: 'model', dropped: 1, limit_reached: 'time', note: 'Calls with more than one definition are candidates.', settings: SETTINGS,
});
const mapReply = () => ({
    schema: 'airk.agent.map/1', publication: 'airk-r1:abc', focus: 'testing', files: 742, budget_tokens: 2500, approximate_tokens: 2431,
    cuts: ['components beyond the twelfth'], text: '# demo\nWidget host\n<script>alert(1)</script> [link](javascript:alert(2))', settings: SETTINGS,
});
const sessionsOutcome = (overrides: Record<string, unknown> = {}) => ({
    ok: true, argv: ['agents', 'sessions', '--output', 'json'], class: 'success', exitCode: 0,
    result: { schema: 1, cleared: 0, sessions: [
        { key: { client: 'claude-code', session: 's-1' }, cwd: 'D:/src/app', last_event: 1700000000, working_state: true, supplied: ['map', 'tests:src/App/Widget.cs'] },
        { key: { client: 'claude-code', session: 's-1', agent: 'a7' }, cwd: 'D:/src/app', last_event: 1700000100, working_state: false, supplied: [] },
    ] }, ...overrides,
});

test('requests carry exactly the fields airkctl tests, related and map send, and refuse what the native tools refuse', () => {
    assert.deepEqual(agentFactRequest({ read: 'tests', path: 'src/App/Widget.cs' }), { read: 'tests', tool: 'airk_covering_tests', arguments: { path: 'src/App/Widget.cs' } });
    assert.deepEqual(agentFactRequest({ read: 'tests', path: ' src/App/Widget.cs ', symbol: ' Widget ' }).arguments, { path: 'src/App/Widget.cs', symbol: 'Widget' });
    assert.deepEqual(agentFactRequest({ read: 'related', path: 'src/App/Widget.cs' }), { read: 'related', tool: 'airk_related_code', arguments: { target: 'src/App/Widget.cs' } });
    assert.deepEqual(agentFactRequest({ read: 'related', path: 'src/App/Widget.cs', line: 12 }).arguments, { target: 'src/App/Widget.cs:12' }, 'an outline row names its line');
    assert.deepEqual(agentFactRequest({ read: 'related', path: 'src/App/Widget.cs', symbol: 'Widget.Render', purpose: 'trace', detail: true }).arguments, { target: 'Widget.Render', purpose: 'trace', detail: true });
    assert.deepEqual(agentFactRequest({ read: 'related', change: 'Make Widget refresh on resume' }).arguments, { change: 'Make Widget refresh on resume' });
    assert.deepEqual(agentFactRequest({ read: 'map', focus: 'components' }), { read: 'map', tool: 'airk_session_map', arguments: { focus: 'components' } });
    assert.deepEqual(agentFactRequest({ read: 'map' }).arguments, { focus: 'full' });
    const refused = (input: Parameters<typeof agentFactRequest>[0], pattern: RegExp) => assert.throws(() => agentFactRequest(input), error => error instanceof AgentFactInputError && pattern.test(error.message));
    refused({ read: 'tests' }, /Choose an indexed source file/);
    for (const bad of ['/etc/passwd', 'C:/src/a.ts', 'src\\a.ts', '../a.ts', 'src//a.ts', 'src/./a.ts', 'src/a\u0000.ts']) { refused({ read: 'tests', path: bad }, /collection-relative/); }
    refused({ read: 'related' }, /Choose an indexed source file, name a symbol, or describe a change/);
    refused({ read: 'related', path: 'a.ts', change: 'x' }, /not both/);
    refused({ read: 'related', change: 'x'.repeat(1025) }, /exceeds 1024 bytes/);
    refused({ read: 'tests', path: 'a.ts', symbol: 's'.repeat(513) }, /exceeds 512 bytes/);
    refused({ read: 'related', path: 'a.ts', line: 0 }, /whole number from 1/);
    refused({ read: 'related', path: 'a.ts', purpose: 'both' as never }, /change or trace/);
    refused({ read: 'map', focus: 'everything' as never }, /full, components or testing/);
});

test('the tests reply shows every field it carries and says every cut it reports', () => {
    const request = agentFactRequest({ read: 'tests', path: 'src/App/Widget.cs', symbol: 'Widget' }), reply = testsReply();
    const view = agentFactView(request, reply);
    assert.equal(view.headline, 'Covering tests for src/App/Widget.cs · Widget');
    assert.equal(view.schema, 'airk.agent.tests/1');
    assert.deepEqual(view.facts, [
        { label: 'Target', value: 'src/App/Widget.cs · symbol Widget' }, { label: 'Role of the file', value: 'source' }, { label: 'Language', value: 'csharp' },
        { label: 'Test-run catalog entry', value: 'dotnet' }, { label: 'Symbols sought', value: 'Widget' }, { label: 'Test files examined', value: '12' },
        { label: 'Settings', value: 'no profile · digest ab12cd34ef56ab78 · label trial 4' },
    ]);
    const [files, commands] = view.sections;
    assert.equal(files.title, 'Test files');
    assert.deepEqual(files.rows[0], { title: 'tests/App.Tests/WidgetTests.cs', location: 'tests/App.Tests/WidgetTests.cs',
        tags: ['evidence reference', 'confidence high', 'xunit'], lines: ['uses Widget', 'tests Widget_renders, Widget_clears'] });
    assert.deepEqual(files.rows[1].tags, ['evidence naming', 'confidence low']);
    assert.deepEqual(files.rows[1].lines, [], 'no fabricated detail for a link with no named uses or tests');
    assert.deepEqual(commands.rows, [{ title: 'dotnet test tests/App.Tests/App.Tests.csproj --filter "FullyQualifiedName~WidgetTests"',
        tags: ['trust verified', 'project tests/App.Tests/App.Tests.csproj'], lines: ['selects tests/App.Tests/WidgetTests.cs', 'precondition: Needs the .NET SDK 9'] }]);
    assert.deepEqual(view.cuts, ['3 further test files also link to this target and are not listed.',
        'The examination of test files stopped at its bound; a missing link here does not show that no test covers this code.']);
    assert.equal(view.note, 'One linked test project has no catalog command.');
    assert.deepEqual(view.nativeResult, reply, 'the complete native reply is retained unchanged');
    assert.deepEqual(view.requested, { path: 'src/App/Widget.cs', symbol: 'Widget' });
    assert.equal(agentFactView(request, { ...reply, more_links: 1, examination_truncated: false }).cuts[0], '1 further test file also links to this target and is not listed.');
    assert.deepEqual(agentFactView(request, { ...reply, more_links: 0, examination_truncated: false }).cuts, [], 'a complete reply states no cut');
});

test('the related reply keeps roles, candidates, unchecked locations and every limit it reports', () => {
    const request = agentFactRequest({ read: 'related', path: 'src/App/Widget.cs' });
    const view = agentFactView(request, relatedReply());
    assert.equal(view.headline, 'Related to src/App/Widget.cs:10–40 · Widget');
    assert.deepEqual(view.facts.map(fact => [fact.label, fact.value]), [['Purpose', 'change'], ['Outcome', 'found'], ['Target', 'src/App/Widget.cs:10–40 · Widget'],
        ['Order', 'reordered by the local model'], ['Revision', 'airk-r1:abc'], ['Settings', 'no profile · digest ab12cd34ef56ab78 · label trial 4']]);
    const [locations, tests, commands, changed] = view.sections;
    assert.deepEqual(locations.rows[0], { title: 'Widget', location: 'src/App/Widget.cs:10–40', tags: ['definition', 'file source', 'fact', 'working file current'], lines: ['The definition.'] });
    assert.deepEqual(locations.rows[1].tags, ['caller', 'file source', 'candidate: more than one possible definition', 'working file unchecked']);
    assert.deepEqual(tests.rows, [{ title: 'tests/App.Tests/WidgetTests.cs', location: 'tests/App.Tests/WidgetTests.cs', tags: ['evidence reference'], lines: ['tests Widget_renders'] }]);
    assert.deepEqual(commands.rows[0].tags, ['trust consistent']);
    assert.equal(changed.title, 'Files republished since the revision given');
    assert.deepEqual(changed.rows.map(row => row.title), ['src/App/Host.cs']);
    assert.deepEqual(view.cuts, [
        '2 further locations belong with this target and are not listed.',
        '1 indexed location was left out because the working file no longer holds it.',
        'The time limit was reached; the list may be incomplete.',
        '1 location was not confirmed against the working files (live checking is sampled or off).',
    ]);
    assert.equal(agentFactView(request, { ...relatedReply(), limit_reached: 'size' }).cuts[2], 'The reply size limit was reached; the list may be incomplete.');
    // A trace is a call path in order, and an empty reply says so without inventing rows.
    const trace = agentFactView(agentFactRequest({ read: 'related', path: 'src/App/Widget.cs', purpose: 'trace' }), { ...relatedReply(), purpose: 'trace' });
    assert.equal(trace.headline.startsWith('Call path for'), true); assert.equal(trace.sections[0].title, 'Call path, in order');
    const empty = agentFactView(agentFactRequest({ read: 'related', change: 'Add a flag' }), { schema: 'airk.agent.related/1', purpose: 'change', revision: 'airk-r1:abc', outcome: 'nothing_found',
        locations: [], more: 0, order: 'rule', dropped: 0, note: 'No indexed definition matches the change described.' });
    assert.deepEqual(empty.sections[0].rows, []); assert.equal(empty.sections[0].empty, 'Nothing was found that belongs with this target.');
    assert.deepEqual(empty.cuts, []); assert.equal(empty.note, 'No indexed definition matches the change described.');
    assert.equal(agentFactView(request, { ...relatedReply(), outcome: 'not_indexed', locations: [] }).sections[0].empty, 'The target is not indexed.');
});

test('the map keeps its text verbatim and states what was cut to fit the budget', () => {
    const view = agentFactView(agentFactRequest({ read: 'map', focus: 'testing' }), mapReply());
    assert.equal(view.headline, 'Session map · testing');
    assert.equal(view.text, mapReply().text, 'markup-looking index text stays text');
    assert.deepEqual(view.facts.map(fact => [fact.label, fact.value]), [['Focus', 'testing'], ['Publication', 'airk-r1:abc'], ['Indexed files counted', '742'],
        ['Size', 'about 2431 of 2500 tokens'], ['Settings', 'no profile · digest ab12cd34ef56ab78 · label trial 4']]);
    assert.deepEqual(view.cuts, ['Cut to fit the map budget: components beyond the twelfth']);
    assert.deepEqual(agentFactView(agentFactRequest({ read: 'map' }), { ...mapReply(), cuts: [] }).cuts, []);
});

test('typed refusals, wrong schemas and tracked sessions map without inventing results', () => {
    const request = agentFactRequest({ read: 'tests', path: 'src/App/Widget.cs' });
    const refusal = { error: { code: 'scope_refused', message: 'The path is outside the selected scope.' } };
    const refused = agentFactView(request, refusal);
    assert.deepEqual(refused.error, { code: 'scope_refused', message: 'The path is outside the selected scope.' });
    assert.deepEqual([refused.sections, refused.facts, refused.cuts], [[], [], []]); assert.deepEqual(refused.nativeResult, refusal);
    const wrong = agentFactView(request, { schema: 'airk.agent.find/1', results: [] });
    assert.equal(wrong.error?.code, 'unexpected_reply'); assert.match(wrong.cuts[0], /not airk\.agent\.tests\/1; only the complete native response is shown/);
    // Tracked sessions: what each was given, working state and the last event, plus the sub-agent under its parent.
    const sessions = sessionsView(sessionsOutcome() as never);
    assert.equal(sessions.headline, '2 tracked sessions'); assert.equal(sessions.source, 'airkctl agents sessions');
    assert.deepEqual(sessions.sections[0].rows, [
        { title: 'Claude Code · s-1', tags: ['AIRK holds working state'], lines: ['folder D:/src/app', 'last event 2023-11-14T22:13:20.000Z (1700000000)', 'given: map, tests:src/App/Widget.cs'] },
        { title: 'Claude Code · s-1 · sub-agent a7', tags: ['no working state'], lines: ['folder D:/src/app', 'last event 2023-11-14T22:15:00.000Z (1700000100)', 'given: nothing yet'] },
    ]);
    assert.deepEqual(sessions.facts, [{ label: 'Cleared by this command', value: '0' }]);
    const none = sessionsView(sessionsOutcome({ result: { schema: 1, sessions: [], cleared: 0 } }) as never);
    assert.equal(none.headline, '0 tracked sessions'); assert.match(none.sections[0].empty!, /tracking no client session/);
    const failed = sessionsView({ ok: false, argv: ['agents', 'sessions', '--output', 'json'], class: 'unavailable', exitCode: 3, stderr: '', error: { code: 'service_not_running', message: 'AIRK Service is not running.' } });
    assert.deepEqual(failed.error, { code: 'service_not_running', message: 'AIRK Service is not running.' }); assert.equal(failed.headline, 'Tracked sessions could not be read');
    assert.equal(sessionsView({ ok: true, argv: ['agents', 'sessions'], class: 'success', exitCode: 0, result: { nope: 1 } }).error?.code, 'unexpected_reply');
});

test('a Workbench turn is recognized from its recorded request and reply alone', () => {
    const request = { schema: AGENT_REQUEST_SCHEMA, read: 'tests', tool: 'airk_covering_tests', arguments: { path: 'src/App/Widget.cs', symbol: 'Widget' } };
    const view = agentFactViewOfTurn(request, testsReply());
    assert.equal(view?.headline, 'Covering tests for src/App/Widget.cs · Widget');
    assert.equal(agentFactViewOfTurn({ schema: 'airk.parse.request/1' }, testsReply()), undefined, 'a parse turn is not an agent fact turn');
    assert.equal(agentFactViewOfTurn(request, undefined), undefined, 'a turn that has no reply yet has no view');
    assert.equal(agentFactViewOfTurn({ ...request, read: 'sessions' }, testsReply()), undefined);
    assert.equal(agentFactViewOfTurn({ schema: AGENT_REQUEST_SCHEMA, read: 'sessions', argv: ['agents', 'sessions', '--output', 'json'] }, sessionsOutcome())?.headline, '2 tracked sessions');
    // A saved turn is sent again only as the same tool with that read's own fields.
    assert.deepEqual(recordedAgentFactRequest(request), { read: 'tests', tool: 'airk_covering_tests', arguments: { path: 'src/App/Widget.cs', symbol: 'Widget' } });
    assert.deepEqual(recordedAgentFactRequest({ schema: AGENT_REQUEST_SCHEMA, read: 'related', tool: 'airk_related_code', arguments: { target: 'src/App/Widget.cs:12', purpose: 'trace', detail: true } })?.arguments,
        { target: 'src/App/Widget.cs:12', purpose: 'trace', detail: true });
    assert.deepEqual(recordedAgentFactRequest({ schema: AGENT_REQUEST_SCHEMA, read: 'map', tool: 'airk_session_map', arguments: { focus: 'components' } })?.arguments, { focus: 'components' });
    for (const tampered of [{ ...request, tool: 'airk_search' }, { ...request, arguments: { path: 'src/a.ts', limit: 5 } }, { ...request, arguments: { path: '/abs.ts' } },
        { ...request, read: 'other' }, { schema: 'x', read: 'map', tool: 'airk_session_map', arguments: {} },
        { schema: AGENT_REQUEST_SCHEMA, read: 'related', tool: 'airk_related_code', arguments: { target: 'a.ts', purpose: 'both' } }]) {
        assert.equal(recordedAgentFactRequest(tampered), undefined, JSON.stringify(tampered));
    }
    // Copies and exports state the cuts before the complete request and reply that follow.
    const turn = { id: 't1', at: 1, input: 'Covering tests · src/App/Widget.cs', format: 'structured' as const, request, envelope: testsReply() as Record<string, unknown> };
    const text = markdown(turn);
    assert.match(text, /### Covering tests for src\/App\/Widget\.cs · Widget/); assert.match(text, /Cut: 3 further test files also link/); assert.match(text, /Cut: The examination of test files stopped/);
    assert.match(text, /Note: One linked test project has no catalog command\./); assert.match(text, /Complete original request/); assert.match(text, /"examination_truncated": true/);
});

// ---- Transport: the real session client, evidence client and mapper, with only the airkctl child faked.
const spec: LaunchSpec = { command: '/install/airkctl', root: '/src/app', dataDir: '/data', collection: 'app', name: 'app', service: { installDir: '/install', project } };
const envelope = (body: unknown, isError = false) => ({ content: [{ type: 'text', text: JSON.stringify(body) }], isError });
function sessionClient(answers: Array<{ class: 'success' | 'refused'; body: unknown; isError?: boolean }>) {
    const seen: string[][] = [];
    const fake = { closed: false, invoke: async (argv: string[]) => {
        seen.push(argv); const answer = answers.shift()!;
        return { exitCode: answer.class === 'success' ? 0 : 1, class: answer.class, stdout: JSON.stringify(envelope(answer.body, answer.isError)), stderr: '' };
    } };
    const client = new EvidenceClient(spec, '1.8.209', { transport: transportSpec => new AirkctlToolSession(fake as never, () => evidenceSelection(transportSpec, 'airk-explorer', false)) });
    return { client, seen };
}

test('each read goes through airkctl tools call with the exact arguments and the reviewed selection, and keeps the complete reply', async () => {
    const { client, seen } = sessionClient([{ class: 'success', body: testsReply() }, { class: 'success', body: relatedReply() }, { class: 'success', body: mapReply() }]);
    try {
        const tests = await runAgentFact(client, agentFactRequest({ read: 'tests', path: 'src/App/Widget.cs', symbol: 'Widget' }));
        const related = await runAgentFact(client, agentFactRequest({ read: 'related', path: 'src/App/Widget.cs', line: 12, purpose: 'trace' }));
        const map = await runAgentFact(client, agentFactRequest({ read: 'map', focus: 'components' }));
        assert.deepEqual(seen, [
            ['tools', 'call', 'airk_covering_tests', '--args', '{"path":"src/App/Widget.cs","symbol":"Widget"}', '--service-project', project, '--output', 'json'],
            ['tools', 'call', 'airk_related_code', '--args', '{"target":"src/App/Widget.cs:12","purpose":"trace"}', '--service-project', project, '--output', 'json'],
            ['tools', 'call', 'airk_session_map', '--args', '{"focus":"components"}', '--service-project', project, '--output', 'json'],
        ]);
        assert.deepEqual(tests.view.nativeResult, testsReply()); assert.equal(tests.view.cuts.length, 2);
        assert.deepEqual(related.view.nativeResult, relatedReply()); assert.equal(related.view.cuts.length, 4);
        assert.deepEqual(map.view.nativeResult, mapReply()); assert.equal(map.view.text, mapReply().text);
    } finally { client.dispose(); }
});

test('a typed native refusal returns its view with the complete refusal; an unreachable service throws', async () => {
    const refusal = { error: { code: 'index_unavailable', message: 'The index has no readable publication.' } };
    const { client } = sessionClient([{ class: 'refused', body: refusal, isError: true }]);
    try {
        const outcome = await runAgentFact(client, agentFactRequest({ read: 'tests', path: 'src/App/Widget.cs' }));
        assert.deepEqual(outcome.view.error, { code: 'index_unavailable', message: 'The index has no readable publication.' });
        assert.deepEqual(outcome.view.nativeResult, envelope(refusal, true), 'the complete native error reply is kept');
        assert.deepEqual(outcome.view.sections, []);
    } finally { client.dispose(); }
    const down = new EvidenceClient(spec, '1.8.209', { transport: () => ({ closed: false, close() {}, request: async () => { throw new Error('socket closed'); } } as never) });
    try { await assert.rejects(runAgentFact(down, agentFactRequest({ read: 'map' })), error => error instanceof EvidenceFailure && error.error.code === 'SERVICE_UNAVAILABLE'); }
    finally { down.dispose(); }
});

// ---- The renderer: index text is only ever text, and every disclosure is on the page.
const rendererFile = path.resolve(__dirname, '../../src/explorerWebview/agentFactsView.tsx');
function renderToTree(view: AgentFactView): { text: string; props: unknown[] } {
    const code = buildSync({ entryPoints: [rendererFile], bundle: true, write: false, platform: 'node', format: 'cjs', jsx: 'automatic', jsxImportSource: 'preact',
        external: ['preact', 'preact/jsx-runtime'] }).outputFiles[0].text;
    const module = { exports: {} as { AgentFacts(props: { view: AgentFactView }): unknown } };
    vm.runInNewContext(code, { module, exports: module.exports, require: createRequire(rendererFile) });
    const strings: string[] = [], props: unknown[] = [];
    const walk = (node: unknown): void => {
        if (node === null || node === undefined || typeof node === 'boolean') { return; }
        if (typeof node === 'string' || typeof node === 'number') { strings.push(String(node)); return; }
        if (Array.isArray(node)) { node.forEach(walk); return; }
        const vnode = node as { type: string; props: Record<string, unknown> };
        props.push({ type: vnode.type, props: Object.keys(vnode.props).filter(key => key !== 'children') });
        walk(vnode.props.children);
    };
    walk(module.exports.AgentFacts({ view }));
    return { text: strings.join('\n'), props };
}
test('the shared renderer shows cuts, refusals and rows as text and never builds markup from index text', () => {
    const view = agentFactView(agentFactRequest({ read: 'map', focus: 'testing' }), mapReply());
    const map = renderToTree(view);
    assert.ok(map.text.includes('<script>alert(1)</script> [link](javascript:alert(2))'), 'index text is a plain text node');
    assert.ok(map.text.includes('Cut to fit the map budget: components beyond the twelfth'));
    assert.ok(map.text.includes('Complete native response'));
    const allProps = JSON.stringify(map.props) + JSON.stringify(renderToTree(agentFactView(agentFactRequest({ read: 'tests', path: 'src/App/Widget.cs' }), testsReply())).props);
    assert.ok(!allProps.includes('dangerouslySetInnerHTML') && !allProps.includes('"href"') && !allProps.includes('"src"'), 'no raw HTML, link or image is created');
    const tests = renderToTree(agentFactView(agentFactRequest({ read: 'tests', path: 'src/App/Widget.cs' }), testsReply()));
    for (const expected of ['3 further test files also link to this target and are not listed.', 'tests Widget_renders, Widget_clears', 'trust verified', 'precondition: Needs the .NET SDK 9']) {
        assert.ok(tests.text.includes(expected), expected);
    }
    const refused = renderToTree(agentFactView(agentFactRequest({ read: 'tests', path: 'a.ts' }), { error: { code: 'scope_refused', message: 'Outside the scope.' } }));
    assert.ok(refused.text.includes('scope_refused') && refused.text.includes(': Outside the scope.'));
    const empty = renderToTree(sessionsView(sessionsOutcome({ result: { schema: 1, sessions: [], cleared: 0 } }) as never));
    assert.ok(empty.text.includes('AIRK is tracking no client session.'));
});

// ---- The webview and Workbench message contracts for the new reads.
test('the Explorer and Workbench accept exactly the new read messages', () => {
    const ok = (fields: Record<string, unknown>) => parseWebviewMessage({ v: 1, requestId: 'r1', ...fields });
    assert.ok(ok({ type: 'agent.tests' })); assert.ok(ok({ type: 'agent.tests', ref: 'h1', symbol: 'Widget' }));
    assert.ok(ok({ type: 'agent.related', change: 'Make Widget refresh', purpose: 'trace', detail: true })); assert.ok(ok({ type: 'agent.related', ref: 'h1' }));
    assert.ok(ok({ type: 'agent.map', focus: 'components' })); assert.ok(ok({ type: 'work.sessions' }));
    for (const bad of [{ type: 'agent.map' }, { type: 'agent.map', focus: 'all' }, { type: 'agent.tests', path: 'a.ts' }, { type: 'agent.tests', symbol: '' }, { type: 'agent.related', purpose: 'other' },
        { type: 'agent.related', change: 'x'.repeat(1025) }, { type: 'work.sessions', clear: true }, { type: 'agent.tests', ref: 'bad ref!' }]) {
        assert.equal(ok(bad), undefined, JSON.stringify(bad));
    }
    const wb = (fields: Record<string, unknown>) => parseWorkbenchMessage({ type: 'agentFact', ...fields });
    assert.ok(wb({ read: 'tests', path: 'src/a.ts', symbol: 'Widget' })); assert.ok(wb({ read: 'related', change: 'x', purpose: 'change', detail: false }));
    assert.ok(wb({ read: 'map', focus: 'full' })); assert.ok(wb({ read: 'sessions' }));
    for (const bad of [{ read: 'find' }, { read: 'map', focus: 'x' }, { read: 'tests', path: 5 }, { read: 'tests', clear: true }, { read: 'related', purpose: 'x' }, {}]) { assert.equal(wb(bad), undefined, JSON.stringify(bad)); }
});

// ---- Explorer controller: the active file, an outline row and the map reach the session with the right arguments.
const disposable = { dispose() {} };
const vscodeStub = { commands: { executeCommand: async () => undefined }, env: { clipboard: { writeText: async () => undefined } }, workspace: { textDocuments: [] as unknown[] },
    Uri: { file: (fsPath: string) => ({ scheme: 'file', fsPath }) }, ViewColumn: { Active: 1 }, EventEmitter: class { event = () => disposable; fire() {} dispose() {} },
    window: { tabGroups: { all: [] as unknown[] }, showWarningMessage: async () => undefined } };
const originalLoad = (Module as unknown as { _load: (...args: unknown[]) => unknown })._load;
(Module as unknown as { _load: unknown })._load = function (this: unknown, name: string, ...rest: unknown[]) { return name === 'vscode' ? vscodeStub : originalLoad.call(this, name, ...rest); };
const { ExplorerController } = require('../explorerController') as typeof import('../explorerController');
const { SuggestionStore } = require('../explorerSuggestions') as typeof import('../explorerSuggestions');

// The console state the shell tests give the controller: only what its first snapshot reads.
const consoleState = { trusted: true, connected: true, busy: false, health: { state: 'live', checkedAt: 1, value: { observation: { policy: { accepting: true } } } },
    version: '1.8.209-test', authority: 'Local execution host', responseMode: 'terse', selected: new Set([project]), pending: [], events: [], historyOmitted: false,
    resources: { state: 'unavailable', checkedAt: 1 }, model: { state: 'unavailable', checkedAt: 1 }, sources: { state: 'unavailable', checkedAt: 1 },
    bootstrap: { state: 'live', checkedAt: 1, value: {} }, currentProjects: new Set([project]),
    page: { revision: 1, cached: true, observed_unix_ms: 7, after: null, projects: [{ project: { registration: { binding: project, root: '/src/demo', collection: 'demo' } } }] } };
function controller(replies: Record<string, unknown>, extra: Record<string, unknown> = {}) {
    const calls: Array<{ tool: string; args: unknown; options: unknown }> = [];
    const host = {
        extensionUri: { path: '/ext' }, version: '1.8.209-test', trusted: () => true, workspaceTrusted: () => true,
        specs: () => [{ command: '/launcher', root: '/src/demo', dataDir: '/data', collection: 'demo', name: 'demo', service: { installDir: '/install', project } }],
        activeProject: () => project, onDidChangeSpecs: () => disposable, log: () => undefined, setStatusBar: () => undefined,
        workspaceState: { get: <T>(_key: string, fallback?: T) => fallback as T, update: async () => undefined },
        suggestions: new SuggestionStore({ binding: () => 'ab12ab12ab12ab12', revisions: () => ({}), publication: () => undefined, ttlMs: () => 3600_000 }),
        control: { controller: { state: consoleState },
            run: async () => undefined, retain: () => disposable, onDidChangeState: () => disposable },
        ...extra,
    };
    class TestController extends ExplorerController {
        protected override session(): never {
            return { call: async (tool: string, args: unknown, options: unknown) => { calls.push({ tool, args: structuredClone(args), options }); return { payload: replies[tool] }; }, dispose() {} } as never;
        }
    }
    const explorer = new TestController(host as never) as unknown as { dispatch(message: unknown): Promise<AgentFactView>; refs: { add(ref: unknown): string }; sourceFiles: Map<string, string>; dispose(): void };
    explorer.sourceFiles.set(project, 'src/App/Widget.cs');
    return { explorer, calls };
}
const message = (type: string, fields: Record<string, unknown> = {}) => ({ v: 1, requestId: 'r1', type, ...fields });

test('Explorer reads use the active file, an outline row and the index, with the transport deadline and supersession', async () => {
    const { explorer, calls } = controller({ airk_covering_tests: testsReply(), airk_related_code: relatedReply(), airk_session_map: mapReply() });
    try {
        const tests = await explorer.dispatch(message('agent.tests', { symbol: 'Widget' }));
        assert.equal(tests.headline, 'Covering tests for src/App/Widget.cs · Widget'); assert.equal(tests.cuts.length, 2);
        const row = explorer.refs.add({ project, path: 'src/App/Widget.cs', startLine: 12, endLine: 30, contentHash: hash, publication: 'airk-r1:p' });
        await explorer.dispatch(message('agent.related', { ref: row }));
        await explorer.dispatch(message('agent.related', { symbol: 'Widget.Render', purpose: 'trace' }));
        await explorer.dispatch(message('agent.related', { change: 'Make Widget refresh on resume', detail: true }));
        await explorer.dispatch(message('agent.tests', { ref: row, symbol: 'Render' }));
        await explorer.dispatch(message('agent.map', { focus: 'full' }));
        assert.deepEqual(calls.map(call => [call.tool, call.args]), [
            ['airk_covering_tests', { path: 'src/App/Widget.cs', symbol: 'Widget' }],
            ['airk_related_code', { target: 'src/App/Widget.cs:12' }],
            ['airk_related_code', { target: 'Widget.Render', purpose: 'trace' }],
            ['airk_related_code', { change: 'Make Widget refresh on resume', detail: true }],
            ['airk_covering_tests', { path: 'src/App/Widget.cs', symbol: 'Render' }],
            ['airk_session_map', { focus: 'full' }],
        ]);
        assert.deepEqual(calls[0].options, { timeout: 125000, supersede: 'agent:tests' }); assert.deepEqual(calls[1].options, { timeout: 125000, supersede: 'agent:related' });
        assert.deepEqual(calls[5].options, { timeout: 125000, supersede: 'agent:map' });
    } finally { explorer.dispose(); }
});

test('Explorer refuses a read with no file, a conflicting target or an unknown reference before any native call', async () => {
    const { explorer, calls } = controller({});
    try {
        explorer.sourceFiles.delete(project);
        await assert.rejects(explorer.dispatch(message('agent.tests')), (error: unknown) => error instanceof EvidenceFailure && error.error.code === 'INVALID_MESSAGE' && /Choose an indexed source file/.test(error.error.message));
        await assert.rejects(explorer.dispatch(message('agent.related')), (error: unknown) => error instanceof EvidenceFailure && /Choose an indexed source file, name a symbol, or describe a change/.test(error.error.message));
        await assert.rejects(explorer.dispatch(message('agent.tests', { ref: 'h999' })), (error: unknown) => error instanceof EvidenceFailure && error.error.code === 'UNKNOWN_REFERENCE');
        assert.deepEqual(calls, []);
    } finally { explorer.dispose(); }
});

test('Explorer tracked sessions come from airkctl agents sessions and are read only', async () => {
    const outcomes: unknown[] = [];
    const { explorer } = controller({}, { agentSessions: async () => { outcomes.push('read'); return sessionsOutcome(); } });
    try {
        const view = await explorer.dispatch(message('work.sessions'));
        assert.equal(view.headline, '2 tracked sessions'); assert.deepEqual(outcomes, ['read']); assert.deepEqual(view.requested, ['agents', 'sessions', '--output', 'json'], 'no --clear is ever sent');
    } finally { explorer.dispose(); }
    const absent = controller({});
    try { await assert.rejects(absent.explorer.dispatch(message('work.sessions')), (error: unknown) => error instanceof EvidenceFailure && error.error.code === 'CAPABILITY_DISABLED'); }
    finally { absent.explorer.dispose(); }
});
