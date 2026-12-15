// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { mkdir, realpath, rmdir, writeFile } from 'node:fs/promises';
import { basename, dirname, join } from 'node:path';
import { TERMS } from '../../packages/ui/src/terms.ts';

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
const readable = path => path.replace(/^\\\\\?\\/, '');
const canonical = path => path?.replace(/^\\\\\?\\/, '').replaceAll('\\', '/').toLowerCase();

export async function managementFollowUp(port, fixture, host, checks, api) {
  const screen = port.page ?? port.browser;
  const editor = host !== 'browser';
  const result = (name, action, matches) => api.operation(port, name, action, undefined, matches);
  const receipt = (name, action, matches) => api.received(port, name, action, matches);
  const selectors = {
    detail: '[aria-label="Index views"] button',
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
  const named = (scope, name) => '[...document.querySelectorAll(' + q(scope) + ')].find(node => node.checkVisibility()'
    + ' && (node.getAttribute("aria-label") ?? node.textContent.trim()) === ' + q(name) + ')';
  // An open form or index keeps its place, so its link leads back to the list.
  const list = async () => {
    await go('indexes');
    const table = 'document.querySelector(\'table[aria-label="Indexes"]\')?.checkVisibility()';
    const back = named('main .back-link button', '← Indexes and sources');
    await screen.observed(table + ' || !!' + back);
    if (!await screen.evaluate(table)) await port.click('← Indexes and sources', 'main .back-link button');
    await screen.observed(table);
  };
  const unfold = async name => {
    const summary = named('main summary', name);
    await screen.observed(summary);
    if (!await screen.evaluate(summary + '.parentElement.open')) await port.disclose(name);
  };
  const projectsPage = async () => {
    if (editor) { await list(); await port.click('Projects'); } else await go('projects');
    await screen.observed('document.querySelector(\'select[aria-label="Project"]\')?.checkVisibility()');
  };
  const addFolder = async (folder, storage, name) => {
    await list();
    await port.click('Add a folder');
    await port.fill('Folder to index', folder);
    await unfold('Advanced');
    await port.fill('Index storage folder', storage);
    await port.fill('Name', name);
  };
  // The registry can answer after its deadline. A person then checks the original request.
  const addReviewed = async () => {
    const applied = await receipt('catalog.index_setup_apply', () => port.click('Add folder'));
    if (applied.output.ok) return applied.output.result.receipt;
    assert.equal(applied.output.error?.code, 'registry_response_unknown_retry_with_key', JSON.stringify(applied.output.error));
    console.log(host + ' checked the original request after a late registry reply');
    await port.text('Change could not be confirmed');
    return (await result('catalog.index_setup_receipt', () => port.click('Check original request'))).output.result.receipt;
  };
  // What a status reply says when it describes no readable index.
  const unread = row => {
    const body = row.operation === 'indexes.status' ? (row.output?.result?.result ?? row.output)?.structuredContent : undefined;
    return body && body.index_state !== 'available' ? { state: body.index_state, refusal: body.index_error ?? body.error ?? body } : {};
  };
  // AIRK takes a new change to an index once its jobs have finished.
  const settled = async () => {
    const ready = '[...document.querySelectorAll("main .page-facts [data-index-status]")].some(node => node.checkVisibility() && node.dataset.indexStatus === "ready")';
    const deadline = performance.now() + 120_000;
    for (;;) {
      const { pending_job: next, observation } = await fixture.invoke(['progress', '--service-project', fixture.binding]);
      if (!next && !['pending', 'running'].includes(observation?.job?.state) && await screen.evaluate(ready)) {
        if (observation?.job) assert.equal(observation.job.state, 'succeeded', fixture.indexName + ' did not apply its change');
        return;
      }
      if (performance.now() >= deadline) {
        const status = (await port.wire()).filter(row => matchIndex(fixture, row.input)).at(-1);
        assert.fail(fixture.indexName + ' did not settle: ' + JSON.stringify({ next, job: observation?.job, ...unread(status ?? {}) }) + ' ' + (await port.snapshot()).slice(0, 600));
      }
      await look();
    }
  };
  // The editor's messages are carried at each look at its traffic.
  const look = async () => { await port.wire(); await new Promise(resolve => setTimeout(resolve, 100)); };
  // The Sources table follows the indexing by itself. That can take longer than one reply.
  const sourceShows = async (name, state) => {
    const row = '[...document.querySelectorAll("main tr")].some(row => row.checkVisibility() && row.cells[0]?.innerText.includes('
      + q(name) + ') && row.cells[1].innerText.startsWith(' + q(state) + '))';
    const deadline = performance.now() + 120_000;
    while (!await screen.evaluate(row)) {
      if (performance.now() >= deadline) {
        const status = (await port.wire()).filter(row => matchIndex(fixture, row.input)).at(-1);
        assert.fail(name + ' is not shown as ' + state + ': ' + JSON.stringify(status?.output).slice(0, 900) + ' ' + (await port.snapshot()).slice(0, 900));
      }
      await look();
    }
  };
  const setting = name => '[...document.querySelectorAll("main .setting")].find(node => node.checkVisibility()'
    + ' && node.querySelector("strong")?.textContent === ' + q(name) + ')';
  // Opens the index from the list, which must be showing.
  const openRow = async () => {
    const packet = await result('catalog.detail', () => port.click(fixture.indexName,
      'main tr:has([data-index-id=' + q(fixture.indexId) + ']) button'), input => input.catalog_detail?.entity?.id === fixture.indexId);
    assert.equal(packet.output.result.detail.item.value.id, fixture.indexId);
    return packet;
  };
  const open = async () => {
    await list();
    return openRow();
  };
  const finished = async original => {
    const deadline = performance.now() + 30_000;
    let job = original;
    while (['pending', 'running'].includes(job.state) && performance.now() < deadline) {
      const observed = await fixture.invoke(['jobs', 'get', original.id]);
      job = observed.job ?? observed;
    }
    assert.equal(job.state, 'succeeded', 'The private ' + original.kind + ' job did not finish');
    return job;
  };
  // The fixture publishes its indexes without the job that records an
  // inspection, and the service prepares a configuration only after one.
  const inspect = async () => {
    const inspection = await fixture.invoke(['inspect', '--service-project', fixture.binding]);
    const original = inspection.job ?? inspection;
    assert.match(original.id, /^[0-9a-f]{64}$/);
    assert.equal(original.project, fixture.binding);
    return finished(original);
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
        status: row.status, code: row.output?.error?.code, diagnostic: row.diagnostic, ...unread(row) })) }; }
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
      const inspectionJob = await inspect();
      await open();
      await detail.click('Settings');
      await unfold('Details');
      await port.select(['Setting to check'], 'vector_status', 'Meaning-based search');
      const status = await result('usage.document', () => port.click('Check settings'));
      const current = status.output.result.document.enabled;
      assert.equal(typeof current, 'boolean');
      const row = setting('Meaning-based search');
      await screen.observed('(' + row + ')?.querySelector("button")?.textContent === ' + q(current ? 'Turn off…' : 'Turn on…'));
      const shown = await screen.evaluate(row + '.innerText');
      assert.match(shown, new RegExp('^Meaning-based search\\s+' + (current ? 'On' : 'Off') + '\\s'));
      const prepared = await result('indexes.prepare_configuration', () => port.click(current ? 'Turn off…' : 'Turn on…'));
      const comparison = await screen.evaluate('document.querySelector(\'[aria-label="Turn ' + (current ? 'off' : 'on') + ' meaning-based search"]\')?.innerText');
      assert.match(comparison, /This applies the next time AIRK indexes this folder\./);
      prove('Observed semantic setting review', { inspectionJob, status, shown, prepared, comparison });
      const configured = await result('indexes.configure', () => port.click('Apply setting'));
      const job = configured.output.result.job;
      assert.equal(job.project, fixture.binding);
      assert.equal(job.kind, 'configure');
      const label = { pending: 'Queued', running: 'Running', succeeded: 'Completed', failed: 'Failed', canceled: 'Canceled' }[job.state];
      assert.ok(label, 'Missing observed job phase');
      await port.text('Turn ' + (current ? 'off' : 'on') + ' meaning-based search for ' + fixture.indexName);
      await port.text('Configuration job: ' + label);
      prove('Observed configuration job phase', { configured, label });
    });
    if (process.env.AIRK_MANAGEMENT_AUDIT_SEMANTIC_ONLY === '1') return semanticReview();
    await check(['New saved default folder chooser'], async prove => {
      await go('workspace');
      const defaultPanel = '[aria-labelledby="workspace-defaults-heading"]';
      const dialog = 'main [role=dialog]';
      await result('files.browse', () => port.click('Browse…', defaultPanel + ' button'));
      await screen.observed('document.querySelector(\'main [role="dialog"] button[title]\')');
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
      await addFolder(root, storage, name);
      const review = await result('catalog.index_setup_draft', () => port.click('Review setup'));
      assert.equal(review.output.result.draft.request.name, name);
      const applied = await result('catalog.index_setup_apply', () => port.click('Add folder'));
      let read = applied;
      let stage = applied.output.result.receipt.stage;
      // The original request is offered only while the outcome is unconfirmed.
      if (stage === 'ready') assert.equal(await screen.evaluate('!!(' + named('main button', 'Check original request') + ')'), false);
      else {
        read = await result('catalog.index_setup_receipt', () => port.click('Check original request'));
        assert.equal(read.output.result.receipt.index_id, applied.output.result.receipt.index_id);
        stage = read.output.result.receipt.stage;
      }
      if (stage === 'ready') {
        await port.text('Folder added');
        await port.text(name + ' was added to the project “' + name + '”.');
      } else {
        await port.text('Original request for ' + name);
        if (stage === 'reserved') await port.text('AIRK reserved a place for ' + name + '. Setup has not finished.');
        else if (stage === 'prepared') await port.text('AIRK prepared setup for ' + name + '. The folder is not in the list yet.');
        else assert.fail('Unknown native setup stage ' + stage);
      }
      prove('Named original folder setup receipt', { read, stage, visible: await port.snapshot() });
    });
    if (!editor) await check(['Named enabled folders in a membership review'], async prove => {
      await projectsPage();
      const sets = await result('catalog.page', () => port.click('Refresh'),
        input => input.catalog_page?.request?.kind === 'projects');
      const other = sets.output.result.page.items.find(item => item.value.id !== fixture.project);
      assert.ok(other && typeof other.value.name === 'string');
      const picker = 'document.querySelector(\'select[aria-label="Project"]\')';
      const option = '[...(' + picker + '?.options ?? [])].find(option => option.value === ' + q(other.value.id) + ')';
      await screen.observed(option);
      const shown = await screen.evaluate(option + '.text');
      assert.ok(shown === other.value.name || shown.startsWith(other.value.name + ' · '), shown);
      await port.choose(picker, other.value.id);
      await port.click('Add index');
      await port.text('Add an index to ' + other.value.name);
      const sources = await result('catalog.page', () => port.select(['Index to add'], fixture.indexId, fixture.indexName),
        input => input.catalog_page?.request?.kind === 'sources');
      const enabled = sources.output.result.page.items.filter(item => item.value.enabled).map(item => canonical(item.value.canonical_path));
      assert.ok(enabled.length);
      const listed = 'Array.from(document.querySelectorAll(".page-panel .form .folder-path"), node => node.innerText)';
      await screen.observed(listed + '.length > 0');
      assert.deepEqual((await screen.evaluate(listed)).map(canonical), enabled);
      prove('Named enabled folders in a membership review', { sources, enabled, visible: await port.snapshot() });
    });
    await check(['Named retirement evidence'], async prove => {
      await open();
      await detail.click('Settings');
      await unfold('Advanced');
      const evidence = await result('catalog.retirement_evidence', () => port.click('Check what will change'));
      assert.equal(evidence.output.result.index_id, fixture.indexId);
      assert.equal(evidence.output.result.evidence, null);
      await port.text('No earlier retirement was reported for this index.');
      await port.text('removes it from every project and keeps its history');
      prove('Named retirement evidence', { evidence, visible: await port.snapshot() });
    });
    const sourceActions = ['Apply a reviewed source change', 'Read the original source receipt', 'Observe the original source change', 'Resolve the original source change'];
    await check(['Pending source change observation', 'Source policy observation', 'Reviewed source-folder impact',
      ...(!editor ? sourceActions : [])], async prove => {
      await open();
      await detail.click('Sources');
      await unfold('Details');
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
      await port.click('Edit sources');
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
    await list();
    const initial = await receipt('indexes.status', undefined, input => matchIndex(fixture, input));
    const work = await receipt('indexes.progress', undefined, input => JSON.stringify(input).includes(fixture.binding));
    const paused = work.output.result.project_paused;
    assert.equal(typeof paused, 'boolean');
    const packet = statusBody(initial);
    assert.ok(packet && typeof packet.index_state === 'string');
    const table = 'document.querySelector(' + q('table[aria-label="Indexes"] tr:has([data-index-id="' + fixture.indexId + '"])') + ')';
    const indexing = ['running', 'pending'].includes(packet.freshness?.state);
    const label = paused ? 'Paused' : indexing ? 'Indexing' : { available: 'Ready', indexing: 'Indexing', warming: 'Service starting' }[packet.index_state];
    assert.ok(label, 'unhandled observed state ' + packet.index_state);
    await screen.observed(table + '?.cells[2].innerText.includes(' + q(label) + ')');
    prove('Readiness', { packet, paused, label });
    if (Number.isSafeInteger(packet.files)) {
      const count = packet.files.toLocaleString('en-US');
      await screen.observed(table + '?.innerText.includes(' + q(count) + ')');
      prove('Indexed files', { count, native: packet.files });
    }
    await open();
    const again = await receipt('indexes.status', () => port.click('Refresh'), input => matchIndex(fixture, input));
    const observed = statusBody(again);
    await port.text(label);
    if (Number.isSafeInteger(observed.files)) {
      const files = 'document.querySelector("main .page-facts [data-field=files]")';
      await screen.observed(files + '?.innerText === ' + q(observed.files.toLocaleString('en-US') + (observed.files === 1 ? ' file' : ' files')));
    }
    prove('Check status on the selected index', again);
    if (observed.semantic_readiness) {
      await unfold('Details');
      const facts = await screen.evaluate('document.querySelector("main [data-field=semantic]")?.innerText');
      if (observed.semantic_readiness.state === 'disabled') assert.match(facts, /Meaning-based search: Not available in this publication/);
      else assert.match(facts, /Meaning-based search: (?!\s*$).+/);
      prove('Selected index status and semantic readiness', { facts, native: observed.semantic_readiness });
    }
  });

  if (process.env.AIRK_MANAGEMENT_FOLLOW_UP_STATUS_ONLY === '1') return;

  await check(['Projects page', 'Projects using this index', 'Indexing progress', 'Retire this index', 'Check what will change'], async prove => {
    await projectsPage();
    const sets = await result('catalog.page', () => port.click('Refresh'),
      input => input.catalog_page?.request?.kind === 'projects');
    assert.ok(Array.isArray(sets.output.result.page.items));
    await screen.observed('document.querySelector(\'select[aria-label="Project"]\')?.options.length === ' + sets.output.result.page.items.length);
    prove('Projects page', sets);
    await list();
    const membership = await result('catalog.page', openRow,
      input => input.catalog_page?.request?.kind === 'memberships' && input.catalog_page.request.index_id === fixture.indexId);
    const members = membership.output.result.page.items;
    assert.ok(Array.isArray(members));
    const names = members.map(item => sets.output.result.page.items.find(row => row.value.id === item.value.project_id)?.value.name);
    await port.text(names.length ? 'Projects using this index' : 'Not in a project');
    for (const name of names) await screen.observed(named('main section button', name));
    prove('Projects using this index', { membership, names });
    const progress = await receipt('indexes.progress', async () => {
      await unfold('Details');
      await port.text('Indexing progress');
    });
    assert.equal(progress.output.ok, true);
    prove('Indexing progress', progress);
    await detail.click('Settings');
    await unfold('Advanced');
    await port.text('Retiring this index removes it from every project and keeps its history.');
    prove('Retire this index', { under: 'Settings, Advanced', index: fixture.indexName });
    const evidence = await result('catalog.retirement_evidence', () => port.click('Check what will change'));
    assert.ok(evidence.output.result);
    prove('Check what will change', evidence);
  });

  await check(['Source action picker', 'Folder name in this index', 'Source folder picker', 'Folder or path scope',
    'Source observation and draft actions', 'Additional-folder picker', 'Excluded path picker'], async prove => {
    await list();
    const roots = await result('catalog.page', openRow, input => input.catalog_page?.request?.kind === 'sources'
      && input.catalog_page?.request?.index_id === fixture.indexId);
    await detail.click('Sources');
    await port.click('Edit sources');
    const primary = roots.output.result.page.items.find(row => row.kind === 'source' && row.value.owner === true).value;
    assert.equal(canonical(primary.canonical_path), canonical(fixture.folder));
    await port.select(['Change'], 'trim_path', 'Exclude a path');
    await port.select(['Source folder'], primary.id, readable(fixture.folder));
    await port.select(['Scope'], 'exact', 'Only this path');
    const leaf = 'fictional-management-followup.txt';
    await port.fill('Path inside this folder', leaf);
    const draft = await result('catalog.source_draft', () => port.click('Review source change'));
    assert.match(JSON.stringify(draft.input), /fictional-management-followup\.txt/);
    assert.match(JSON.stringify(draft.input), /"kind":"exact"/);
    assert.match(JSON.stringify(draft.input), new RegExp(primary.id));
    prove('Source action picker', draft.input);
    prove('Source folder picker', { source: primary.canonical_path, draft: draft.input });
    prove('Folder or path scope', draft.input);
    await unfold('Details');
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
    const apply = () => receipt('catalog.apply', () => port.click('Apply source change'));
    assert.equal((await apply()).output.ok, true);
    // A new source is included once AIRK has indexed it, so a paused index is resumed first.
    await detail.click('Settings');
    if (await screen.evaluate('!!' + named('main button', 'Resume indexing…'))) {
      await port.click('Resume indexing…');
      const resumed = await result('indexes.pause', () => port.click('Resume indexing'));
      assert.deepEqual(resumed.input, { pause: { project: fixture.binding, paused: false } });
    }
    await detail.click('Sources');
    await sourceShows(basename(added), 'Included');
    await settled();
    await port.select(['Change'], 'remove_root', 'Remove a source folder');
    await port.select(['Source folder'], 'follow-up', added + ' · follow-up');
    const removal = await result('catalog.source_draft', () => port.click('Review source change'));
    assert.match(JSON.stringify(removal.input), /"alias":"follow-up"/);
    prove('Additional-folder picker', removal.input);
    // An exclusion can be removed once the index has applied it.
    await port.select(['Change'], 'trim_path', 'Exclude a path');
    await port.select(['Source folder'], primary.id, readable(fixture.folder));
    await port.select(['Scope'], 'exact', 'Only this path');
    await port.fill('Path inside this folder', leaf);
    await result('catalog.source_draft', () => port.click('Review source change'));
    await port.fill('Type ' + fixture.nativeName + ' to confirm', fixture.nativeName);
    assert.equal((await apply()).output.ok, true);
    await sourceShows(leaf, 'Excluded · only this path');
    await settled();
    const applied = await result('catalog.policy_status', () => port.click('Check source policy'));
    const [rule] = applied.output.result.snapshot.policy.denies.filter(item => item.path === leaf);
    assert.match(rule.rule_id, /^deny_[0-9a-f]{32}$/);
    await port.select(['Change'], 'unblock_path', 'Remove an exclusion');
    await port.select(['Excluded path'], rule.rule_id, join(readable(fixture.folder), leaf));
    const exclusion = await result('catalog.source_draft', () => port.click('Review source change'));
    assert.match(JSON.stringify(exclusion.input), new RegExp(rule.rule_id));
    prove('Excluded path picker', exclusion.input);
  });

  await check(['Meaning-based search setting', 'Review change', 'Cancel index settings review', 'Apply setting'], async prove => {
    await inspect();
    await open();
    await detail.click('Settings');
    await unfold('Details');
    await port.select(['Setting to check'], 'vector_status', 'Meaning-based search');
    const status = await result('usage.document', () => port.click('Check settings'),
      input => input.usage_document?.project === fixture.binding && input.usage_document?.read?.settings?.view === 'vector_status');
    const current = status.output.result.document.enabled;
    assert.equal(typeof current, 'boolean');
    await port.text('Meaning-based search for ' + fixture.indexName);
    const enable = !current;
    const change = enable ? 'Turn on…' : 'Turn off…';
    const prepared = await receipt('indexes.prepare_configuration', () => port.click(change));
    assert.deepEqual(prepared.input.prepare_configuration, { project: fixture.binding, draft: { operation: 'vectors', enabled: enable } });
    prove('Meaning-based search setting', prepared.input);
    assert.equal(prepared.output.ok, true, JSON.stringify(prepared.output.error));
    await port.text('Turn ' + (enable ? 'on' : 'off') + ' meaning-based search');
    prove('Review change', prepared);
    await noWire(port, 'indexes.configure', () => port.click('Cancel', 'main .setting-review button'));
    prove('Cancel index settings review', { cancelled: true, unchanged: true });
    const fresh = await result('indexes.prepare_configuration', () => port.click(change));
    const applied = await result('indexes.configure', () => port.click('Apply setting'));
    assert.deepEqual(applied.input.configure_project, { project: fixture.binding, request: fresh.output.result.request });
    prove('Apply setting', applied);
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
    if (!editor) await port.select(['Folder'], '', 'All service logs');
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

  const lifecycleReview = editor ? 'Review restart' : 'Stop the service…';
  await check(['Service tab', lifecycleReview, 'Review recovery options', 'Check plan', 'Review closed logs purge plan', 'Observed startup result and change custody'], async prove => {
    await go('service');
    await service.click('Service');
    const health = await result('service.health', () => port.click('Check again'));
    assert.equal(health.output.result.observation.instance, fixture.instance);
    prove('Service tab', health);
    await port.click(lifecycleReview);
    await port.text(editor ? 'Stop AIRK Service for restart' : 'This page will disconnect.');
    if (!editor) {
      await port.text('airk service start');
      await port.text('airk open');
    }
    await noWire(port, editor ? 'service.restart' : 'service.stop', () => port.click('Cancel'));
    prove(lifecycleReview, { sameInstance: fixture.instance, mutation: false });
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
      await port.press(button);
    }, input => input.storage_purge_plan?.kind === 'logs');
    assert.equal(logPlan.output.ok, true);
    prove('Review closed logs purge plan', logPlan);
  });


  await check(['Cancel and Back to folder setup', 'Choose another folder', 'Added folder in the index list',
    'Follow progress', 'Retire index review and confirmation'], async prove => {
    const root = join(dirname(fixture.control), 'management-followup-setup-' + host);
    await mkdir(root);
    const original = join(root, 'Test notes');
    const doomed = join(root, 'Missing after review');
    const data = join(root, 'Test notes index');
    for (const folder of [original, doomed, data]) await mkdir(folder);
    await writeFile(join(original, 'hello.txt'), 'Fictional private Management notes.\n', { flag: 'wx' });
    let name = 'Follow-up field notes ' + host;
    const begin = async (folder, title = name) => {
      await addFolder(folder, data, title);
      const draft = await result('catalog.index_setup_draft', () => port.click('Review setup'));
      assert.equal(draft.output.result.draft.request.name, title);
      return draft;
    };
    await begin(doomed);
    await noWire(port, 'catalog.index_setup_apply', () => port.click('Cancel'));
    await screen.observed('!(' + named('main button', 'Add folder') + ') && [...document.querySelectorAll("main input")].some(node=>node.value === ' + q(doomed) + ')');
    prove('Cancel and Back to folder setup', { reviewedPathRetained: true });
    await rmdir(doomed);
    const refused = await receipt('catalog.index_setup_draft', () => port.click('Review setup'));
    assert.equal(refused.output.error?.code, 'index_setup_path_missing');
    await port.click('Choose another folder');
    await screen.observed('document.querySelector("main [role=dialog]")?.contains(document.activeElement)');
    await port.click('Cancel', 'main [role=dialog] button');
    prove('Choose another folder', { refusal: refused.output.error.code, focused: true });
    await begin(original, name + ' confirmed');
    let created;
    const refresh = await result('catalog.page', async () => {
      created = (await addReviewed())?.index_id;
      assert.match(created, /^idx_[a-f0-9]{32}$/);
    }, input => input.catalog_page?.request?.kind === 'indexes');
    assert.ok(refresh.output.result.page.items.some(item => item.value.id === created));
    prove('Added folder in the index list', { created, listed: true });
    const view = await result('catalog.detail', () => port.click('Follow progress'),
      input => input.catalog_detail?.entity?.id === created);
    assert.equal(view.output.result.detail.item.value.name, name + ' confirmed');
    prove('Follow progress', view.input);
    await detail.click('Settings');
    await unfold('Advanced');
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

  await check(['View jobs for an added folder'], async prove => {
    const root = join(dirname(fixture.control), 'management-followup-jobs-' + host);
    await mkdir(root);
    const another = join(root, 'Another folder');
    const secondData = join(root, 'Another index');
    await mkdir(another);
    await mkdir(secondData);
    const name = 'Follow-up job navigation ' + host;
    await addFolder(another, secondData, name);
    await result('catalog.index_setup_draft', () => port.click('Review setup'));
    const second = await addReviewed();
    assert.equal(second?.stage, 'ready');
    await port.click('Follow progress');
    // The link names the job while one is running.
    const jobLink = '(' + named('main .page-facts button', 'View job') + ' ?? ' + named('main .page-facts button', 'View jobs') + ')';
    await screen.observed(jobLink);
    await port.press(jobLink);
    await screen.observed('!!document.querySelector("[aria-label=\\"Jobs and logs views\\"]")');
    prove('View jobs for an added folder', { folder: name, stage: second.stage });
  });

  await check(['Copy technical details', 'Download technical details', 'Export named catalog results'], async prove => {
    await go('service');
    const health = await result('service.health', () => port.click('Check again'));
    const lookup = '[...document.querySelectorAll("main details.airk-technical-details")].find(node => node.querySelector("pre")?.textContent.includes('
      + q(fixture.instance) + '))';
    await screen.observed(lookup);
    assert.equal(await screen.evaluate('(' + lookup + ').open'), false);
    await port.press('(' + lookup + ').querySelector("summary")');
    const technical = await screen.evaluate('(' + lookup + ').querySelector("pre").textContent');
    assert.match(technical, new RegExp(fixture.instance));
    await screen.evaluate('Object.defineProperty(navigator, "clipboard", { configurable:true, value:{ writeText: async text => { window.airkPrivateCopy = text; } } }); true');
    await port.press('(' + lookup + ').querySelector("button")');
    await screen.observed('typeof window.airkPrivateCopy === "string"');
    assert.deepEqual(JSON.parse(await screen.evaluate('window.airkPrivateCopy')), JSON.parse(technical));
    prove('Copy technical details', { copiedPrivateBytes: technical.length, instance: health.output.result.observation.instance });

    await screen.evaluate('Object.defineProperty(URL, "createObjectURL", { configurable:true, value: blob => {'
      + 'blob.text().then(text => { window.airkPrivateDownload = text; }); return "blob:private-receipt"; } });'
      + 'Object.defineProperty(HTMLAnchorElement.prototype, "click", { configurable:true, value: function(){'
      + 'if (this.getAttribute("download")) window.airkPrivateFilename = this.download; } }); true');
    await port.press('[...(' + lookup + ').querySelectorAll("button")].find(button=>button.textContent==="Download JSON")');
    await screen.observed('typeof window.airkPrivateDownload === "string"');
    assert.deepEqual(JSON.parse(await screen.evaluate('window.airkPrivateDownload')), JSON.parse(technical));
    assert.match(await screen.evaluate('window.airkPrivateFilename'), /\.json$/);
    prove('Download technical details', { generatedPrivateBytes: technical.length });

    await list();
    await unfold('Details');
    await unfold('Export catalog');
    await screen.evaluate('delete window.airkPrivateCopy; Object.defineProperty(navigator, "clipboard", { configurable:true, value:{ writeText: async text => { window.airkPrivateCopy = text; } } }); true');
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
    const start = await result('scope.defaults', () => editor ? port.click('Check again', defaults + ' button') : port.click('Refresh'));
    const original = start.output.result.entries;
    await port.fill('Folder path', fixture.folder);
    const box = 'document.querySelector(' + q(defaults + ' input[value="' + fixture.indexId + '"]') + ')';
    await screen.observed(box + ' && !(' + box + ').disabled');
    await port.tick(box);
    await port.click('Review folder default', defaults + ' button');
    await noWire(port, 'scope.default', () => port.click('Cancel', defaults + ' button'));
    prove('Cancel saved default review', { opening: original, closed: true });
    await port.click('Review folder default', defaults + ' button');
    const saved = await result('scope.default', () => port.click('Apply folder default'));
    const entry = saved.output.result.entries.find(row => canonical(row.folder) === canonical(fixture.folder));
    assert.ok(entry?.index_ids.includes(fixture.indexId));
    await port.click('Edit ' + readable(entry.folder), defaults + ' button');
    await screen.observed(box + '?.checked === true');
    prove('Edit a stored folder', { exposed: entry.index_ids, selection: fixture.indexId });
    if (!editor) {
      await projectsPage();
      const project = 'document.querySelector("main .project-pick a.admin-action")';
      await screen.observed(project);
      const href = await screen.evaluate(project + '.getAttribute("href")');
      const link = await screen.evaluate(project + '.innerText');
      assert.ok(link && href);
      await port.press(project);
      await screen.observed('location.pathname === ' + q(new URL(href, fixture.origin).pathname));
      prove('Active project link', { link, href });
    }
  });

  if (editor) await check(['This window Check again', 'Cancel this window review', 'Open Folder defaults'], async prove => {
    await go('workspace');
    const windowView = '[aria-label="This window"]';
    await port.click('Check again', windowView + ' button');
    const box = 'document.querySelector(' + q(windowView + ' input[value="' + fixture.indexId + '"]') + ')';
    await screen.observed(box + ' && !(' + box + ').disabled');
    prove('This window Check again', { index: fixture.indexId, available: true });
    const before = await screen.evaluate(box + '.checked');
    await port.tick(box, !before);
    await port.click('Review selection', windowView + ' button');
    await port.click('Cancel', windowView + ' button');
    await screen.observed('![...document.querySelectorAll(' + q(windowView + ' button') + ')].some(button => button.innerText === "Apply to this window")');
    assert.doesNotMatch(await port.snapshot(), /The search selection for this window was updated/);
    prove('Cancel this window review', { reviewed: !before, cancelled: true });
    await go('records');
    await port.disclose('Browse saved run activity');
    const available = await screen.evaluate('[...document.querySelectorAll("main button")].some(button => button.innerText === "Open Projects")');
    if (available) {
      await port.click('Open Projects');
      await screen.observed('document.querySelector("#workspace-defaults-heading")?.checkVisibility()');
      await port.text(TERMS.folderDefaults);
      prove('Open Folder defaults', { reached: TERMS.folderDefaults });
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
    await port.text('Read-only in the browser. In VS Code, open AIRK Management, then Record settings to change capture, retention or access.');
    prove('How to change settings', { path: 'VS Code Management / Record settings' });
    await go('scoring');
    await port.text('Read-only in the browser. In VS Code, open AIRK Management, then Local scoring status to change these settings.');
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
