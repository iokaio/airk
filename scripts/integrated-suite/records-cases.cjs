// SPDX-License-Identifier: Apache-2.0
const assert = require('node:assert/strict');
const { execFile } = require('node:child_process');
const { randomUUID } = require('node:crypto');
const fs = require('node:fs/promises');
const path = require('node:path');
const { catalogRows, createFixtureIndex, retireFixtureIndex } = require('./extension-fixture.cjs');

const reviewClass = 'review_note';
const incarnation = () => randomUUID().replaceAll('-', '');

function readBody(reply) {
    assert.ok(!reply.isError, 'The native record or evidence read was refused');
    if (reply.structuredContent) {
        if (reply.content?.[0]?.type === 'text') {
            assert.deepEqual(JSON.parse(reply.content[0].text), reply.structuredContent);
        }
        return reply.structuredContent;
    }
    return reply.content?.[0]?.type === 'text' ? JSON.parse(reply.content[0].text) : reply;
}

async function catalog(c, kind, ...args) {
    const reply = await c.cli(['library', 'list', '--kind', kind, ...args, '--all']);
    const rows = catalogRows(reply, c.input.health.observation.catalog_clock.namespace, kind.slice(0, -1));
    return { revision: (reply.status === 'catalog_list' ? reply.pages[0] : reply).page.revision, rows };
}

async function deleteSet(c, name, ids) {
    const { rows, revision } = await catalog(c, 'projects');
    const matches = rows.filter(project => project.name === name);
    assert.ok(matches.length <= 1, 'The disposable Records set is ambiguous');
    if (!matches.length) return;
    const [set] = matches;
    const { rows: members } = await catalog(c, 'memberships', '--set', set.id, '--revision', String(revision));
    assert.ok(members.every(link => link.project_id === set.id && ids.includes(link.index_id)),
        'The disposable Records set contains an unrelated index');
    const operation = { operation: 'delete_project', id: set.id,
        expected_definition_revision: set.definition_revision, expected_scope_revision: set.scope_revision,
        expected_defaults_revision: set.defaults_revision };
    try {
        await c.cli(['library', 'change', '--operation', JSON.stringify(operation), '--yes', '--confirm', name]);
    } catch (error) {
        await c.record('records-set-delete-error', { error: error.message });
    }
    const after = await catalog(c, 'projects');
    assert.ok(!after.rows.some(project => project.id === set.id || project.name === name),
        'The disposable Records set still exists');
}

