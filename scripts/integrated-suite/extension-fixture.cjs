// SPDX-License-Identifier: Apache-2.0
const fs = require('node:fs/promises');
const path = require('node:path');
const { setTimeout: delay } = require('node:timers/promises');
const { requireInput, samePath } = require('./extension-window.cjs');

const indexId = /^idx_[a-f0-9]{32}$/;
const readinessMs = 180_000;

function catalogRows(document, namespace, kind) {
    const pages = document.status === 'catalog_list' ? document.pages : [document];
    requireInput(pages?.length && pages.every(({ status, page }) =>
        status === 'catalog_page' && page?.namespace === namespace && page.revision === pages[0].page.revision) &&
        pages.at(-1).page.continuation === null, 'Expected all catalog pages from the bound installation');
    return pages.flatMap(({ page }) => page.items.filter(item => item.kind === kind).map(item => item.value));
}
function catalogIndexes(document, namespace) {
    return catalogRows(document, namespace, 'index');
}

function body(envelope) {
    return envelope.structuredContent ?? envelope;
}
function readyStatus(envelope, id) {
    let status = body(envelope);
    if (status.schema === 'airk.combined-read/1') {
        const [member] = status.members;
        if (status.members.length !== 1 || member.index_id !== id || member.is_error || !member.result) return false;
        status = body(member.result);
    }
    if (status.discovery_readiness?.failure || status.semantic_readiness?.failure ||
        ['failed', 'blocked'].includes(status.freshness?.state)) {
        throw Error('Native index readiness failed for ' + id);
    }
    return !envelope.isError && status.index_state === 'available' && Boolean(status.publication) &&
        status.discovery_readiness?.state === 'ready' &&
        ['ready', 'disabled'].includes(status.semantic_readiness?.state) &&
        !['pending', 'running'].includes(status.freshness?.state);
}

async function indexes(c) {
    const list = await c.cli(['library', 'list', '--all']);
    return catalogIndexes(list, c.input.health.observation.catalog_clock.namespace);
}
function matchesFixture(index, fixture) {
    return index.name === fixture.name && index.backing?.collection === fixture.name &&
        samePath(index.backing?.root, fixture.source) && samePath(index.backing?.data_root, fixture.data);
}
function requireFixtureReceipt(fixture, receipt) {
    requireInput(receipt?.stage === 'ready' && indexId.test(receipt.index_id) &&
        receipt.request_digest === fixture.review.request_digest && receipt.request?.name === fixture.name &&
        receipt.request.key?.namespace === fixture.namespace &&
        samePath(receipt.request.registration?.root, fixture.source) &&
        samePath(receipt.request.registration?.data_root, fixture.data) &&
        receipt.request.registration?.collection === fixture.name &&
        receipt.source_ids?.length === 1 && /^src_[a-f0-9]{32}$/.test(receipt.source_ids[0]),
        'The native setup receipt did not bind the reviewed private index');
    fixture.index = receipt.index_id;
    fixture.sourceId = receipt.source_ids[0];
}
async function observeIndex(c, index, timeout) {
    const response = await c.cli(['index', 'status', '--index', index], { timeout });
    return readyStatus(response, index);
}

async function createFixtureIndex(c) {
    const directory = path.join(c.directory, 'fixture');
    const name = c.fixtureName;
    requireInput(/^editor-fixture-[a-f0-9]{32}$/.test(name), 'Missing checked fixture directory name');
    const fixture = {
        name,
        source: path.join(directory, name),
        data: path.join(directory, 'data'),
        namespace: c.input.health.observation.catalog_clock.namespace,
    };
    c.fixture = fixture;
    await fs.writeFile(path.join(fixture.source, 'observatory.md'),
        '# Juniper Observatory\n\nThe fictional archive records a green lantern and a brass telescope.\n' + name + '\n', { flag: 'wx' });

    const review = await c.cli(['library', 'setup', '--name', fixture.name, '--root', fixture.source,
        '--data-dir', fixture.data, '--index-collection', fixture.name]);
    const request = review.draft?.request;
    requireInput(review.status === 'catalog_index_setup_draft' && review.draft.storage_action === 'claim_existing_empty_storage' &&
        /^[a-f0-9]{64}$/.test(review.request_digest) &&
        request?.key?.namespace === fixture.namespace && request.name === fixture.name &&
        request.registration?.collection === fixture.name && samePath(request.registration.root, fixture.source) &&
        samePath(request.registration.data_root, fixture.data) && request.sources?.length === 1 &&
        request.sources[0].owner === true && samePath(request.sources[0].canonical_path, fixture.source),
        'Native setup did not review the exact isolated source and empty storage');
    fixture.review = review;
    const draftFile = await c.record('fixture-draft', review);
    fixture.submitted = true;
    const applied = await c.cli(['library', 'setup-apply', '--draft-file', draftFile], { timeout: readinessMs });
    requireInput(applied.status === 'catalog_index_setup_applied', 'Private index setup did not return an applied receipt');
    requireFixtureReceipt(fixture, applied.receipt);

    const deadline = performance.now() + readinessMs;
    while (performance.now() < deadline) {
        const timeout = Math.max(1, Math.min(45_000, Math.floor(deadline - performance.now())));
        if (await observeIndex(c, fixture.index, timeout)) {
            const live = (await indexes(c)).find(index => index.id === fixture.index && !index.tombstone);
            requireInput(live && matchesFixture(live, fixture), 'Ready fixture no longer matches its setup receipt');
            return live;
        }
        await delay(Math.max(0, Math.min(1000, deadline - performance.now())));
    }
    throw Error('The private index did not reach readiness before the deadline');
}

