// SPDX-License-Identifier: Apache-2.0
const fs = require('node:fs/promises');
const path = require('node:path');
const { isDeepStrictEqual } = require('node:util');
const { createHash } = require('node:crypto');
const { createReadStream } = require('node:fs');
const { CaseError, expect, requireInput, samePath } = require('./extension-window.cjs');
const { createFixtureIndex } = require('./extension-fixture.cjs');
const { withRecordProject, seedRecords, browsePage, assertBrowsedNotes, transferFromEditor, reviewClass } =
    require('./records-cases.cjs');

const EXPLORER = '!!document.querySelector(".airk-explorer") && document.visibilityState === "visible"';
const WORKBENCH = 'document.title.includes("Workbench") && !!document.querySelector("#query") && document.visibilityState === "visible"';
const MANAGEMENT = 'document.title === "AIRK Management (v2)" && document.visibilityState === "visible"';
const HELP = 'document.title === "AIRK Workbench Help" && !!document.querySelector("#help")';
const LEGACY = '!!document.querySelector(\'textarea[aria-label="Request indexed evidence"]\') && document.visibilityState === "visible"';
const RECORDS = 'section[aria-label="Project dispositions"]';
const SCORING = 'airk.workbench.search-scoring/1';

function body(envelope) {
    return envelope?.structuredContent ?? envelope;
}
function rows(result) {
    if (result?.schema === 'airk.combined-read/1') {
        return result.members.flatMap((member, index) => rows(body(member.result)).map(item => ({
            ...item, index: member.index_id, publication: result.publication_vector.members[index].publication,
        })));
    }
    return (result?.hits ?? []).map(hit => ({ ...hit, publication: result.publication }));
}
async function readView(c, predicate, expression, label, timeout = 12_000) {
    try {
        return await c.ui.until(async () => (await c.ui.document(predicate, expression))?.value, label, timeout);
    } catch (error) {
        if (!/Editor UI timeout/.test(String(error))) throw error;
        throw new CaseError('product failure', label + ' was not observed in the activated extension');
    }
}
async function listen(c, predicate, eventType, name) {
    const apply = '(() => {const key=' + JSON.stringify(name) + ';if(window[key]){window[key].length=0;return true;}' +
        'window[key]=[];window.addEventListener("message", e => {' +
        'if(e.data?.type===' + JSON.stringify(eventType) + '){const a=window[key];a.push(e.data);if(a.length>16)a.shift();}});return true;})()';
    await readView(c, predicate, 'true', 'AIRK webview');
    await c.ui.dispatch(predicate, 'true', apply);
}
function observations(name) {
    return 'window[' + JSON.stringify(name) + ']';
}

async function click(c, predicate, selector, text) {
    const query = 'const matches=[...document.querySelectorAll(' + JSON.stringify(selector) + ')].filter(n=>!n.disabled' +
        (text === undefined ? '' : ' && n.textContent.trim()===' + JSON.stringify(text)) + ');';
    const ready = '(()=>{' + query + 'return matches.length===1;})()';
    if (predicate === 'renderer') {
        await renderer(c, ready, 'control ' + (text ?? selector));
        await c.ui.dispatch('!!document.querySelector(".monaco-workbench")', ready,
            '(()=>{' + query + 'if(matches.length!==1)return false;matches[0].click();return true;})()', 'page');
        return;
    }
    await readView(c, predicate, ready, 'control ' + (text ?? selector));
    await c.ui.dispatch(predicate, ready, '(()=>{' + query + 'if(matches.length!==1)return false;matches[0].click();return true;})()');
}

async function setInput(c, predicate, selector, value) {
    const lookup = 'const field=document.querySelector(' + JSON.stringify(selector) + ');';
    const ready = '(()=>{' + lookup + 'return !!field && !field.disabled;})()';
    await readView(c, predicate, ready, 'editable field ' + selector);
    const script = '(()=>{' + lookup + 'if(!field||field.disabled)return false;' +
        'field.value=' + JSON.stringify(value) + ';field.dispatchEvent(new Event("input",{bubbles:true}));' +
        'field.dispatchEvent(new Event("change",{bubbles:true}));return true;})()';
    await c.ui.dispatch(predicate, ready, script);
}

async function renderer(c, expression, label) {
    try {
        return await c.ui.until(async () => (await c.ui.workbench(expression))?.value, label, 12_000);
    } catch (error) {
        if (!/Editor UI timeout/.test(String(error))) throw error;
        throw new CaseError('product failure', label + ' was not observed in the activated window');
    }
}
async function boot(c, { workspace, fixtureHome, extraPath, persistent, installed = c.installed } = {}) {
    const observed = await c.open(workspace, installed, { fixtureHome, extraPath, persistent });
    await c.record('activation-' + c.windows, observed);
    return observed;
}
async function status(c, label) {
    const text = await renderer(c, '(()=>{const el=[...document.querySelectorAll(".statusbar-item")].find(n=>' +
        'n.innerText.trim()===' + JSON.stringify(label) + ');return el && (el.getAttribute("aria-label")||el.innerText);})()', 'status ' + label);
    return text;
}
const promptExpression = `[...document.querySelectorAll('.notification-toast,.notification-list-item')].map(n=>n.innerText).filter(line=>line.includes('AIRK'))`;
async function prompts(c) {
    return await renderer(c, promptExpression, 'notification list');
}
async function prompt(c, phrase) {
    return await renderer(c, promptExpression + '.find(text=>text.includes(' + JSON.stringify(phrase) + '))', phrase);
}
async function boundService(c) {
    const service = await c.cli(['version']);
    const health = await c.cli(['service', 'health']);
    expect(service.installation?.install_id === c.input.installId, 'CLI resolved a different installation');
    expect(health.observation?.runtime_sha256 === c.input.health.observation.runtime_sha256, 'Installed runtime changed');
    return { service, health };
}

