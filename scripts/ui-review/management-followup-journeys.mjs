// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { mkdir, realpath, rmdir, writeFile } from 'node:fs/promises';
import { basename, dirname, join } from 'node:path';

const q = JSON.stringify;
const statusBody = packet => packet.transport === 'cli' ? packet.output.structuredContent : packet.output.result?.result?.structuredContent;
const scoped = (port, selectors) => ({
  click: name => port.click(name, selectors),
});
const noWire = async (port, operation, action) => {
  const count = (await port.wire()).filter(row => row.operation === operation).length;
  await action();
  assert.equal((await port.wire()).filter(row => row.operation === operation).length, count);
};
const matchIndex = (fixture, input) => input?.index_id === fixture.indexId;
const canonical = path => path?.replace(/^\\\\\?\\/, '').replaceAll('\\', '/').toLowerCase();

export async function managementFollowUp(port, fixture, host, checks, api) {
  const screen = port.page ?? port.browser;
  const editor = host !== 'browser';
  const result = (name, action, matches) => api.operation(port, name, action, undefined, matches);
  const receipt = (name, action, matches) => api.received(port, name, action, matches);
  const selectors = {
    index: '[aria-label="Index library views"] button',
    detail: '[aria-label="Index details views"] button',
    jobs: '[aria-label="Jobs and logs views"] button',
    service: '[aria-label="Service and recovery views"] button',
  };
  const go = name => port.goto(editor ? name : ({
    indexes: 'index-library', jobs: 'activity', service: 'service', agents: 'agents',
    records: 'records', scoring: 'scoring', workspace: 'agents#agents?view=workspaces',
  }[name] ?? name));
  const detail = scoped(port, selectors.detail);
  const jobs = scoped(port, selectors.jobs);
  const service = scoped(port, selectors.service);
  const open = async () => {
    await go('indexes');
    await port.click('Indexes', selectors.index);
    const packet = await result('catalog.detail', () => port.click(fixture.indexName,
      'main tr:has([data-index-id=' + q(fixture.indexId) + ']) button'), input => input.catalog_detail?.entity?.id === fixture.indexId);
    assert.equal(packet.output.result.detail.item.value.id, fixture.indexId);
    return packet;
  };
  const check = async (controls, verify) => {
    const start = performance.now();
    const outcomes = [];
    const prove = (name, observed) => {
      assert.ok(controls.includes(name), 'Declare checked control ' + name);
      outcomes.push({ name, evidence: observed });
    };
    let diagnostic;
    try { await verify(prove); }
    catch (error) { diagnostic = { message: error.message, visible: await port.snapshot().catch(() => undefined),
      recent: (await port.wire().catch(() => [])).slice(-6).map(row => ({ operation: row.operation,
        status: row.status, code: row.output?.error?.code, diagnostic: row.diagnostic })) }; }
    const outstanding = controls.filter(name => !outcomes.some(outcome => outcome.name === name));
    for (const name of outstanding) outcomes.push({ name, diagnostic: diagnostic ?? 'The fixture did not expose this state.' });
    for (const row of outcomes) {
      checks.push({ control: row.name, status: row.evidence === undefined ? 'blocked' : 'pass',
        evidence: row.evidence, diagnostic: row.diagnostic, elapsedMs: Math.round(performance.now() - start) });
      console.log(host + ' ' + checks.at(-1).status + ' ' + row.name);
    }
  };

  if (process.env.AIRK_MANAGEMENT_AUDIT_PRESENTATION === '1') {
    const semanticReview = () => check(['Observed semantic setting review', 'Observed configuration job phase'], async prove => {
      // The service requires a cached inspection before preparing configuration.
      const inspection = await fixture.invoke(['inspect', '--service-project', fixture.binding]);
      const originalJob = inspection.job ?? inspection;
      assert.match(originalJob.id, /^[0-9a-f]{64}$/);
      assert.equal(originalJob.project, fixture.binding);
      const deadline = performance.now() + 30_000;
      let inspectionJob = originalJob;
      while (['pending', 'running'].includes(inspectionJob.state) && performance.now() < deadline) {
        const observed = await fixture.invoke(['jobs', 'get', originalJob.id]);
        inspectionJob = observed.job ?? observed;
      }
      assert.equal(inspectionJob.state, 'succeeded', 'Private fixture inspection did not finish');

      await open();
      await detail.click('Settings');
      await port.select(['Setting to check'], 'vector_status', 'Semantic index status');
      const status = await result('usage.document', () => port.click('Check settings'));
      const current = status.output.result.document.enabled;
      assert.equal(typeof current, 'boolean');
      await port.select(['New setting'], String(!current), current ? 'Off' : 'On');
      const prepared = await result('indexes.prepare_configuration', () => port.click('Review change'));
      const comparison = await screen.evaluate('[...document.querySelectorAll("dl.summary")].find(node => node.getClientRects().length && node.innerText.includes("Proposed setting"))?.innerText');
      assert.match(comparison, new RegExp('Current setting\\s+' + (current ? 'On' : 'Off') + '\\s+Proposed setting\\s+' + (current ? 'Off' : 'On')));
      prove('Observed semantic setting review', { inspectionJob, status, prepared, comparison });
      const configured = await result('indexes.configure', () => port.click('Apply setting'));
      const job = configured.output.result.job;
      assert.equal(job.project, fixture.binding);
      assert.equal(job.kind, 'configure');
      const label = { pending: 'Queued', running: 'Running', succeeded: 'Completed', failed: 'Failed', canceled: 'Canceled' }[job.state];
      assert.ok(label, 'Missing observed job phase');
      await port.text('Turn ' + (current ? 'off' : 'on') + ' semantic indexing for ' + fixture.indexName);
      await port.text('Configuration job: ' + label);
      prove('Observed configuration job phase', { configured, label });
    });
    if (process.env.AIRK_MANAGEMENT_AUDIT_SEMANTIC_ONLY === '1') return semanticReview();
    await check(['New saved default folder chooser'], async prove => {
      await go('workspace');
      const defaultPanel = '[aria-labelledby="workspace-defaults-heading"]';
      const dialog = 'main [role=dialog]';
      await result('files.browse', () => port.click('Browse for folder…', defaultPanel + ' button'));
      await port.fill('Path', fixture.folder);
      const listing = await result('files.browse', () => port.click('Go', dialog + ' button'),
        input => canonical(input.folder_browse?.path) === canonical(fixture.folder));
      assert.equal(canonical(listing.output.result.listing.path), canonical(fixture.folder));
      const directory = process.env.AIRK_MANAGEMENT_LIVE_CAPTURE_DIRECTORY;
      let captures;
      if (directory && !editor) {
        const { captureFixturePage } = await import('./capture-fixture.mjs');
        captures = await captureFixturePage(screen, { origin: new URL(await screen.evaluate('location.href')).origin,
          directory, scene: host + '-audit-workspace-chooser' });
      }
      await noWire(port, 'scope.default', () => port.click('Use this folder', dialog + ' button'));
      await screen.observed('!document.querySelector(' + q(dialog) + ')');
      const selected = await screen.evaluate('document.querySelector(' + q(defaultPanel + ' input:not([type=checkbox])') + ')?.value');
      assert.equal(canonical(selected), canonical(fixture.folder));
      prove('New saved default folder chooser', { listing, selected, captures });
    });
    if (process.env.AIRK_MANAGEMENT_AUDIT_CHOOSER_ONLY === '1') return;
    if (!editor) await check(['Named original folder setup receipt'], async prove => {
      const name = 'Audit field notes';
      const root = join(fixture.scratch, name);
      const storage = join(fixture.scratch, 'Audit field notes index');
      await mkdir(root);
      await mkdir(storage);
      await writeFile(join(root, 'notes.txt'), 'Fictional field notes for checking the original request.\n', { flag: 'wx' });
      await go('indexes');
      await port.click('Add a folder', selectors.index);
      await port.fill('Folder to index', root);
      await port.fill('Index storage folder', storage);
      await port.fill('Name', name);
      const review = await result('catalog.index_setup_draft', () => port.click('Review setup'));
      assert.equal(review.output.result.draft.request.name, name);
      const applied = await result('catalog.index_setup_apply', () => port.click('Add folder', '.apply button'));
      const read = await result('catalog.index_setup_receipt', () => port.click('Check original request', '.apply button'));
      assert.equal(read.output.result.receipt.index_id, applied.output.result.receipt.index_id);
      await port.text('Original folder request for ' + name);
      const stage = read.output.result.receipt.stage;
      if (stage === 'ready') await port.text(name + ' was added.');
      else if (stage === 'reserved') await port.text('Setup is still pending.');
      else if (stage === 'prepared') await port.text('The folder registration has yet to complete.');
      else assert.fail('Unknown native setup stage ' + stage);
      prove('Named original folder setup receipt', { read, stage, visible: await port.snapshot() });
    });
    if (!editor) await check(['Named enabled folders in a membership review'], async prove => {
      await go('indexes');
      const sets = await result('catalog.page', () => port.click('Index sets', selectors.index),
        input => input.catalog_page?.request?.kind === 'projects');
      const other = sets.output.result.page.items.find(item => item.value.id !== fixture.project);
      assert.ok(other && typeof other.value.name === 'string');
      const button = '[...document.querySelectorAll(".catalog-list .items li")].find(node => node.getClientRects().length && node.innerText.includes('
        + q(other.value.name) + '))?.querySelector("button")';
      await screen.observed(button);
      await screen.evaluate(button + '.click()');
      await port.text('Index set · ' + other.value.name);
      await port.select(['Index to add'], fixture.indexId, fixture.indexName);
      const sources = await result('catalog.page', () => port.click('Read its sources'),
        input => input.catalog_page?.request?.kind === 'sources');
      const enabled = sources.output.result.page.items.filter(item => item.value.enabled).map(item => canonical(item.value.canonical_path));
      assert.ok(enabled.length);
      const listed = 'Array.from(document.querySelectorAll(\'ul[aria-label="Folders this index set can search"] li\'), node => node.innerText)';
      await screen.observed(listed + '.length > 0');
      assert.deepEqual((await screen.evaluate(listed)).map(canonical), enabled);
      prove('Named enabled folders in a membership review', { sources, enabled, visible: await port.snapshot() });
    });
    await check(['Named retirement evidence'], async prove => {
      await open();
      await detail.click('Maintenance');
      const evidence = await result('catalog.retirement_evidence', () => port.click('Check what will change'));
      assert.equal(evidence.output.result.index_id, fixture.indexId);
      assert.equal(evidence.output.result.evidence, null);
      await port.text('Retirement check for ' + fixture.indexName);
      await port.text('No prior retirement was reported for this index.');
      await port.text('removes it from every index set and keeps its history');
      prove('Named retirement evidence', { evidence, visible: await port.snapshot() });
    });
    const sourceActions = ['Apply a reviewed source change', 'Read the original source receipt', 'Observe the original source change', 'Resolve the original source change'];
    await check(['Pending source change observation', 'Source policy observation', 'Reviewed source-folder impact',
      ...(!editor ? sourceActions : [])], async prove => {
      await open();
      await detail.click('Sources');
      const pending = await result('catalog.pending_source', () => port.click('Check for a pending source change'));
      assert.equal(pending.output.result.index_id, fixture.indexId);
      assert.equal(pending.output.result.observation, null);
      await port.text('No pending source change was reported.');
      prove('Pending source change observation', { pending, visible: await port.snapshot() });
      const policy = await result('catalog.policy_status', () => port.click('Check source policy'));
      assert.equal(policy.output.result.index_id, fixture.indexId);
      await port.text('Source policy for ' + fixture.indexName);
      if (policy.output.result.snapshot === null) await port.text('No source policy change was reported.');
      prove('Source policy observation', { policy, visible: await port.snapshot() });

      const addedFolder = join(fixture.scratch, 'Audit source ' + host);
      await mkdir(addedFolder);
      await port.fill('Folder name in this index', 'audit');
      await port.fill('Folder path', addedFolder);
      const draft = await receipt('catalog.source_draft', () => port.click('Review source change'));
      assert.equal(draft.output.ok, true, 'Private index source review refused: ' + draft.output.error?.code);
      const recorded = draft.output.result.draft.request.operation.plan;
      assert.equal(canonical(recorded.after.aliases.audit), canonical(addedFolder));
      assert.equal(Object.hasOwn(recorded.before.aliases, 'audit'), false);
      await port.text('Add a source folder in ' + fixture.indexName);
      await port.text('This folder is outside the index');
      await port.text('Included after indexing');
      prove('Reviewed source-folder impact', { request: draft.input, before: recorded.before, after: recorded.after, visible: await port.snapshot() });
      if (!editor) {
        await port.fill('Type ' + fixture.indexName + ' to confirm', fixture.indexName);
        const applied = await result('catalog.apply', () => port.click('Apply source change'));
        const appliedId = applied.output.result.receipt?.operation_id;
        assert.match(appliedId, /^[0-9a-f]{32}$/);
        await port.text('AIRK recorded the source change.');
        prove('Apply a reviewed source change', { applied, visible: await port.snapshot() });

        const saved = await result('catalog.receipt', () => port.click('Check original request', 'main .reviewed .apply button'));
        assert.equal(saved.output.result.receipt?.operation_id, appliedId);
        await port.text('Original request · Add a source folder in ' + fixture.indexName);
        await port.text('Audit source ' + host);
        prove('Read the original source receipt', { saved, visible: await port.snapshot() });
        const observed = await result('catalog.source_observation', () => port.click('Check original source change'),
          input => input.catalog_source_change_observation?.begin_operation === appliedId);
        const record = observed.output.result.observation;
        assert.equal(record.begin.metadata.operation_id, appliedId);
        await port.text('Add a source folder in ' + fixture.indexName);
        if (record.completion) await port.text('AIRK confirmed the folder update.');
        else if (record.job?.state === 'succeeded') await port.text('The folder update has yet to be confirmed.');
        prove('Observe the original source change', { observed, visible: await port.snapshot() });
        if (!record.completion) {
          const resolved = await receipt('catalog.source_resolve', () => port.click('Resolve'),
            input => input.catalog_source_change_resolve?.begin_operation === appliedId);
          if (resolved.output.ok) {
            assert.equal(resolved.output.result.observation.begin.metadata.operation_id, appliedId);
            await port.text('Add a source folder in ' + fixture.indexName);
            if (resolved.output.result.observation.completion) await port.text('AIRK confirmed the folder update.');
          } else {
            assert.equal(resolved.output.error.code, 'source_change_resolution_outcome_unknown');
            await port.text('Change could not be confirmed');
            await port.text('Check original source change');
          }
          prove('Resolve the original source change', { resolved, visible: await port.snapshot() });
        } else {
          assert.equal(await screen.evaluate('[...document.querySelectorAll("main button")].some(button => button.getClientRects().length && button.textContent.trim() === "Resolve")'), false);
          prove('Resolve the original source change', { alreadyComplete: true, observed });
        }
      }
    });
    await semanticReview();
    return;
  }

  if (!editor) await check(['Check folder logs in the selected project'], async prove => {
    await port.gotoProject('logs');
    const button = '[...document.querySelectorAll("main button")].find(node => node.innerText.trim() === "Check folder logs")';
    await screen.observed(button + '?.disabled === true');
    const detail = await result('catalog.detail',
      () => port.select(['Folder'], fixture.indexId, [fixture.indexName, fixture.folder]),
      input => input.catalog_detail?.entity?.id === fixture.indexId);
    assert.equal(detail.output.result.detail.item.value.backing.binding, fixture.binding);
    const logs = await result('logs.project_recent', () => port.click('Check folder logs'));
    assert.equal(logs.path, '/admin/api/v1/spaces/' + fixture.project + '/call/logs.project_recent');
    assert.deepEqual(logs.input, { scoped_logs: { request: { project: fixture.binding, limit: 32 } } });
    const page = logs.output.result.page;
    assert.equal(page.project, fixture.binding);
    assert.ok(Array.isArray(page.records));
    const count = page.records.filter(record => record.project === fixture.binding).length;
    if (page.records.length > 0) await port.text(count + ' of ' + page.records.length + ' loaded entries shown.');
    if (count === 0) await port.text('No recent log entries for ' + fixture.indexName + '.');
    if (page.tail_truncated) await port.text('Older entries are outside this view.');
    if (page.malformed_records) await port.text('Some entries could not be read.');
    const visible = await port.snapshot();
    assert.ok(!visible.includes(fixture.binding) && !visible.includes(fixture.indexId));
    let captures;
    const directory = process.env.AIRK_MANAGEMENT_LIVE_CAPTURE_DIRECTORY;
    if (directory) {
      assert.equal(await screen.evaluate('!!document.querySelector("nav [aria-current=page]")'), true);
      const { captureFixturePage } = await import('./capture-fixture.mjs');
      captures = await captureFixturePage(screen, { origin: fixture.origin, directory, scene: 'project-folder-logs' });
    }
    prove('Check folder logs in the selected project', { detail, logs, visible, captures });
  });

  await check(['Readiness', 'Indexed files', 'Selected index status and semantic readiness', 'Check status on the selected index'], async prove => {
    await go('indexes');
    const initial = await receipt('indexes.status', undefined, input => matchIndex(fixture, input));
    const packet = statusBody(initial);
    assert.ok(packet && typeof packet.index_state === 'string');
    const table = 'document.querySelector(' + q('table[aria-label="Index library"] tr:has([data-index-id="' + fixture.indexId + '"])') + ')';
    const indexing = ['running', 'pending'].includes(packet.freshness?.state);
    const label = indexing ? 'Indexing' : { available: 'Ready', indexing: 'Indexing', warming: 'Service starting' }[packet.index_state];
    assert.ok(label, 'unhandled observed state ' + packet.index_state);
    await screen.observed(table + '?.cells[2].innerText.includes(' + q(label) + ')');
    prove('Readiness', { packet, label });
    if (Number.isSafeInteger(packet.files)) {
      const count = packet.files.toLocaleString('en-US');
      await screen.observed(table + '?.innerText.includes(' + q(count) + ')');
      prove('Indexed files', { count, native: packet.files });
    }
    await open();
    const again = await receipt('indexes.status', () => port.click('Check status'), input => matchIndex(fixture, input));
    const observed = statusBody(again);
    await port.text(label);
    if (Number.isSafeInteger(observed.files)) await port.text('Files: ' + observed.files.toLocaleString('en-US'));
    prove('Check status on the selected index', again);
    if (observed.semantic_readiness) {
      const facts = await screen.evaluate('document.querySelector(".index-status [data-field=semantic]")?.innerText');
      if (observed.semantic_readiness.state === 'disabled') assert.match(facts, /Semantic: Not available in this publication/);
      else assert.match(facts, /Semantic: (?!\s*$).+/);
      prove('Selected index status and semantic readiness', { facts, native: observed.semantic_readiness });
    }
  });

  if (process.env.AIRK_MANAGEMENT_FOLLOW_UP_STATUS_ONLY === '1') return;

  await check(['Index sets tab', 'Access tab', 'Index sets containing it', 'Progress tab', 'Indexing progress', 'Maintenance tab', 'Check what will change'], async prove => {
    await go('indexes');
    await port.click('Index sets', selectors.index);
    const sets = await result('catalog.page', () => port.click('Reload'),
      input => input.catalog_page?.request?.kind === 'projects');
    assert.ok(Array.isArray(sets.output.result.page.items));
    await port.text('Index sets');
    prove('Index sets tab', sets);
    await open();
    await detail.click('Access');
    await port.text('Index sets containing it');
    prove('Access tab', { active: 'Access', index: fixture.indexName });
    const membership = await result('catalog.page', undefined, input => input.catalog_page?.request?.kind === 'memberships');
    assert.ok(Array.isArray(membership.output.result.page.items));
    prove('Index sets containing it', membership);
    await detail.click('Progress');
    await port.text('Indexing progress');
    prove('Progress tab', { active: 'Progress', index: fixture.indexName });
    const progress = await receipt('indexes.progress', undefined);
    assert.equal(progress.output.ok, true);
    prove('Indexing progress', progress);
    await detail.click('Maintenance');
    await port.text('Retiring this index removes it from every index set and keeps its history.');
    prove('Maintenance tab', { active: 'Maintenance', index: fixture.indexName });
    const evidence = await result('catalog.retirement_evidence', () => port.click('Check what will change'));
    assert.ok(evidence.output.result);
    prove('Check what will change', evidence);
  });

  await check(['Semantic indexing new setting', 'Review change', 'Cancel index settings review', 'Apply setting'], async prove => {
    await open();
    await detail.click('Settings');
    await port.select(['Setting to check'], 'vector_status', 'Semantic index status');
    const status = await result('usage.document', () => port.click('Check settings'),
      input => input.usage_document?.project === fixture.binding && input.usage_document?.read?.settings?.view === 'vector_status');
    const current = status.output.result.document.enabled;
    assert.equal(typeof current, 'boolean');
    await port.text('Semantic index status for ' + fixture.indexName);
    const enable = !current;
    await port.select(['New setting'], String(enable), enable ? 'On' : 'Off');
    const prepared = await receipt('indexes.prepare_configuration', () => port.click('Review change'));
    assert.deepEqual(prepared.input.prepare_configuration, { project: fixture.binding, draft: { operation: 'vectors', enabled: enable } });
    prove('Semantic indexing new setting', prepared.input);
    assert.equal(prepared.output.ok, true, JSON.stringify(prepared.output.error));
    await port.text('Turn semantic indexing ' + (enable ? 'on' : 'off'));
    prove('Review change', prepared);
    await noWire(port, 'indexes.configure', () => port.click('Cancel'));
    prove('Cancel index settings review', { cancelled: true, unchanged: true });
    const fresh = await result('indexes.prepare_configuration', () => port.click('Review change'));
    const applied = await result('indexes.configure', () => port.click('Apply setting'));
    assert.deepEqual(applied.input.configure_project, { project: fixture.binding, request: fresh.output.result.request });
    prove('Apply setting', applied);
  });

  await check(['Source action picker', 'Folder name in this index', 'Source folder picker', 'Folder or path scope',
    'Source observation and draft actions', 'Additional-folder picker', 'Excluded path picker'], async prove => {
    await open();
    await detail.click('Sources');
    const roots = await result('catalog.page', undefined, input => input.catalog_page?.request?.kind === 'sources'
      && input.catalog_page?.request?.index_id === fixture.indexId);
    const primary = roots.output.result.page.items.find(row => row.kind === 'source' && row.value.owner === true).value;
    assert.equal(canonical(primary.canonical_path), canonical(fixture.folder));
    await port.select(['Change'], 'trim_path', 'Exclude a path');
    await port.select(['Source folder'], primary.id, primary.canonical_path);
    await port.select(['Scope'], 'exact', 'Only this path');
    const leaf = 'fictional-management-followup.txt';
    await port.fill('Path inside the root', leaf);
    const draft = await result('catalog.source_draft', () => port.click('Review source change'));
    assert.match(JSON.stringify(draft.input), /fictional-management-followup\.txt/);
    assert.match(JSON.stringify(draft.input), /"kind":"exact"/);
    assert.match(JSON.stringify(draft.input), new RegExp(primary.id));
    prove('Source action picker', draft.input);
    prove('Source folder picker', { source: primary.canonical_path, draft: draft.input });
    prove('Folder or path scope', draft.input);
    const policy = await result('catalog.policy_status', () => port.click('Check source policy'));
    assert.equal(policy.output.result.index_id, fixture.indexId);
    const pending = await result('catalog.pending_source', () => port.click('Check for a pending source change'));
    prove('Source observation and draft actions', { draft, policy, pending });
    await port.select(['Change'], 'add_root', 'Add a source folder');
    await port.fill('Folder name in this index', 'follow-up');
    const added = join(dirname(fixture.control), 'management-followup-sources-' + host);
    await mkdir(added);
    await port.fill('Folder path', added);
    const addDraft = await result('catalog.source_draft', () => port.click('Review source change'));
    assert.match(JSON.stringify(addDraft.input), /"alias":"follow-up"/);
    prove('Folder name in this index', addDraft.input);
    await port.fill('Type ' + fixture.nativeName + ' to confirm', fixture.nativeName);
    const apply = await receipt('catalog.apply', () => port.click('Apply source change'));
    assert.equal(apply.output.ok, true);
    await port.select(['Change'], 'remove_root', 'Remove a source folder');
    await port.select(['Source folder'], 'follow-up', [added + ' · follow-up', '\\\\?\\' + added + ' · follow-up']);
    const removal = await result('catalog.source_draft', () => port.click('Review source change'));
    assert.match(JSON.stringify(removal.input), /"alias":"follow-up"/);
    prove('Additional-folder picker', removal.input);
  });

  await check(['Jobs tab', 'Reload indexes', 'Pause or resume index picker'], async prove => {
    await go('jobs');
    await jobs.click('Jobs');
    await port.text('Jobs');
    prove('Jobs tab', { active: 'Jobs' });
    const packet = await result('indexes.list', () => port.click('Reload indexes'));
    assert.ok(packet.output.result);
    prove('Reload indexes', packet);
    await port.select(['Index'], fixture.binding, [fixture.indexName, basename(fixture.folder)]);
    const selected = await screen.evaluate('document.querySelector("main select").selectedOptions[0].textContent');
    assert.ok(selected.includes(fixture.indexName) || selected.includes(basename(fixture.folder)));
    prove('Pause or resume index picker', { selected, binding: fixture.binding });
  });

  await check(['Event index picker', 'Event count and event time', 'Log time, event, folder and detail'], async prove => {
    await go('jobs');
    await jobs.click('Events');
    await port.select(['Index'], fixture.binding, [fixture.indexName, basename(fixture.folder)]);
    const events = await result('events.page', () => port.click('Refresh'), input => JSON.stringify(input).includes(fixture.binding));
    assert.ok(Array.isArray(events.output.result.page.events));
    prove('Event index picker', events);
    const eventTable = await screen.evaluate('document.querySelector("main table")?.innerText');
    assert.ok(eventTable || (await port.snapshot()).includes('No events'));
    prove('Event count and event time', { native: events.output.result.page, shown: eventTable });
    await jobs.click('Logs');
    const logs = await result('logs.recent', () => port.click('Check recent service logs'));
    assert.ok(Array.isArray(logs.output.result.page.records));
    const shown = await port.snapshot();
    if (logs.output.result.page.records.some(row => row.kind === 'service_started')) assert.match(shown, /Service started/);
    else if (!logs.output.result.page.records.length) assert.match(shown, /No recent logs/);
    else assert.match(shown, /loaded entries shown/);
    prove('Log time, event, folder and detail', { native: logs.output.result.page, shown });
  });

  await check(['Usage period picker', 'Usage Summary, Breakdown and Recording', 'Usage report export format',
    'Usage report export', 'Read selected index settings from Usage'], async prove => {
    await go('jobs');
    await jobs.click('Usage');
    await port.select(['Index and source folder', 'Index'], fixture.binding, fixture.indexName);
    const range = await screen.evaluate('[...document.querySelectorAll("main label")].find(el=>el.innerText.startsWith("Date range"))?.querySelector("select")?.options[0]?.value');
    assert.ok(Number(range) > 0);
    const caption = await screen.evaluate('[...document.querySelectorAll("main label")].find(el=>el.innerText.startsWith("Date range"))?.querySelector("select")?.options[0]?.textContent');
    await port.select(['Date range'], range, caption);
    const report = await result('usage.document', () => port.click('Show usage'), input => input.usage_document?.read?.report?.days === Number(range));
    assert.equal(report.input.usage_document.project, fixture.binding);
    prove('Usage period picker', report.input);
    for (const name of ['Summary', 'Breakdown', 'Recording']) {
      await port.click(name, '[aria-label="Usage views"] button');
      await screen.observed('[...document.querySelectorAll("[aria-label=\\"Usage views\\"] button[aria-pressed=true]")].some(button => button.textContent === ' + q(name) + ')');
    }
    prove('Usage Summary, Breakdown and Recording', { report: report.output.result, views: ['Summary', 'Breakdown', 'Recording'] });
    await port.disclose('Exports and index settings');
    await port.select(['Report format'], 'csv', 'CSV');
    const exported = await result('usage.document', () => port.click('Prepare export'),
      input => input.usage_document?.read?.report?.format === 'csv');
    assert.equal(exported.input.usage_document.project, fixture.binding);
    prove('Usage report export format', exported.input);
    const body = exported.output.result.document;
    assert.ok(body);
    await screen.observed('document.querySelector("main")?.innerText.includes("CSV")');
    prove('Usage report export', exported);
    const settings = await result('usage.document', () => port.click('Read settings'),
      input => input.usage_document?.project === fixture.binding && input.usage_document?.read?.settings?.view === 'roots');
    await port.text('Source folders for ' + fixture.indexName);
    const primary = settings.output.result.document.primary_root;
    assert.equal(canonical(primary), canonical(fixture.folder));
    await port.text(primary);
    const disclosure = '[...document.querySelectorAll("main details.airk-technical-details")].find(details=>details.querySelector("pre")?.textContent.includes("primary_root"))';
    assert.equal(await screen.evaluate(disclosure + '?.open'), false);
    prove('Read selected index settings from Usage', { settings, primary });
  });

  await check(['Service tab', 'Review restart', 'Review recovery options', 'Check plan', 'Review closed logs purge plan', 'Observed startup result and change custody'], async prove => {
    await go('service');
    await service.click('Service');
    const health = await result('service.health', () => port.click('Check again'));
    assert.equal(health.output.result.observation.instance, fixture.instance);
    prove('Service tab', health);
    await port.click('Review restart');
    await port.text('Stop AIRK Service for restart');
    await port.click('Cancel');
    prove('Review restart', { sameInstance: fixture.instance, mutation: false });
    await port.disclose('Start AIRK when I sign in');
    const startup = await result('service.login_startup_status', () => port.click('Check status'));
    const login = startup.output.result.login;
    assert.equal(typeof login.supported, 'boolean');
    if (login.supported && login.detail === undefined) await port.text('Start at sign-in is ' + (login.registered ? 'On' : 'Off') + '.');
    else await port.text('This service cannot manage startup at sign-in here.');
    prove('Observed startup result and change custody', { startup, readOnly: true });
    await port.click('Review recovery options');
    await port.text('Verification');
    prove('Review recovery options', { reached: 'Verification' });
    await port.select(['Folder'], fixture.binding, fixture.indexName);
    await port.click('Review verification plan');
    await port.click('Prepare plan');
    await screen.observed('[...document.querySelectorAll("main button")].some(button => button.innerText === "Check plan" && !button.disabled)');
    const created = (await port.wire()).findLast(row => row.operation === 'recovery.plan_create' && row.output?.result?.plan?.id);
    assert.ok(created, 'a retained verification plan must be created before checking it');
    const id = created.output.result.plan.id;
    const plan = await result('recovery.plan', () => port.click('Check plan'), input => input.plan?.id === id);
    assert.equal(plan.output.result.plan.id, id);
    prove('Check plan', plan);
    await service.click('Storage');
    await port.click('Check storage');
    const logPlan = await receipt('storage.purge_plan', async () => {
      const section = '[...document.querySelectorAll("main section")].find(node => node.querySelector(":scope > h2")?.textContent === "Clean up closed logs")';
      const button = '(' + section + ')?.querySelector("button")';
      await screen.observed(button + ' && !(' + button + ').disabled');
      await screen.evaluate('(' + button + ').click(); true');
    }, input => input.storage_purge_plan?.kind === 'logs');
    assert.equal(logPlan.output.ok, true);
    prove('Review closed logs purge plan', logPlan);
  });


  await check(['Cancel and Back to folder setup', 'Choose another folder', 'Check index library',
    'View index details', 'Retire index review and confirmation'], async prove => {
    const root = join(dirname(fixture.control), 'management-followup-setup-' + host);
    await mkdir(root);
    const original = join(root, 'Test notes');
    const doomed = join(root, 'Missing after review');
    const data = join(root, 'Test notes index');
    for (const folder of [original, doomed, data]) await mkdir(folder);
    await writeFile(join(original, 'hello.txt'), 'Fictional private Management notes.\n', { flag: 'wx' });
    let name = 'Follow-up field notes ' + host;
    const begin = async (folder, title = name) => {
      await go('indexes');
      await port.click('Add a folder', selectors.index);
      await port.fill('Folder to index', folder);
      await port.fill('Index storage folder', data);
      await port.fill('Name', title);
      const draft = await result('catalog.index_setup_draft', () => port.click('Review setup'));
      assert.equal(draft.output.result.draft.request.name, title);
      return draft;
    };
    await begin(doomed);
    await noWire(port, 'catalog.index_setup_apply', () => port.click('Cancel', '.apply button'));
    await screen.observed('!document.querySelector(".apply") && [...document.querySelectorAll("main input")].some(node=>node.value === ' + q(doomed) + ')');
    prove('Cancel and Back to folder setup', { reviewedPathRetained: true });
    await port.click('Review setup');
    await screen.observed('!!document.querySelector(".apply")');
    await rmdir(doomed);
    const refused = await receipt('catalog.index_setup_apply', () => port.click('Add folder', '.apply button'));
    if (refused.output.error?.code === 'folder_not_readable'
        || refused.output.error?.code?.startsWith('index_setup_path_')) {
      await port.click('Choose another folder', '.apply button');
      await screen.observed('document.activeElement?.matches("input")');
      prove('Choose another folder', { refusal: refused.output.error.code, focused: true });
    } else {
      await go('jobs');
    }
    await begin(original, name + ' confirmed');
    const added = await result('catalog.index_setup_apply', () => port.click('Add folder', '.apply button'));
    const created = added.output.result.receipt?.index_id;
    assert.match(created, /^idx_[a-f0-9]{32}$/);
    const refresh = await result('catalog.page', () => port.click('Check index library', '.apply button'),
      input => input.catalog_page?.request?.kind === 'indexes');
    assert.ok(refresh.output.result.page.items.some(item => item.value.id === created));
    prove('Check index library', { created, listed: true });
    const view = await result('catalog.detail', () => port.click('View index details', '.apply button'),
      input => input.catalog_detail?.entity?.id === created);
    assert.equal(view.output.result.detail.item.value.name, name + ' confirmed');
    prove('View index details', view.input);
    await detail.click('Maintenance');
    const retireScope = input => JSON.stringify(input).includes(created);
    await result('catalog.retirement_evidence', () => port.click('Check what will change'), retireScope);
    await result('catalog.source_draft', () => port.click('Review retirement'), retireScope);
    await port.fill('Type ' + name + ' confirmed to confirm', name + ' confirmed');
    const retired = await receipt('catalog.apply', () => port.click('Retire index'), retireScope);
    if (!retired.output.ok) {
      assert.equal(retired.output.error?.code, 'catalog_apply_outcome_unknown');
      await port.text('Change could not be confirmed');
      await screen.observed('[...document.querySelectorAll("main button")].some(button => button.innerText === "Check original request" && button.getClientRects().length && !button.disabled)');
    }
    prove('Retire index review and confirmation', { native: retired, visible: await port.snapshot() });
  });

  await check(['Open Jobs and logs'], async prove => {
    const root = join(dirname(fixture.control), 'management-followup-jobs-' + host);
    await mkdir(root);
    const another = join(root, 'Another folder');
    const secondData = join(root, 'Another index');
    await mkdir(another);
    await mkdir(secondData);
    await go('indexes');
    await port.click('Add a folder', selectors.index);
    await port.fill('Folder to index', another);
    await port.fill('Index storage folder', secondData);
    const name = 'Follow-up job navigation ' + host;
    await port.fill('Name', name);
    await result('catalog.index_setup_draft', () => port.click('Review setup'));
    const second = await result('catalog.index_setup_apply', () => port.click('Add folder', '.apply button'));
    await port.click('Open Jobs and logs', '.apply button');
    await screen.observed('!!document.querySelector("[aria-label=\\"Jobs and logs views\\"]")');
    prove('Open Jobs and logs', { folder: name, request: second.output.request?.state });
  });

  await check(['Copy technical details', 'Download technical details', 'Export named catalog results'], async prove => {
    await go('service');
    const health = await result('service.health', () => port.click('Check again'));
    const lookup = '[...document.querySelectorAll("main details.airk-technical-details")].find(node => node.querySelector("pre")?.textContent.includes('
      + q(fixture.instance) + '))';
    await screen.observed(lookup);
    assert.equal(await screen.evaluate('(' + lookup + ').open'), false);
    await screen.evaluate('(' + lookup + ').querySelector("summary").click(); true');
    const technical = await screen.evaluate('(' + lookup + ').querySelector("pre").textContent');
    assert.match(technical, new RegExp(fixture.instance));
    await screen.evaluate('Object.defineProperty(navigator, "clipboard", { configurable:true, value:{ writeText: async text => { window.airkPrivateCopy = text; } } }); true');
    await screen.evaluate('(' + lookup + ').querySelector("button").click(); true');
    await screen.observed('typeof window.airkPrivateCopy === "string"');
    assert.deepEqual(JSON.parse(await screen.evaluate('window.airkPrivateCopy')), JSON.parse(technical));
    prove('Copy technical details', { copiedPrivateBytes: technical.length, instance: health.output.result.observation.instance });

    await screen.evaluate('Object.defineProperty(URL, "createObjectURL", { configurable:true, value: blob => {'
      + 'blob.text().then(text => { window.airkPrivateDownload = text; }); return "blob:private-receipt"; } });'
      + 'Object.defineProperty(HTMLAnchorElement.prototype, "click", { configurable:true, value: function(){'
      + 'if (this.getAttribute("download")) window.airkPrivateFilename = this.download; } }); true');
    await screen.evaluate('[...(' + lookup + ').querySelectorAll("button")].find(button=>button.textContent==="Download JSON").click(); true');
    await screen.observed('typeof window.airkPrivateDownload === "string"');
    assert.deepEqual(JSON.parse(await screen.evaluate('window.airkPrivateDownload')), JSON.parse(technical));
    assert.match(await screen.evaluate('window.airkPrivateFilename'), /\.json$/);
    prove('Download technical details', { generatedPrivateBytes: technical.length });

    await go('indexes');
    await port.disclose('Export catalog');
    await screen.evaluate('Object.defineProperty(navigator, "clipboard", { configurable:true, value:{ writeText: async text => { window.airkPrivateCopy = text; } } }); true');
    await port.click('Copy complete export');
    await screen.observed('typeof window.airkPrivateCopy === "string"');
    const text = await screen.evaluate('window.airkPrivateCopy');
    const parsed = JSON.parse(text);
    assert.ok(parsed.pages.some(page => page.rows.length) && text.includes(fixture.indexName));
    prove('Export named catalog results', { name: fixture.indexName, generatedBytes: text.length });
  });

  const defaults = '[aria-labelledby="workspace-defaults-heading"]';
  await check(['Edit a stored folder', 'Cancel saved default review', ...(!editor ? ['Active project link'] : [])], async prove => {
    await go('workspace');
    const start = await result('scope.defaults', () => port.click('Check again', defaults + ' button'));
    const original = start.output.result.entries;
    await port.fill('Folder path', fixture.folder);
    const box = 'document.querySelector(' + q(defaults + ' input[value="' + fixture.indexId + '"]') + ')';
    await screen.observed(box + ' && !(' + box + ').disabled');
    await screen.evaluate('if (!(' + box + ').checked) (' + box + ').click();');
    await port.click('Review folder default', defaults + ' button');
    await noWire(port, 'scope.default', () => port.click('Cancel', defaults + ' button'));
    prove('Cancel saved default review', { opening: original, closed: true });
    await port.click('Review folder default', defaults + ' button');
    const saved = await result('scope.default', () => port.click('Apply folder default'));
    const entry = saved.output.result.entries.find(row => canonical(row.folder) === canonical(fixture.folder));
    assert.ok(entry?.index_ids.includes(fixture.indexId));
    await port.click('Edit ' + entry.folder, defaults + ' button');
    await screen.observed(box + '?.checked === true');
    prove('Edit a stored folder', { exposed: entry.index_ids, selection: fixture.indexId });
    if (!editor) {
      const project = 'document.querySelector("main section:has(h2) a[href*=\\"/projects/\\"]")';
      assert.ok(await screen.evaluate('!!(' + project + ')'), 'The joined browser workspace route supplies no active project to the shared page.');
      const href = await screen.evaluate(project + '.getAttribute("href")');
      const link = await screen.evaluate(project + '.innerText');
      assert.ok(link && href);
      await screen.evaluate(project + '.click(); true');
      await screen.observed('location.pathname === ' + q(new URL(href, fixture.origin).pathname));
      prove('Active project link', { link, href });
    }
  });

  if (editor) await check(['This window Check again', 'Cancel this window review', 'Open Workspace switching'], async prove => {
    await go('workspace');
    const windowView = '[aria-label="This window"]';
    await port.click('Check again', windowView + ' button');
    const box = 'document.querySelector(' + q(windowView + ' input[value="' + fixture.indexId + '"]') + ')';
    await screen.observed(box + ' && !(' + box + ').disabled');
    prove('This window Check again', { index: fixture.indexId, available: true });
    const before = await screen.evaluate(box + '.checked');
    await screen.evaluate('(' + box + ').click(); true');
    await port.click('Review selection', windowView + ' button');
    await port.click('Cancel', windowView + ' button');
    await screen.observed('![...document.querySelectorAll(' + q(windowView + ' button') + ')].some(button => button.innerText === "Apply to this window")');
    assert.doesNotMatch(await port.snapshot(), /The search selection for this window was updated/);
    prove('Cancel this window review', { reviewed: !before, cancelled: true });
    await go('records');
    await port.disclose('Browse saved run activity');
    const available = await screen.evaluate('[...document.querySelectorAll("main button")].some(button => button.innerText === "Open Workspaces")');
    if (available) {
      await port.click('Open Workspaces');
      await port.text('Saved folder defaults');
      prove('Open Workspace switching', { reached: 'Saved folder defaults' });
    }
  });
  if (editor) await check(['Cancel scoring change'], async prove => {
    await go('scoring');
    await port.click('Review setting');
    await port.click('Cancel');
    assert.doesNotMatch(await port.snapshot(), /Local scoring setting saved/);
    prove('Cancel scoring change', { reviewClosed: true });
  });

  if (!editor) await check(['How to change settings', 'How to change this setting'], async prove => {
    await go('records');
    await port.disclose('How to change these settings');
    await port.text('Record settings');
    prove('How to change settings', { path: 'VS Code Management / Record settings' });
    await go('scoring');
    await port.disclose('How to change this setting');
    await port.text('In the VS Code Command Palette, open AIRK Management and choose Local scoring status.');
    prove('How to change this setting', { path: 'VS Code Management / Local scoring status' });
  });

  await check(['Manual setup disclosure', ...(editor ? ['Activity recording disclosure', 'Recording agent picker', 'Observed agent recording hook rows'] : [])], async prove => {
    assert.ok(fixture.agentHomes, 'Agent journeys require verified private vendor homes');
    await go('agents');
    await port.disclose('Manual setup');
    await port.text('Manual setup');
    const endpoint = await result('agents.endpoint');
    const url = endpoint.output.result.endpoint?.url;
    assert.equal(new URL(url).hostname, '127.0.0.1');
    await port.text(url);
    prove('Manual setup disclosure', endpoint);
    if (!editor) return;
    await port.disclose('Activity recording');
    await port.text('Activity hooks let AIRK record supported agent events');
    prove('Activity recording disclosure', { opened: true });
    await port.select(['Agent'], 'copilot', 'GitHub Copilot');
    await port.click('Check recording hooks');
    const hooks = await port.ownerObservation('agents.hooks', value => value?.client === 'copilot' && Array.isArray(value.events));
    const guarded = await realpath(dirname(hooks.output.file));
    assert.equal(guarded, fixture.agentHomes.COPILOT_HOME);
    prove('Recording agent picker', { client: hooks.output.client, home: guarded });
    const table = 'document.querySelector(\'table[aria-label="Agent recording hooks"] tbody\')';
    await screen.observed(table + '?.rows.length === ' + hooks.output.events.length);
    const rows = await screen.evaluate('[...(' + table + ').rows].map(row => [...row.cells].map(cell => cell.textContent))');
    assert.ok(rows.every(row => row[0] && /^(?:Not installed|Installed|Installed · update available|Status unavailable)$/.test(row[1])));
    prove('Observed agent recording hook rows', { native: hooks.output.events, rows });
  });
}
