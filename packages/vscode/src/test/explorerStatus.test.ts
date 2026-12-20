// SPDX-License-Identifier: Apache-2.0
import { strict as assert } from 'node:assert';
import * as fs from 'node:fs';
import * as path from 'node:path';
import { test } from 'node:test';
import { scalarWithRetainedDetails, headline, headlineWork, indexContents, sourceWorkExplanation, statusSummary } from '../explorerStatus';
import type { ProjectSummary } from '../explorerContracts';

test('airk_status maps to separate readiness, freshness and recovery observations', () => {
    const summary = statusSummary({
        index_state: 'available', files: 12, chunks: 40,
        publication: { token: 'airk-r1:tok', generation: 3, collection: 'demo' },
        freshness: { state: 'current', checked_unix_ms: 1 },
        runtime: { versions_match: null }, work: { project_paused: false, progress: { phase: 'extract' } },
    }, 5);
    assert.deepEqual(summary, { indexState: 'available', freshness: { state: 'current', checkedAt: 1 }, sourceUpdate: 'idle', observedAt: 5, publication: 'airk-r1:tok',
        files: 12, chunks: 40,
        versionsMatch: null, workPhase: 'extract', workPaused: false,
        work: { project_paused: false, progress: { phase: 'extract' } } });
    const unavailable = statusSummary({ index_state: 'unavailable', index_error: { code: 'index_unavailable', message: 'private detail' }, files: null, publication: null }, 1);
    assert.deepEqual(unavailable, { indexState: 'unavailable', freshness: { state: 'unknown' }, sourceUpdate: 'unknown', observedAt: 1, indexError: 'index_unavailable' });
    assert.equal(unavailable.files, undefined, 'null counts stay unknown, never zero');
    assert.equal(statusSummary({ index_state: 'odd', freshness: { state: 'great' } }).freshness.state, 'unknown');
    assert.equal(statusSummary({ index_state: 'available', freshness: { state: 'current' } }).freshness.state, 'unknown', 'an undated claim confirms nothing');
});

test('the summary keeps the date and reason of a check, and a gap in watching is not idle', () => {
    const report = (freshness: Record<string, unknown>) => {
        const { freshness: shown, sourceUpdate } = statusSummary({ index_state: 'available', freshness: { checked_unix_ms: 9, ...freshness } });
        return { ...shown, sourceUpdate };
    };
    assert.deepEqual(report({ state: 'unknown', reason: 'watch_gap', last_reconciled_unix_ms: 4 }),
        { state: 'unknown', reason: 'watch_gap', checkedAt: 9, lastFullCheckAt: 4, sourceUpdate: 'unknown' });
    assert.deepEqual(report({ state: 'unknown', reason: 'polled' }), { state: 'unknown', reason: 'polled', checkedAt: 9, sourceUpdate: 'idle' });
    assert.deepEqual(report({ state: 'unknown', reason: 'reconciliation_pending' }),
        { state: 'unknown', reason: 'reconciliation_pending', checkedAt: 9, sourceUpdate: 'pending' });
    assert.doesNotMatch(sourceWorkExplanation('unknown'), /pending|No source update/);
});

test('combined status aggregates bounded readable members without inventing scalar publication or unique counts', () => {
    const member = (number: number, files: unknown) => ({ index_id: `idx_${String(number).repeat(32)}`, outcome: 'complete', result: {
        index_state: 'available', files, chunks: 4, observed_unix_ms: 5,
        publication: { token: `member-${number}` }, freshness: { state: 'current', checked_unix_ms: number },
    } });
    const payload = { schema: 'airk.combined-read/1', partial: false, members: [member(1, 5), member(2, 5)], publication_vector: { authority: 'a'.repeat(64), members: [] } };
    const summary = statusSummary(payload, 10);
    assert.equal(summary.indexState, 'available'); assert.equal(summary.files, 10);
    assert.deepEqual(summary.freshness, { state: 'current', checkedAt: 1 }, 'the oldest check dates the claim'); assert.equal(summary.sourceUpdate, 'idle');
    assert.equal(summary.publication, undefined);
    const stale = member(2, 5);
    stale.result.freshness = { state: 'changes_detected', checked_unix_ms: 1 };
    const mixed = statusSummary({ ...payload, members: [member(1, 5), stale] }, 10);
    assert.deepEqual([mixed.freshness.state, mixed.sourceUpdate], ['changes_detected', 'pending'], 'the worst folder is reported');
    assert.equal(summary.combined?.available, 2); assert.equal(summary.combined?.total, 2); assert.equal(summary.combined?.partial, false);
    assert.match(summary.combined!.countsQualifier, /not unique sources/);
    assert.deepEqual(summary.combined!.nativeResult, payload);
    assert.deepEqual(summary.combined!.members.map(member => member.status.observedAt), [5, 5]);
    const failed = { index_id: 'idx_' + '3'.repeat(32), outcome: 'failed', is_error: true, result: { error: { code: 'helper_unavailable', retryable: true, retry: { complete: true } } } };
    const partial = statusSummary({ ...payload, partial: true, members: [member(1, 5), failed] }, 10);
    assert.equal(partial.indexState, 'available', 'one usable member stays searchable');
    assert.equal(partial.files, 5);
    assert.equal(partial.combined?.partial, true);
    assert.deepEqual(headline('ready', partial, 1), { word: 'partial indexes', severity: 'warn' });
    assert.deepEqual(partial.combined!.nativeResult.members, [member(1, 5), failed]);
    assert.equal(statusSummary({ ...payload, members: [member(1, null)] }, 10).files, undefined);
    assert.equal(statusSummary({ schema: 'airk.combined-read/1', members: [] }).indexState, 'unknown');
});