async function watchSearch(c) {
    await c.command('airk.explorer.open', '#search/query');
    await listen(c, EXPLORER, 'search.session', '__airkSuiteSearch');
}
async function search(c, query, timeout = 30_000) {
    await c.command('airk.explorer.search', query);
    return await readView(c, EXPLORER, observations('__airkSuiteSearch') +
        '?.filter(e=>e.session?.form?.query===' + JSON.stringify(query) + ' && !e.session.busy && (e.session.result || e.session.error)).at(-1)?.session',
        'settled search for ' + query, timeout);
}
function settledSearchAfterBusy(events, query) {
    const sessions = (events ?? []).map(event => event.session).filter(session => session?.form?.query === query);
    const busy = sessions.findLastIndex(session => session.busy);
    return busy >= 0 && busy < sessions.length - 1 ? sessions.at(-1) : undefined;
}

async function searchParity(c, query, label, workspace = c.input.munarium) {
    const view = await search(c, query);
    await c.record(label + '-view', view);
    expect(view.result && !view.error, 'Editor search refused: ' + JSON.stringify(view.error));
    const form = view.form;
    const args = ['search', '--args', JSON.stringify({
        query, limit: form.limit, max_bytes: form.maxBytes, full_chunks: form.fullChunks,
        ...(form.mode === 'policy' ? {} : { mode: form.mode }),
        ...(form.pathPrefix ? { path_prefix: form.pathPrefix } : {}),
        ...(form.limitPerIndex === undefined ? {} : { limit_per_index: form.limitPerIndex }),
    })];
    // Exercise the implicit CLI read from the same folder that owns the editor's native grant.
    const cli = await c.cli(args, { cwd: workspace, timeout: 120_000 });
    const actual = await c.record(label + '-editor', view.result.nativeResult ?? null);
    const control = await c.record(label + '-cli', cli);
    expect(view.result.nativeResult, 'Editor omitted the complete native search result');
    const comparison = await c.process('python', ['-B', path.join(__dirname, 'compare-reads.py'), 'text', actual, control], { allowFailure: true });
    if (comparison.code !== 0) throw new CaseError('product failure', comparison.stderr.trim() || 'Search parity failed');
    const hits = rows(view.result.nativeResult);
    const scoring = cli._meta?.[SCORING];
    for (const hit of hits) {
        expect(hit.citation?.path && hit.citation.start_line > 0 && (hit.publication?.token || typeof hit.publication === 'string'),
            'Native search omitted a path, line or revision');
    }
    const ordinary = view.result.hits;
    const nativeRanks = scoring?.state === 'scored' ? scoring.scored.map(item => item.ordinary_rank) : [];
    const shownRanks = view.result.scoring?.scores?.map(item => item.ordinaryRank) ?? [];
    expect(isDeepStrictEqual(shownRanks, nativeRanks), 'Editor and CLI reported different scored ranks');
    if (scoring?.state === 'scored') expect(view.result.scoring?.message, 'Editor omitted the scoring disclosure');
    return { view, cli, order: [...shownRanks.map(rank => ordinary[rank - 1]), ...ordinary.slice(shownRanks.length)] };
}

async function citation(c, view) {
    const hit = view.result?.hits?.[0];
    expect(hit?.path && hit.startLine > 0, 'No cited result is available to open');
    const selector = 'button';
    const ready = '[...document.querySelectorAll("button")].some(n=>n.textContent.trim()==="Open source" && !n.disabled)';
    await readView(c, EXPLORER, ready, 'Open source control');
    await c.ui.dispatch(EXPLORER, ready, '(()=>{const first=[...document.querySelectorAll(' + JSON.stringify(selector) +
        ')].find(n=>n.textContent.trim()==="Open source"&&!n.disabled);if(!first)return false;first.click();return true;})()');
    const expected = path.resolve(c.input.munarium, hit.path);
    let location;
    try {
        location = await c.ui.until(async () => {
            const value = await c.request('editor');
            if (samePath(value?.path, expected)) return value;
        }, 'cited file opened', 7000);
    } catch (error) {
        if (!/Editor UI timeout/.test(String(error))) throw error;
        throw new CaseError('product failure', 'Cited file did not open in VS Code');
    }
    expect(location.line === hit.startLine, 'Editor opened line ' + location.line + ' instead of ' + hit.startLine);
    await c.record('citation', { hit, location });
}

async function workbenchSearch(c, query, { selection = false } = {}) {
    await c.command('airk.workbench2.open');
    await listen(c, WORKBENCH, 'state', '__airkSuiteWorkbench');
    if (selection) {
        const symbol = c.input.queries.symbols.find(item => item.id === 'function');
        await c.request('select', { file: path.join(c.input.munarium, c.input.queries.files.source.path), line: symbol.line, identifier: symbol.name });
        await c.command('airk.workbench2.searchSelection');
    } else {
        const visible = 'input[aria-label="Search project indexes"]';
        const visibleForm = (await c.ui.document(WORKBENCH, '!!document.querySelector(' + JSON.stringify(visible) + ')'))?.value;
        const field = visibleForm ? visible : '#query';
        await setInput(c, WORKBENCH, field, query);
        await click(c, WORKBENCH, visibleForm ? '.wb-search button[type="submit"]' : '#search button[type="submit"]');
    }
    return await readView(c, WORKBENCH, observations('__airkSuiteWorkbench') +
        '?.map(e=>e.state).filter(state=>!state.busy && (state.error || (state.initialized && state.query===' + JSON.stringify(query) + '))).at(-1)',
        'settled Workbench search', 30_000);
}