async function removeFixtureSet(c, fixture) {
    const byIndex = await c.cli(['library', 'list', '--kind', 'memberships', '--index', fixture.index, '--all']);
    const [link, extra] = catalogRows(byIndex, fixture.namespace, 'membership');
    const revision = String((byIndex.status === 'catalog_list' ? byIndex.pages[0] : byIndex).page.revision);
    if (!link) {
        const projects = await c.cli(['library', 'list', '--kind', 'projects', '--revision', revision, '--all']);
        requireInput(!catalogRows(projects, fixture.namespace, 'project').some(project => project.name === fixture.name),
            'The private fixture set still exists with no membership');
        return null;
    }
    requireInput(!extra && /^prj_[a-f0-9]{32}$/.test(link.project_id) && link.index_id === fixture.index,
        'Expected one native index-set membership for the private fixture');
    const detail = await c.cli(['library', 'show', '--set', link.project_id, '--revision', revision]);
    const item = detail.detail?.item;
    const project = item?.value;
    requireInput(detail.status === 'catalog_detail' && detail.detail.namespace === fixture.namespace &&
        item?.kind === 'project' && project?.id === link.project_id && project.name === fixture.name,
        'The native index set does not match the private fixture');

    const bySet = await c.cli(['library', 'list', '--kind', 'memberships', '--set', project.id, '--revision', revision]);
    const [member, another] = catalogRows(bySet, fixture.namespace, 'membership');
    const [scope, otherScope] = member?.scope ?? [];
    requireInput(member?.index_id === fixture.index && member.project_id === project.id && !another && !otherScope &&
        scope?.source_root_id === fixture.sourceId && scope.kind === 'subtree' && scope.path === '',
        'Refusing to remove a fixture index set with other sources or members');

    // The reviewed mutation checks the same scope, defaults and definition
    // revisions. A newly attached member must not be deleted with the fixture.
    const operation = {
        operation: 'delete_project', id: project.id, expected_definition_revision: project.definition_revision,
        expected_scope_revision: project.scope_revision, expected_defaults_revision: project.defaults_revision,
    };
    try {
        const result = await c.cli(['library', 'change', '--operation', JSON.stringify(operation), '--yes', '--confirm', fixture.name]);
        requireInput(result.status === 'catalog_change' && result.steps?.some(step => step.status === 'catalog_applied' && step.receipt),
            'Native fixture index-set removal receipt is missing');
    } catch (error) {
        await c.record('fixture-set-delete-error', { set: project.id, error: error.message });
    }
    const settled = await c.cli(['library', 'show', '--set', project.id]);
    requireInput(settled.status === 'catalog_detail' && settled.detail?.namespace === fixture.namespace &&
        settled.detail.item === null, 'The private index set still has a live catalog entry');
    return project.id;
}

async function retireFixtureIndex(c) {
    const fixture = c.fixture;
    if (!fixture?.submitted) {
        await c.record('fixture-cleanup', { removable: true });
        return;
    }

    if (!fixture.index) {
        // An interrupted Apply is reconciled by its original receipt without replay.
        const { caller, key } = fixture.review.draft.request;
        const file = await c.record('fixture-lookup', { catalog_index_setup_receipt: { caller, key } });
        const lookup = await c.cli(['service', 'rpc', '--request-file', file]);
        requireInput(lookup.status === 'catalog_index_setup_receipt' && lookup.receipt,
            'Private index setup is unsettled. Keep the fixture and inspect the original receipt');
        requireFixtureReceipt(fixture, lookup.receipt);
    }

    const before = (await indexes(c)).find(index => index.id === fixture.index && !index.tombstone);
    requireInput(fixture.index !== c.input.index?.id && before && matchesFixture(before, fixture),
        'The index to retire differs from the owned fixture');
    const set = await removeFixtureSet(c, fixture);
    let receipt;
    try {
        const outcome = await c.cli(['library', 'retire', '--index', fixture.index, '--yes', '--confirm', fixture.name]);
        receipt = outcome.steps?.find(step => step.status === 'catalog_applied')?.receipt;
        requireInput(outcome.status === 'catalog_change' && receipt, 'Native retirement receipt is missing');
    } catch (error) {
        await c.record('fixture-index-retire-error', { index: fixture.index, error: error.message });
    }
    const matches = (await indexes(c)).filter(index => index.id === fixture.index || matchesFixture(index, fixture));
    requireInput(matches.length === 1 && matches[0].id === fixture.index && matches[0].tombstone,
        'Could not verify the private index tombstone');
    await c.record('fixture-cleanup', { removable: true, index: fixture.index, set, receipt });
}

module.exports = { catalogIndexes, catalogRows, retireFixtureIndex, createFixtureIndex };