test('the headline reports the worst condition and never merges states into OK', () => {
    const ready = statusSummary({ index_state: 'available', freshness: { state: 'current', checked_unix_ms: 1 } });
    assert.deepEqual(headline('ready', ready, 1), { word: 'ready', severity: 'ok' });
    assert.equal(headline('untrusted', ready, 1).word, 'untrusted');
    assert.equal(headline('incompatible', ready, 1).word, 'incompatible');
    assert.equal(headline('disconnected', ready, 1).word, 'disconnected');
    assert.equal(headline('ready', undefined, 0).word, 'no projects');
    assert.equal(headline('ready', statusSummary({ index_state: 'unavailable' }), 1).word, 'index unavailable');
    assert.equal(headline('ready', { ...ready, sourceUpdate: 'failed' }, 1).severity, 'error');
    assert.equal(headline('ready', { ...ready, sourceUpdate: 'running' }, 1).word, 'indexing');
    assert.equal(headline('degraded', ready, 1).word, 'degraded');
});

test('status versions keep frontend and worker provenance separate and never fill missing versions', () => {
    const result = statusSummary({ runtime: { mcp_frontend: { basis: 'client_reported', process: { version: '1.5.5', process_id: 25 } },
        index_worker: { basis: 'running_process', process: { process_id: 45 } } } });
    assert.deepEqual(result.runtimeVersions, [['MCP frontend (airk)', '1.5.5 · client_reported · PID 25'], ['Index worker (airk)', 'not observed · running_process · PID 45']]);
});

test('published contents remain distinct from a newer attempt or partial console snapshot',()=>{
    const project:ProjectSummary={project:'a'.repeat(64),collection:'demo',name:'demo',root:'/demo',current:true,
        publication:'newer-console',indexedFiles:9000,observedAt:20};
    const status=statusSummary({index_state:'available',files:8158,chunks:65404,publication:{token:'mcp-snapshot'},
        discovery_readiness:{state:'ready'},freshness:{state:'changes_detected'}},10);
    const saved=indexContents(project,status);
    assert.equal(saved.files,8158);
    assert.equal(saved.observedAt,10);assert.equal(saved.publication,'mcp-snapshot');assert.equal(saved.discoveryState,'ready');
    const fallback=indexContents(project);assert.equal(fallback.files,9000);
    assert.match(sourceWorkExplanation(saved.sourceUpdate),/waiting/);
    assert.match(sourceWorkExplanation('idle'),/does not verify/);
});


test('scalar observations retain scoped details with independent ages without inheriting old readiness', () => {
    const details = statusSummary({index_state:'available',publication:{token:'same'},files:99,
        runtime:{versions_match:false},
        work:{project_paused:true,progress:{phase:'publishing'}}}, 100);
    const scalar = statusSummary({index_state:'available',publication:{token:'same'},files:101,
        freshness:{state:'refreshing'}}, 200);
    const merged = scalarWithRetainedDetails(scalar, details);
    assert.equal(merged.files,101);assert.equal(merged.freshness.state,'refreshing');
    assert.equal(merged.versionsMatch,false);assert.equal(merged.workPaused,true);assert.equal(merged.observedAt,200);assert.equal(merged.detailsObservedAt,100);
    const unavailable = scalarWithRetainedDetails(statusSummary({index_state:'unknown',publication:null},300),details);
    assert.equal(unavailable.indexState,'unknown');assert.equal(unavailable.publication,undefined);
    assert.equal(unavailable.files,undefined);
    assert.equal(unavailable.workPaused,undefined);assert.equal(unavailable.versionsMatch,false);
    assert.equal(unavailable.observedAt,300);assert.equal(unavailable.detailsObservedAt,100);
    assert.equal(scalarWithRetainedDetails(scalar),scalar);
    assert.equal(details.files,99);assert.equal(details.observedAt,100);
});