async function createHistory(c, query) {
    await c.command('airk.workbench.focus');
    const field = 'textarea[aria-label="Request indexed evidence"]';
    const input = '/search ' + query + ' --mode lexical';
    await setInput(c, LEGACY, field, input);
    const expression = 'document.querySelector(' + JSON.stringify(field) + ')';
    await c.ui.dispatch(LEGACY, expression + '?.value===' + JSON.stringify(input),
        '(()=>{const input=' + expression + ';input.dispatchEvent(new KeyboardEvent("keydown",{key:"Enter",bubbles:true}));return true;})()');
    await readView(c, LEGACY, '[...document.querySelectorAll("article.turn .input")].some(n=>n.textContent.includes(' +
        JSON.stringify(query) + ')) && document.body.innerText.includes("Auto-saved")', 'auto-saved Workbench search', 35_000);
    const installedHistory = path.join(c.profile, 'User', 'globalStorage', 'iokaio.airk', 'workbench', 'installations', c.input.installId);
    const stat = await fs.stat(installedHistory);
    expect(stat.isDirectory(), 'Workbench history was not stored under the CLI installation ID');
}

async function reopenHistory(c, query) {
    await c.command('airk.workbench.focus');
    await click(c, LEGACY, 'button[aria-label="Session history"]');
    await click(c, LEGACY, '#session-history button.history-item');
    await readView(c, LEGACY, '[...document.querySelectorAll("article.turn .input")].some(n=>n.textContent.includes(' +
        JSON.stringify(query) + '))', 'reopened Workbench search history');
}

async function openRecords(c) {
    await c.command('airk.workbench2.open');
    await click(c, WORKBENCH, 'button', 'Local records');
    await readView(c, WORKBENCH, '!!document.querySelector(' + JSON.stringify(RECORDS) + ')', 'project dispositions');
}

async function coveringWorkspace(c, createFixture = createFixtureIndex) {
    let { munarium: workspace, index } = c.input;
    let query = c.input.queries.search[0].query;
    const resolve = folder => c.cli(['--root', folder, 'scope', 'resolve']);
    let resolved = await resolve(workspace);
    await c.record('scope-resolve', resolved);
    if (resolved.workspace) {
        // An Open workspace default grants reads but cannot save a project disposition
        // or exercise the covering-index route. Use the disposable project instead.
        index = await createFixture(c);
        workspace = c.fixture.source;
        query = 'Juniper Observatory';
        resolved = await resolve(workspace);
        await c.record('fixture-scope-resolve', resolved);
    }
    requireInput(!resolved.workspace && isDeepStrictEqual(resolved.selection?.index_ids, [index.id]) &&
        resolved.selection?.project_ids?.length > 0, 'The test folder did not resolve a single covering index with project membership');
    return { workspace, index, query };
}

async function saveNote(c, query) {
    // Establish the inferred project grant without saving a workspace default.
    await watchSearch(c);
    const scope = await search(c, query);
    await c.record('review-scope', scope);
    expect(scope.result && !scope.error, 'Implicit munarium search scope did not resolve');
    const view = await workbenchSearch(c, query);
    await c.record('workbench-search', { query, results: view.results, searchRead: view.searchRead, error: view.error });
    expect(view.results?.length > 0 && !view.error, view.error || 'Workbench did not return a citable search result');
    const selector = '.wb-results .wk-result-add:not(:disabled)[aria-pressed="false"]';
    const first = 'document.querySelector(' + JSON.stringify(selector) + ')';
    await readView(c, WORKBENCH, '!!' + first, 'add cited result to context');
    await c.ui.dispatch(WORKBENCH, '!!' + first, '(()=>{' + first + '.click();return true;})()');
    const attached = await readView(c, WORKBENCH, observations('__airkSuiteWorkbench') +
        '?.at(-1)?.state.composer.items.find(item=>!item.removed)', 'attached citation from the native read');
    const hit = view.results.find(result => result.id === attached.id);
    expect(hit, 'The cited composer item did not come from the settled search');
    await openRecords(c);
    const note = 'AIRK integrated suite review note ' + path.basename(c.input.run) + '/' + c.id;
    await setInput(c, WORKBENCH, RECORDS + ' form input[required]', 'AIRK integrated test');
    await setInput(c, WORKBENCH, RECORDS + ' form textarea', note);
    await listen(c, WORKBENCH, 'review.result', '__airkSuiteRecords');
    await click(c, WORKBENCH, RECORDS + ' form button', 'Save recommendation');
    const dialog = '(()=>{const dialogs=[...document.querySelectorAll(".monaco-dialog-box")].filter(n=>n.getBoundingClientRect().height);' +
        'return dialogs.some(dialog=>dialog.innerText.includes(' + JSON.stringify(note) + '));})()';
    await c.ui.until(async () => {
        const failure = (await c.ui.document(WORKBENCH, observations('__airkSuiteRecords') + '?.at(-1)?.error'))?.value;
        expect(!failure, 'Workbench rejected the review before confirmation: ' + failure);
        return (await c.ui.workbench(dialog))?.value;
    }, 'review confirmation for the exact note', 12_000);
    await c.ui.confirm('Confirm save', ['Save this review', note, hit.origin.source_relative_path]);
    const saved = await readView(c, WORKBENCH, observations('__airkSuiteRecords') + '?.at(-1)', 'native note saved');
    await c.record('saved-review', saved);
    expect(saved.result?.status === 'saved' && saved.result.evidence?.length === 1 && !saved.result.evidence_omitted,
        'Native note save omitted the note or its citation: ' + JSON.stringify(saved));
    return { id: saved.result.id, note, hit };
}