async function withRecordProject(c, dirs, exercise, { verifyTransferRetirement = false } = {}) {
    const contexts = [];
    const name = 'records-suite-' + incarnation();
    const indexes = [];
    let setSubmitted = false;
    const instance = verifyTransferRetirement ? (await c.cli(['service','health'])).observation : null;
    try {
        for (const { slot, fixtureName, directory } of dirs) {
            const fixtureCase = { directory, fixtureName, input: c.input,
                cli: c.cli.bind(c), record: (label, value) => c.record(slot + '-' + label, value) };
            contexts.push(fixtureCase);
            const index = await createFixtureIndex(fixtureCase);
            indexes.push({ id: index.id, sourceId: fixtureCase.fixture.sourceId, binding: fixtureCase.fixture.review.draft.request.registration.binding, name: index.name });
        }
        const ids = indexes.map(index => index.id).sort();
        setSubmitted = true;
        await c.cli(['library', 'set-create', '--name', name, ...ids.flatMap(id => ['--index', id]), '--yes']);
        const projects = await catalog(c, 'projects');
        const matches = projects.rows.filter(project => project.name === name);
        assert.equal(matches.length, 1, 'The reviewed Records set is missing');
        const [project] = matches;
        const { rows: memberships } = await catalog(c, 'memberships', '--set', project.id,
            '--revision', String(projects.revision));
        assert.equal(memberships.length, indexes.length);
        for (const index of indexes) {
            const member = memberships.find(row => row.index_id === index.id);
            assert.equal(member?.project_id, project.id);
            assert.deepEqual(member.rules.map(({ at, mode }) => ({ at, mode })),
                [{ at: { index_id: index.id, source_root_id: index.sourceId, path: '' }, mode: 'subtree' }]);
        }
        const selection = { namespace: c.input.health.observation.catalog_clock.namespace,
            expected_catalog_revision: projects.revision, project_ids: [project.id], index_ids: ids };
        await exercise({ name, project: project.id, selection, indexes });
    } finally {
        const errors = [];
        if (c.fixtureWindowUnverified) {
            errors.push(new Error('Private editor settlement is unverified'));
        } else if (setSubmitted) {
            try { await deleteSet(c, name, indexes.map(index => index.id)); }
            catch (error) { errors.push(error); }
        }
        if (!c.fixtureWindowUnverified) {
            for (const fixtureCase of contexts.reverse()) {
                try { await retireFixtureIndex(fixtureCase); }
                catch (error) { errors.push(error); }
            }
        }
        if (instance) {
            try {
                const after = (await c.cli(['service','health'])).observation;
                assert.equal(after.instance,instance.instance,'service_restarted_during_retirement');
                assert.equal(after.process_id,instance.process_id,'service_process_changed_during_retirement');
                await c.record('transfer-retirement-instance',{instance:after.instance,process_id:after.process_id});
            } catch (error) { errors.push(error); }
        }
        await c.record('records-fixture-cleanup', { removable: errors.length === 0, set: name,
            indexes: indexes.map(index => index.id), errors: errors.map(error => error.message) });
        if (errors.length) {
            const failure = new AggregateError(errors, 'Records fixture cleanup could not be verified. ' +
                errors.map(error => error.message).join(' / '));
            failure.recordsCleanup = true;
            throw failure;
        }
    }
}

async function ownerRequest(c, label, request, refusal) {
    await c.record(label + '-request', request);
    const result = await new Promise(resolve => {
        const child = execFile(c.input.airk, ['records', 'owner', '--output', 'json'],
            { cwd: c.directory, windowsHide: true, timeout: 45_000, maxBuffer: 4 * 1024 * 1024 },
            (error, stdout, stderr) => resolve({ code: error ? (error.code ?? error.signal ?? 'failed') : 0, stdout, stderr }));
        child.stdin.on('error', () => {}); // The native exit and stderr are retained if it closes early.
        child.stdin.end(JSON.stringify(request));
    });
    await c.record(label + '-response', result);
    if (refusal) {
        assert.notEqual(result.code, 0, 'Expected an owner refusal');
        assert.match(result.stderr, refusal);
        return;
    }
    assert.equal(result.code, 0, result.stderr);
    return JSON.parse(result.stdout);
}

async function cite(c, index) {
    const sourcePath = 'observatory.md';
    let info = readBody(await c.cli(['tools', 'call', 'airk_file_info', '--index', index.id,
        '--args', JSON.stringify({ path: sourcePath, response_mode: 'full' })]));
    if (info.schema === 'airk.combined-read/1') {
        assert.equal(info.members.length, 1);
        assert.equal(info.members[0].index_id, index.id);
        info = readBody(info.members[0].result);
    }
    const content = info.content && !Array.isArray(info.content) ? info.content : info;
    const publication = content.read?.publication?.token ?? content.publication?.token;
    assert.ok(publication, 'The fixture file read omitted its indexed publication');
    assert.match(content.content_hash ?? '', /^[a-f0-9]{64}$/, 'The fixture file read omitted its content hash');
    return { id: incarnation(), locator: { index_id: index.id, source_root_id: index.sourceId,
        publication, source_relative_path: sourcePath, content_sha256: content.content_hash, lines: null } };
}