test('ignored inputs survive status presentation without changing readiness', () => {
    const inputs = ['objects/models', 'vector-policy.json'];
    const summary = statusSummary({ schema: 'airk.index.status/3', index_state: 'available',
        retired_vector_inputs: inputs, freshness: { state: 'current', checked_unix_ms: 1 } });
    assert.deepEqual(summary.retiredVectorInputs, inputs);
    assert.deepEqual(headline('ready', summary, 1), { word: 'ready', severity: 'ok' });
});
test('a scoped memory wait takes precedence over retained work until readiness is observed', () => {
    const waiting = statusSummary({ index_state: 'unknown', publication: null, files: null,
        index_error: { code: 'memory_budget', stage: 'setup', message: 'Waiting for memory', retryable: true } });
    assert.equal(waiting.files, undefined);
    assert.equal(waiting.publication, undefined);
    const retained = { jobState: 'running', paused: true, route: { state: 'not_readable' } } as const;
    assert.deepEqual(headline('ready', waiting, 1, retained), { word: 'Waiting for memory', severity: 'info' });
    assert.deepEqual(headline('ready', statusSummary({ index_state: 'available' }), 1), { word: 'ready', severity: 'ok' });
});

test('a service_starting status reads as starting, from the shared fixture', () => {
    const shared = JSON.parse(fs.readFileSync(path.resolve(__dirname, '../../../../fixtures/wire/service_starting_status.json'), 'utf8'));
    const starting = shared.cases.filter((entry: { expected: { outcome: string } }) => entry.expected.outcome === 'starting');
    assert.ok(starting.length > 0);
    for (const entry of starting) {
        const summary = statusSummary(entry.expected.body);
        assert.equal(summary.indexState, 'unknown', entry.name);
        assert.equal(summary.publication, undefined, entry.name);
        assert.deepEqual(headline('ready', summary, 1), entry.expected.headline, entry.name);
        // The status-bar caller's retained work and route never replace it.
        for (const project of [
            { jobState: 'running', pendingJobState: 'pending', paused: true, committedChanges: 3, capturedFiles: 9 },
            { jobState: 'running', committedChanges: 3, capturedFiles: 9 },
            { paused: true },
        ]) {
            const work = headlineWork(project, { state: 'not_readable' as const });
            assert.deepEqual(headline('ready', { ...summary, freshness: { state: 'refreshing' }, sourceUpdate: 'running', workPaused: true, workJobState: 'running' }, 1, work), entry.expected.headline, entry.name);
            assert.deepEqual(headline('degraded', summary, 1, work), entry.expected.headline, entry.name);
        }
    }
    // Another unobserved status keeps its not-readable warning.
    assert.equal(headline('ready', statusSummary({ index_state: 'unknown', index_error: { code: 'status_timeout' } }), 1).severity, 'warn');
});

test('Explorer displays the published index and reports saved vector inputs as ignored', () => {
    const quick = statusSummary({
        index_state: 'available',
        files: 12,
        publication: { token: 'existing-publication' },
        retired_vector_inputs: ['vector-policy.json'],
    }, 25);
    assert.deepEqual(quick, {
        indexState: 'available',
        freshness: { state: 'unknown' },
        sourceUpdate: 'unknown',
        observedAt: 25,
        publication: 'existing-publication',
        files: 12,
        retiredVectorInputs: ['vector-policy.json'],
    });

    const diagnostics = statusSummary({
        index_state: 'available',
        work: {
            progress: {
                job: { kind: 'index', state: 'running' },
                progress: { phase: 'publishing', captured_files: 19 },
            },
        },
    }, 26);
    assert.equal(diagnostics.indexState, 'available');
    assert.equal(diagnostics.workPhase, 'publishing');
    assert.equal(diagnostics.workJobState, 'running');
    assert.deepEqual(diagnostics.work, {
        progress: {
            job: { kind: 'index', state: 'running' },
            progress: { phase: 'publishing', captured_files: 19 },
        },
    });
});