async function reopenNote(c, saved) {
    await openRecords(c);
    const recordId = RECORDS + ' > label > input';
    await setInput(c, WORKBENCH, recordId, saved.id);
    const present = (await c.ui.document(WORKBENCH, '!!' + observations('__airkSuiteRecords')))?.value;
    if (!present) await listen(c, WORKBENCH, 'review.result', '__airkSuiteRecords');
    await click(c, WORKBENCH, RECORDS + ' button', 'Reopen disposition');
    const reopen = await readView(c, WORKBENCH, observations('__airkSuiteRecords') +
        '?.findLast(e=>e.result?.status==="found" && e.result.id===' + JSON.stringify(saved.id) + ')', 'reopened native review');
    const citation = reopen.result.citations.find(item => item.status === 'available');
    expect(citation?.locator?.source_relative_path === saved.hit.origin.source_relative_path &&
        citation.locator.publication === saved.hit.origin.publication.token, 'Reopened citation changed file or revision');
    await click(c, WORKBENCH, RECORDS + ' label:has(input[type="checkbox"])', 'Show note text');
    await readView(c, WORKBENCH, 'document.querySelector(' + JSON.stringify(RECORDS) + ').innerText.includes(' +
        JSON.stringify(saved.note) + ')', 'saved note text');
    await c.record('reopened-review', reopen);
    return citation;
}

async function projectViews(c, expected) {
    await c.command('airk.dashboard.focus');
    await c.command('airk.explorer.open', '#overview');
    const names = JSON.stringify(expected.map(name => name.toLowerCase()));
    const view = await readView(c, EXPLORER, '(()=>{const text=document.body.innerText;return ' + names +
        '.every(name=>text.toLowerCase().includes(name))&&/\\bready\\b/i.test(text)&&text;})()', 'Explorer lists the expected ready indexes');
    return view;
}

async function withStoppedService(c, action) {
    let restart = false;
    const starting = await boundService(c);
    try {
        restart = true;
        const stop = await c.cli(['service', 'stop']);
        expect(['lifecycle', 'lifecycle_accepted'].includes(stop.status) && stop.record?.request?.action === 'stop',
            'Native Stop did not accept the requested lifecycle change');
        const stopped = await c.cli(['service', 'status']);
        expect(['stopped', 'not_running'].includes(stopped.service?.state), 'Native Stop did not settle');
        await action(async () => {
            await c.cli(['service', 'start']);
            const current = await boundService(c);
            expect(current.health.observation.instance !== starting.health.observation.instance, 'Native Start did not create a fresh instance');
            restart = false;
            await c.record('restart', { before: starting.health, after: current.health });
        });
    } finally {
        if (restart) {
            const observed = await c.cli(['service', 'status']);
            if (observed.service?.state !== 'running') await c.cli(['service', 'start']);
            await boundService(c);
        }
    }
}

async function installedProgramInventory(c) {
    const program = JSON.parse(c.input.pointerBefore).program;
    const entries = await fs.readdir(program, { withFileTypes: true, recursive: true });
    const inventory = {};
    for (const entry of entries.sort((a, b) => a.name.localeCompare(b.name))) {
        const file = path.join(entry.parentPath, entry.name);
        requireInput(!entry.isSymbolicLink(), 'Linked installed program excluded from the uninstall observation');
        if (entry.isFile()) {
            const hash = createHash('sha256');
            for await (const bytes of createReadStream(file)) hash.update(bytes);
            inventory[path.relative(program, file)] = hash.digest('hex');
        }
    }
    return inventory;
}

async function readProcessRoster(c) {
    const script = "Get-CimInstance Win32_Process | Where-Object Name -Match '^(airk.*|Code|claude|codex|copilot|grok|agy)\\.exe$' | " +
        'Select-Object Name,ProcessId,ParentProcessId,ExecutablePath | ConvertTo-Json -AsArray -Compress';
    const receipt = await c.process('pwsh', ['-NoProfile', '-Command', script]);
    return JSON.parse(receipt.stdout || '[]');
}

async function withEditorRecords(c, exercise, options) {
    const dirs = c.input.recordFixtures[c.id].map(({ slot, fixtureName }) => ({
        slot, fixtureName, directory: path.join(c.directory, slot),
    }));
    await withRecordProject(c, dirs, async fixture => {
        const notes = await seedRecords(c, fixture);
        try {
            await boot(c, options);
            await exercise(fixture, notes);
        } finally {
            try {
                await c.close();
            } catch (error) {
                c.fixtureWindowUnverified = true;
                throw error;
            }
        }
    });
}

async function writeRetainedRecords(c, file) {
    await c.ui.quickPick('Complete retained result', 'Workbench export');
    await c.ui.quickPick('Save JSON', 'Copy or save Workbench export');
    const selector = '.quick-input-widget input';
    const target = await c.ui.until(async () => {
        const result = await c.ui.workbench('(() => { const input = document.querySelector(' + JSON.stringify(selector) +
            '); if (!input?.getBoundingClientRect().height) return false; input.focus(); input.select(); return true; })()');
        return result?.value && result;
    }, 'the private editor save prompt');
    await target.client.call('Input.insertText', { text: file });
    await renderer(c, 'document.querySelector(' + JSON.stringify(selector) + ')?.value === ' + JSON.stringify(file),
        'the exact private Records output path');
    const enter = { key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13 };
    await target.client.call('Input.dispatchKeyEvent', { type: 'keyDown', ...enter });
    await target.client.call('Input.dispatchKeyEvent', { type: 'keyUp', ...enter });
}