async function seedRecords(c, fixture) {
    const citations = await Promise.all(fixture.indexes.map(index => cite(c, index)));
    const notes = [];
    for (const [position, index] of fixture.indexes.entries()) {
        const id = incarnation();
        const evidence = position === 0 ? citations : [{ ...citations[1], id: incarnation() }];
        const title = 'Suite record ' + fixture.name + ' ' + (position + 1);
        const saved = await ownerRequest(c, 'seed-record-' + position, {
            action: 'project_disposition', project: fixture.project,
            request: { id, index_id: index.id, selection: fixture.selection,
                request: { action: 'save', disposition: 'hold_sign_off', author: 'Fixture reviewer', text: title, evidence } },
        });
        assert.equal(saved.status, 'saved');
        assert.equal(saved.id, id);
        assert.equal(saved.evidence_omitted, false);
        assert.deepEqual(saved.evidence.map(row => row.locator), evidence.map(row => row.locator));
        notes.push({ id, title, index_id: index.id, evidence });
    }
    return notes;
}

function browsePage(reply, project, limit, disclosure = 'titles_only') {
    const value = readBody(reply);
    assert.equal(value.schema, 'airk.workbench.read-work-list/2');
    const page = value.result;
    assert.equal(page.project_id, project);
    assert.equal(page.disclosure, disclosure);
    assert.ok(Array.isArray(page.records) && page.records.length <= limit);
    if (page.next_cursor !== null) assert.ok(typeof page.next_cursor === 'string' && page.next_cursor.length > 0);
    for (const row of page.records) {
        if (row.status === 'omitted') {
            assert.deepEqual(Object.keys(row).sort(), ['reason', 'status']);
            assert.ok(['outside_scope', 'scope_unverifiable'].includes(row.reason));
        } else {
            assert.equal(row.status, 'found');
            assert.ok(Number.isSafeInteger(row.saved_at_ms) && row.saved_at_ms > 0, 'a listed record says when it was saved');
            if (disclosure === 'titles_only') assert.equal(row.record.full_text, null);
        }
    }
    return page;
}

function assertBrowsedNotes(rows, notes) {
    assert.deepEqual(rows.map(row => [row.index_id, row.ref?.id, row.ref?.class]).sort(),
        notes.map(note => [note.index_id, note.id, reviewClass]).sort());
}

function assertCompleteBundle(bundle, note) {
    assert.equal(bundle.schema, 'airk.workbench.transfer/3');
    assert.deepEqual(bundle.manifest.classes, [reviewClass]);
    assert.deepEqual(bundle.manifest.omissions, []);
    assert.equal(bundle.manifest.origins.length, 2);
    assert.equal(bundle.items.length, 1);
    const [item] = bundle.items;
    assert.equal(item.id, note.id);
    assert.equal(item.encoding, 'multi_index');
    const locators = item.payload.body.references.map(row => row.locator);
    assert.equal(new Set(locators.map(locator => locator.origin_scope)).size, 2);
    assert.deepEqual(locators.map(({ publication, source_relative_path, content_sha256, lines }) =>
        ({ publication, source_relative_path, content_sha256, lines })), note.evidence.map(({ locator }) =>
        ({ publication: locator.publication, source_relative_path: locator.source_relative_path,
            content_sha256: locator.content_sha256, lines: locator.lines })));
}

function transferRequest(fixture, request, selection = fixture.selection) {
    return { action: 'project_transfer', scope: { project: fixture.project, selection }, request };
}