async function browseEditorRecords(c, fixture, notes) {
    await c.command('airk.explorer.open', '#indexing/window');
    const selected = await c.ui.indexing({ action: 'windowScopeSelect', setName: fixture.name, project: fixture.project });
    await c.record('records-window-selection', selected);
    const args = { view: 'project_list', project_id: fixture.project, classes: [reviewClass] };
    const file = path.join(c.directory, 'retained-record-list.json');
    const request = await c.record('browse-records-request', args);
    await c.request('recordInput', { file: path.basename(request) });
    await Promise.all([c.command('airk.workbench2.exportRecords'), writeRetainedRecords(c, file)]);
    const result = JSON.parse(await fs.readFile(file, 'utf8'));
    expect(result.kind === 'records' && result.pages?.length === 1 && result.selection?.mode === 'complete',
        'Expected one complete retained Records page in the editor export');
    const editor = browsePage(result.pages[0].response, fixture.project, 50, 'full_text');
    const cli = browsePage(await c.cli(['records', 'list', '--project', fixture.project, '--class', 'review-note']),
        fixture.project, 50, 'full_text');
    expect(editor.next_cursor === null && isDeepStrictEqual(editor, cli),
        'Editor and CLI returned different complete Records pages');
    assertBrowsedNotes(editor.records, notes);
    await c.record('records-cli', cli);
    await c.takeScreenshot('records-browsing');
}

async function editorRecordRequest(c, label, request) {
    const file = await c.record(label + '-request', request);
    await c.request('recordInput', { file: path.basename(file) });
    await Promise.all([
        c.command('airk.workbench2.runRecordRequest'),
        c.ui.confirm('Run request', ['Run the Workbench record request in the active editor using your local AIRK installation?']),
    ]);
    const reply = await c.request('recordReply');
    await c.record(label + '-editor', reply);
    return reply;
}

const cases = {
    async '12.1'(c) {
        const check = await c.process('python', ['-B', path.join(__dirname, 'extension-inventory.py'),
            c.input.vsix, c.input.vsixSha256, '--installed', c.installed], { allowFailure: true });
        expect(check.code === 0, check.stderr.trim() || 'Installed VSIX inventory differs');
        await c.record('inventory', JSON.parse(check.stdout));
    },
    async '12.2'(c) {
        await boot(c, { workspace: c.input.munarium });
        await status(c, 'AIRK');
        const offers = await prompts(c);
        expect(!offers.some(text => /install|recover|not now/i.test(text)), 'Unexpected install or recovery prompt');
        await c.record('service', await boundService(c));
        await c.takeScreenshot('connected');
    },
    async '12.3'(c) {
        await withStoppedService(c, async start => {
            const before = await boot(c, { workspace: c.input.munarium });
            const recovery = await prompt(c, 'Start');
            expect(/service was stopped|not running/i.test(recovery) && !/install AIRK service/i.test(recovery),
                'Stopped service recovery did not offer Start exclusively from installation');
            await c.takeScreenshot('stopped');
            await start();
            await status(c, 'AIRK');
            expect((await c.request('extension')).pid === before.pid, 'Recovery reloaded the extension host');
            await c.takeScreenshot('reconnected');
        });
    },
    async '12.4'(c) {
        requireInput(c.input.allowServiceRemoval, 'Requires explicit -AllowServiceRemoval');
        requireInput(!c.input.pointerBefore, 'Run on a disposable Windows installation after removing AIRK separately');
        await boot(c, { fixtureHome: path.join(c.directory, 'home') });
        const initial = await c.request('bootstrap');
        expect(initial.releaseRequests.length === 0, 'Initial activation made a bootstrap network request');
        const notice = await prompt(c, 'AIRK Service is not installed');
        expect(['Download and install automatically', 'Install manually', 'Not now'].every(action => notice.includes(action)),
            'Absence notice omitted a bootstrap choice');
        await c.takeScreenshot('absent');
        await click(c, 'renderer', '.notification-toast .monaco-button,.notification-list-item .monaco-button', 'Not now');
        await c.reload();
        await status(c, 'AIRK Service not installed');
        expect(!(await prompts(c)).some(item => item.includes('Choose how to install')), 'Not now did not persist');
        const activation = await c.request('bootstrap');
        expect(activation.releaseRequests.length === 0, 'Activation made a bootstrap network request');
        for (const [choice, observed] of [
            ['Install manually', 'manual'],
            ['Download and install automatically', 'failed'],
        ]) {
            const choosing = c.command('airk.downloadService');
            await c.ui.quickPick(choice, '');
            await choosing;
            const trace = await c.request('bootstrap');
            if (observed === 'manual') {
                expect(trace.manualUrls.includes('https://airk.ioka.io/index.html'),
                    'Manual installation did not hand off to the official instructions');
            } else {
                const refusal = await prompt(c, 'Compatible AIRK release was not found');
                expect(trace.releaseRequests.length === 1 && trace.outcome?.kind === 'failed',
                    'The missing release did not fail with a typed outcome and only one metadata request');
                await c.record('unavailable-release', { trace, refusal });
                await c.takeScreenshot('release-unavailable');
            }
        }
    },
    async '12.5'(c) {
        const fixtureHome = path.join(c.directory, 'home');
        const local = path.join(fixtureHome, 'AppData', 'Local');
        const location = path.join(local, 'AIRK', 'install-pointer');
        const pointer = JSON.parse(c.input.pointerBefore);
        const exactDigest = '"record_sha256":"' + pointer.record_sha256 + '"';
        requireInput(c.input.pointerBefore.includes(exactDigest), 'Expected the canonical native pointer encoding');
        await fs.writeFile(path.join(location, 'current.json'),
            c.input.pointerBefore.replace(exactDigest, '"record_sha256":"' + '0'.repeat(64) + '"'), { flag: 'wx' });
        const before = await readProcessRoster(c);
        await boot(c, { fixtureHome });
        const recovery = await prompt(c, 'install_record_digest');
        await c.takeScreenshot('unverified');
        const after = await readProcessRoster(c);
        await c.record('recovery', { recovery, before, after });
        expect(!recovery.includes('Install AIRK Service'), 'Unverified-record recovery offers fresh installation');
        const prior = new Set(before.map(row => row.ProcessId));
        expect(!after.some(row => !prior.has(row.ProcessId) && /^(airk|claude|codex|copilot|grok|agy)\.exe$/i.test(row.Name)),
            'Unverified-record recovery started a new native process or agent');
    },
    async '12.6'(c) {
        const before = await boot(c, { installed: c.installed, workspace: c.input.munarium });
        await status(c, 'AIRK');
        const first = await boundService(c);
        const query = c.input.queries.search[0].query;
        await createHistory(c, query);
        await c.takeScreenshot('previous');
        await c.close();
        c.installed = await c.install();
        const after = await boot(c, { workspace: c.input.munarium });
        await status(c, 'AIRK');
        const second = await boundService(c);
        expect(before.version === c.input.previous.version && after.version === c.input.candidate.version &&
            first.service.installation.install_id === second.service.installation.install_id, 'Upgrade did not reconnect on the same installation');
        await reopenHistory(c, query);
        await c.takeScreenshot('upgraded');
    },
    async '12.7'(c) {
        const check = () => c.process('where.exe', ['airk']);
        const beforePath = await check();
        const before = await boundService(c);
        const originalProcesses = await readProcessRoster(c);
        const originalProgram = await installedProgramInventory(c);
        await boot(c, { workspace: c.input.munarium });
        await status(c, 'AIRK');
        const during = await readProcessRoster(c);
        await c.close();
        await c.code(['--uninstall-extension', 'iokaio.airk']);
        const listed = await c.code(['--list-extensions', '--show-versions']);
        expect(!listed.stdout.includes('iokaio.airk'), 'VSIX still appears in the isolated installed-extension list');
        const afterPath = await check();
        const after = await boundService(c);
        const remaining = await readProcessRoster(c);
        const processIds = new Set(originalProcesses.map(row => row.ProcessId));
        const editorOwned = during.filter(row => !processIds.has(row.ProcessId) && /^airk.*\.exe$/i.test(row.Name));
        const finalProgram = await installedProgramInventory(c);
        await c.record('uninstall', { before, after, editorOwned, remaining, originalProgram, finalProgram });
        expect(isDeepStrictEqual(finalProgram, originalProgram), 'Extension uninstall changed the installed AIRK program inventory');
        expect(beforePath.stdout === afterPath.stdout, 'AIRK PATH resolution changed after isolated uninstall');
        expect(before.health.observation.instance === after.health.observation.instance, 'Extension uninstall interrupted the service');
        expect(!remaining.some(row => editorOwned.some(owned => owned.ProcessId === row.ProcessId)), 'An editor-owned native helper remains');
    },
    async '12.8'(c) {
        const shim = path.join(c.profile, 'User', 'globalStorage', 'iokaio.airk', 'service-cli', 'bin');
        await fs.writeFile(path.join(shim, 'airk.cmd'), '', { flag: 'wx' });
        const env = { ...process.env, PATH: shim + path.delimiter + process.env.PATH };
        const before = await c.process('where.exe', ['airk'], { env });
        c.installed = await c.install();
        await boot(c, { workspace: c.input.munarium, extraPath: shim });
        await status(c, 'AIRK');
        const after = await c.process('where.exe', ['airk'], { env });
        const first = after.stdout.trim().split(/\r?\n/)[0];
        await c.record('legacy-shim', { before: before.stdout, after: after.stdout, first, realCli: c.input.airk });
        if (samePath(first, path.join(shim, 'airk.cmd'))) {
            throw new CaseError('known issue', 'A legacy PATH shim still wins where.exe airk after VSIX installation and activation');
        }
        expect(samePath(first, c.input.airk), 'PATH resolved an unexpected AIRK executable');
    },
    async '13.1'(c) {
        await boot(c, { workspace: c.input.munarium });
        await status(c, 'AIRK');
        await c.record('single-folder', await projectViews(c, [c.input.index.name]));
        await c.takeScreenshot('single-folder');
        await c.close();
        const second = await createFixtureIndex(c);
        const secondRoot = c.fixture.source;
        await c.record('second-index', { index: second, temporary: true });
        const folders = [c.input.munarium, secondRoot];
        const file = path.join(c.directory, 'indexed.code-workspace');
        await fs.writeFile(file, JSON.stringify({ folders: folders.map(root => ({ path: root })) }), { flag: 'wx' });
        const opened = await boot(c, { workspace: file });
        expect(opened.folders.length === 2 && folders.every(root => opened.folders.some(folder => samePath(folder, root))),
            'VS Code did not open both workspace folders');
        // The projects CLI and Explorer label registered folders by basename.
        await c.record('multi-root', await projectViews(c, [c.input.index.name, path.basename(secondRoot)]));
        await c.takeScreenshot('multi-root');
    },
    async '13.2'(c) {
        await boot(c, { workspace: c.input.munarium });
        await watchSearch(c);
        const errors = [];
        for (const query of c.input.queries.search.slice(0, 3)) {
            try {
                await searchParity(c, query.query, query.id);
                await c.takeScreenshot(query.id);
            } catch (error) {
                errors.push(error);
            }
        }
        if (errors.length) throw new CaseError(errors.find(item => !item.kind) ? 'harness failure' : errors[0].kind,
            errors.map(item => item.message).join(' | '));
    },
    async '13.3'(c) {
        await boot(c, { workspace: c.input.munarium });
        await watchSearch(c);
        const result = await search(c, c.input.queries.search[0].query);
        await c.record('search-view', result);
        await citation(c, result);
        await c.takeScreenshot('opened-source');
    },
    async '13.4'(c) {
        await boot(c, { workspace: c.input.munarium });
        const query = c.input.queries.symbols.find(item => item.id === 'function').name;
        const view = await workbenchSearch(c, query, { selection: true });
        await c.record('selection-view', { query, results: view.results, searchRead: view.searchRead, error: view.error });
        expect(view.searchRead?.response && !view.error, view.error || 'Selection search did not return its complete native result');
        const editor = await c.record('selection-editor', view.searchRead.response);
        const cli = await c.cli(['find', '--args', JSON.stringify({
            query, limit: 32, max_bytes: 65536, detail: true,
        })], { cwd: c.input.munarium });
        const native = await c.record('selection-cli', cli);
        const compared = await c.process('python', ['-B', path.join(__dirname, 'compare-reads.py'), 'text', editor, native], { allowFailure: true });
        expect(compared.code === 0, compared.stderr.trim() || 'Selection find parity failed');
        await c.takeScreenshot('selection');
    },
    async '13.5'(c) {
        const { workspace, query } = await coveringWorkspace(c);
        await boot(c, { workspace });
        const saved = await saveNote(c, query);
        await reopenNote(c, saved);
        await c.takeScreenshot('reopened-note');
        const opened = await readView(c, WORKBENCH,
            '[...document.querySelectorAll(' + JSON.stringify(RECORDS + ' button') + ')].some(button=>button.textContent.trim()==="Open source")',
            'Open source on the reopened note citation');
        expect(opened, 'The reopened citation cannot open its source');
        await click(c, WORKBENCH, RECORDS + ' button', 'Open source');
        const expected = path.join(workspace, saved.hit.origin.source_relative_path);
        const location = await c.ui.until(async () => {
            const value = await c.request('editor');
            return samePath(value?.path, expected) && value;
        }, 'reopened note source', 5000);
        expect(location.line === saved.hit.startLine, 'Reopened note citation opened the wrong line');
        await c.takeScreenshot('note-source');
    },
    async '13.6'(c) {
        const editor = await boot(c);
        expect(editor.folders.length === 0, 'Help opened with a workspace');
        await c.command('airk.management2.help');
        await listen(c, HELP, 'reply', '__airkSuiteHelp');
        await setInput(c, HELP, '.service-help input[name="lookup"]', 'What is indexed evidence?');
        await click(c, HELP, '.service-help button[type="submit"]', 'Search Help');
        const answer = await readView(c, HELP, observations('__airkSuiteHelp') + '?.at(-1)?.result', 'Help answer');
        await c.record('help', answer);
        expect(answer.output && !answer.unavailable, 'Folder-free Help did not answer');
        await c.takeScreenshot('help');
    },
    async '13.7'(c) {
        const { workspace, query } = await coveringWorkspace(c);
        const before = await boot(c, { workspace });
        let saved, historySaved = false;
        const failures = [];
        try { await createHistory(c, query); historySaved = true; } catch (error) { failures.push(error); }
        try { saved = await saveNote(c, query); } catch (error) { failures.push(error); }
        const first = await boundService(c);
        await c.close();
        const beforeReload = await boot(c, { workspace, persistent: true });
        let reloaded;
        try {
            reloaded = await c.reload();
            await status(c, 'AIRK');
            await c.takeScreenshot('reloaded-window');
        } catch (error) {
            failures.push(error);
        } finally {
            try { await c.close(); } catch (error) { failures.push(error); }
        }
        const reopened = await boot(c, { workspace });
        await status(c, 'AIRK');
        const last = await boundService(c);
        expect(before.pid !== reopened.pid &&
            first.service.installation.install_id === last.service.installation.install_id, 'Reopen did not retain the installation identity');
        if (reloaded) expect(beforeReload.pid !== reloaded.pid && reloaded.pid !== reopened.pid,
            'Reload did not replace the extension host');
        if (historySaved) {
            try {
                await reopenHistory(c, query);
                await c.takeScreenshot('reopened-history');
            } catch (error) { failures.push(error); }
        }
        if (saved) {
            try {
                await reopenNote(c, saved);
                await c.takeScreenshot('reopened-note');
            } catch (error) { failures.push(error); }
        }
        if (failures.length) throw new CaseError(failures.find(error => !error.kind) ? 'harness failure' : failures[0].kind,
            failures.map(error => error.message).join(' | '));
    },
    async '13.8'(c) {
        await boot(c, { workspace: c.input.munarium });
        const before = await c.cli(['scoring', 'status']);
        const query = c.input.queries.search.find(item => item.id === 'markdown').query;
        let changed = false;
        async function toggle(enabled) {
            await c.command('airk.management2.scoring');
            const button = enabled ? 'Enable Search reranking' : 'Turn off Search reranking';
            const ready = '[...document.querySelectorAll("button")].some(b=>b.textContent.trim()===' + JSON.stringify(button) + '&&!b.disabled)';
            await readView(c, MANAGEMENT, ready, button);
            changed = true;
            await click(c, MANAGEMENT, 'button', button);
            const settled = enabled ? 'Turn off Search reranking' : 'Enable Search reranking';
            await readView(c, MANAGEMENT, '[...document.querySelectorAll("button")].some(b=>b.textContent.trim()===' +
                JSON.stringify(settled) + '&&!b.disabled)', 'settled editor scoring setting');
            const actual = await c.cli(['scoring', 'status']);
            expect(actual.search_enabled === enabled, 'CLI scoring setting differs from the reviewed editor setting');
            await c.takeScreenshot(enabled ? 'enabled' : 'disabled');
        }
        try {
            if (before.search_enabled === false) await toggle(true);
            await toggle(false);
            await watchSearch(c);
            const off = await searchParity(c, query, 'without-scoring');
            await toggle(true);
            await watchSearch(c);
            const on = await searchParity(c, query, 'with-scoring');
            const identity = hit => [hit.path, hit.startLine, hit.endLine];
            expect(!isDeepStrictEqual(off.order.map(identity), on.order.map(identity)), 'Search scoring did not change the order for the recorded query');
        } finally {
            if (changed) {
                const current = await c.cli(['scoring', 'status']);
                if (current.search_enabled !== before.search_enabled) {
                    await c.cli(['scoring', before.search_enabled ? 'on' : 'off']);
                }
                const restored = await c.cli(['scoring', 'status']);
                expect(restored.search_enabled === before.search_enabled, 'Original search scoring setting was not restored');
            }
        }
    },
    async '13.9'(c) {
        await boot(c, { workspace: c.input.munarium });
        await watchSearch(c);
        const query = c.input.queries.search[0].query;
        const prior = await search(c, query);
        await c.record('prior-search', prior);
        expect(prior.result?.query === query && !prior.error, 'Baseline search failed before restart');
        await withStoppedService(c, async start => {
            const next = c.input.queries.search[2].query;
            try {
                const interrupted = await search(c, next, 9000);
                await c.record('interrupted', interrupted);
                await c.record('native-failure', interrupted.nativeFailure ?? null);
                await c.takeScreenshot('interrupted');
                expect(interrupted.failure?.retryable === true,
                    'Editor search was not marked retryable: ' + JSON.stringify(interrupted.failure ?? interrupted.error ?? null));
                expect(interrupted.nativeFailure?.error?.code, 'Editor dropped the native Stop refusal diagnostic');
                expect(isDeepStrictEqual(interrupted.result, prior.result), 'Retryable search changed the retained result');
            } finally {
                await start();
            }
            // Start a new observation before clicking Retry. Recovery can republish the interrupted session.
            await listen(c, EXPLORER, 'search.session', '__airkSuiteSearch');
            try {
                await click(c, EXPLORER, '.search-form button[type="submit"]', 'Retry search');
            } catch (error) {
                const control = (await c.ui.document(EXPLORER, `(() => {
                    const form = document.querySelector('.search-form');
                    const button = form?.querySelector('button[type="submit"]');
                    return { query: form?.querySelector('input')?.value, label: button?.textContent.trim(), disabled: button?.disabled };
                })()`).catch(() => undefined))?.value;
                await c.record('retry-control', control ?? null);
                throw error;
            }
            const recovered = await readView(c, EXPLORER,
                '(' + settledSearchAfterBusy.toString() + ')(' + observations('__airkSuiteSearch') + ', ' + JSON.stringify(next) + ')',
                'fresh search completion after Start for ' + next, 30_000);
            await c.record('recovered', recovered);
            await c.takeScreenshot('recovered');
            expect(recovered.result?.query === next && !recovered.error && !recovered.failure && !recovered.nativeFailure,
                'Fresh search after Start did not replace the retained result and clear the failure');
        });
    },
    async '13.11'(c) {
        await withEditorRecords(c, (fixture, notes) => browseEditorRecords(c, fixture, notes));
    },
    async '13.12'(c) {
        await withEditorRecords(c, async (fixture, [note]) => {
            await transferFromEditor(c, fixture, note, (label, request) => editorRecordRequest(c, label, request));
            await c.takeScreenshot('records-transfer');
        }, { persistent: true });
    },
    async '13.10'(c) {
        const { workspace, index, query } = await coveringWorkspace(c);
        const memberships = await c.cli(['library', 'list', '--kind', 'memberships', '--index', index.id]);
        requireInput(memberships.page?.items?.some(item => item.value.index_id === index.id), 'The covering index is not in an index set');
        await c.record('memberships', memberships);
        await boot(c, { workspace });
        await watchSearch(c);
        const { cli, view } = await searchParity(c, query, 'covering-index', workspace);
        for (const result of [body(cli), view.result.nativeResult]) {
            expect(result.schema === 'airk.combined-read/1' && result.selection?.selection?.owner === 'window' &&
                isDeepStrictEqual(result.selection.index_ids, [index.id]) &&
                result.members?.length === 1 && result.members[0].index_id === index.id,
                'Search did not return a combined window body limited to the covering index');
        }
        await c.takeScreenshot('covering-index');
    },
};

module.exports = { cases, coveringWorkspace, settledSearchAfterBusy, boot, workbenchSearch, WORKBENCH };