async function transferWithNative(c, fixture, note) {
    const run = (label, request) => ownerRequest(c, label, request);
    const narrow = { ...fixture.selection, index_ids: [note.index_id] };
    const preview = await run('preview-export', transferRequest(fixture, { operation: 'preview_export', class: reviewClass }));
    const reviewed = preview.items.find(row => row.id === note.id && row.index_id === note.index_id);
    assert.ok(reviewed && /^[a-f0-9]{64}$/.test(reviewed.snapshot), 'Mixed-index note was not reviewed');
    const output = path.join(c.directory, 'portable-transfer.json');
    const record = { id: note.id, index_id: note.index_id, kind: 'record', class: reviewClass, snapshot: reviewed.snapshot };
    const exported = await run('export-v3', transferRequest(fixture, { operation: 'export', classes: [reviewClass], output, record }));
    assert.equal(exported.status, 'exported');
    const bundle = JSON.parse(await fs.readFile(output, 'utf8'));
    assertCompleteBundle(bundle, note);

    const previewImport = { operation: 'preview_import', input: output, classes: [reviewClass] };
    const review = await run('preview-import', transferRequest(fixture, previewImport));
    const apply = { operation: 'apply_import', input: output, review: review.review };
    await ownerRequest(c, 'changed-scope-refusal', transferRequest(fixture, apply, narrow), /preview_changed/);
    const partial = await run('preview-narrow-import', transferRequest(fixture, previewImport, narrow));
    const resolutions = partial.plan.citation_resolutions[0].citations.map(row => row.resolution);
    assert.equal(resolutions[0].status, 'exact_revision');
    assert.deepEqual(resolutions[1], { status: 'unresolved', source_reason: 'index_unavailable_in_scope' });
    const narrowApply = transferRequest(fixture, { ...apply, review: partial.review }, narrow);
    const [item] = bundle.items;
    const key = { origin_scope: item.origin_scope, kind: item.kind, id: item.id };
    let imported = false;
    try {
        assert.equal((await run('import-v3', narrowApply)).result.items[0].outcome, 'imported');
        imported = true;
        const inventory = await c.cli(['service','inventory']);
        const roots = inventory.inventory.locations.filter(row => row.kind === 'state');
        assert.equal(roots.length,1,'archive_state_ambiguous');
        const archive = path.join(roots[0].path,'workbench-records','imports.sqlite3');
        const args = ['-B',path.join(__dirname,'private-archive.py'),'--read',archive];
        const check = await c.run(c.input.python,args,{timeout:10_000});
        assert.equal(check.code,0,'archive_version_probe_failed');
        assert.deepEqual(JSON.parse(check.stdout),[[1,'airk.workbench.import-store/4']]);
        await c.record('private-import-marker',{archive,marker:JSON.parse(check.stdout)});
        const reopened = await run('reopen-import', transferRequest(fixture, { operation: 'reopen_import', key }));
        assert.equal(reopened.status, 'found', 'imported_item_missing');
        assert.deepEqual(reopened.result.item, item, 'imported_portable_item_changed');
        const reexport = path.join(c.directory, 'portable-reexport.json');
        const retained = await run('reexport-v3', transferRequest(fixture, {
            operation: 'export', classes: [reviewClass], output: reexport, archive_origin: item.origin_scope,
        }));
        assert.equal(retained.status, 'exported');
        const roundTrip = JSON.parse(await fs.readFile(reexport, 'utf8'));
        assertCompleteBundle(roundTrip, note);
        assert.deepEqual(roundTrip.items, bundle.items, 'reexported_sender_item_changed');
        assert.deepEqual(roundTrip.manifest.origins, bundle.manifest.origins, 'reexported_sender_origins_changed');
        assert.equal((await run('retry-import', narrowApply)).result.items[0].outcome, 'already_imported');
    } finally {
        const removed = await ownerRequest(c, 'remove-imported-fixture', { action: 'remove_import', key });
        assert.ok(imported ? removed.status === 'removed' : ['removed','missing'].includes(removed.status),
            'The imported disposable item could not be removed');
        const reopened = await ownerRequest(c,'reopen-removed-fixture',transferRequest(fixture,{operation:'reopen_import',key},narrow));
        assert.equal(reopened.status,'missing','removed_fixture_still_present');
    }
}

module.exports = { reviewClass, readBody, withRecordProject, ownerRequest, seedRecords,
    browsePage, assertBrowsedNotes, assertCompleteBundle, transferWithNative };
