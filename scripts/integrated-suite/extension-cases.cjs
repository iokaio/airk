// SPDX-License-Identifier: Apache-2.0
const fs = require('node:fs/promises');
const path = require('node:path');
const { isDeepStrictEqual } = require('node:util');
const { createHash } = require('node:crypto');
const { createReadStream } = require('node:fs');
const { EditorCase, CaseError, expect, requireInput, samePath } = require('./extension-window.cjs');
const { exitControl, exitNotice, verifyServiceExit, verifyLogExit } = require('./previous-exit.cjs');
const { catalogRows, createFixtureIndex } = require('./extension-fixture.cjs');
const { withRecordProject, seedRecords, browsePage, assertBrowsedNotes, reviewClass } =
    require('./records-cases.cjs');

const WORKBENCH = 'document.title.includes("Workbench") && document.visibilityState === "visible"';
const { assertPassage, indexedFile, privateAgentTargets, assertProjectNames, assertRecoveryCopies, assertHookResult } =
    require('./suite-assertions.cjs');
const SEARCH = 'form[role="search"]';
const PAGE_TAB = 'nav[aria-label="Workbench pages"] a';
const SEARCH_INPUT = SEARCH + ' input[type="search"][aria-label="Search this project"]';
const RESULT = 'ul[aria-label="Search results"] > li';
const MANAGEMENT = 'document.title === "AIRK Management" && document.visibilityState === "visible"';
const HELP = 'document.title === "AIRK Help" && !!document.querySelector("#help")';
const RECORDS = 'section[aria-label="Review decisions"]';
const SCORING = 'airk.workbench.search-scoring/1';

function body(envelope) {
    if (envelope?.structuredContent) return envelope.structuredContent;
    if (Array.isArray(envelope?.content)) {
        const text = envelope.content.find(part => part?.type === 'text')?.text;
        if (typeof text === 'string') return JSON.parse(text);
    }
    return envelope;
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
    const query = 'const matches=[...document.querySelectorAll(' + JSON.stringify(selector) + ')].filter(n=>!n.disabled && n.getClientRects().length' +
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

async function renderedTechnicalDetails(c, title, label) {
    const find = '[...document.querySelectorAll("section.panel")].find(panel=>panel.getClientRects().length && ' +
        'panel.firstElementChild?.textContent===' + JSON.stringify(title) + ')' +
        '?.querySelector(":scope > details.airk-technical-details")';
    const opened = await readView(c, MANAGEMENT, '(' + find + ')?.open === undefined ? undefined : {open:(' + find + ').open}', label);
    const closed = '(' + find + ')?.querySelector(":scope:not([open]) > summary")';
    if (!opened.open) {
        await c.ui.dispatch(MANAGEMENT, '!!' + closed,
            '(()=>{const summary=' + closed + ';if(!summary)return false;summary.click();return true;})()');
    }
    return JSON.parse(await readView(c, MANAGEMENT,
        '(' + find + ')?.querySelector(":scope[open] > pre")?.innerText || undefined', label));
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
async function boot(c, { workspace, fixtureHome, extraPath, persistent, peerWorkspace, installed = c.installed } = {}) {
    const observed = await c.open(workspace, installed, { fixtureHome, extraPath, persistent, peerWorkspace });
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

function settledSearchAfterBusy(events, query) {
    const sessions = (events ?? []).map(event => event.state).filter(state => state?.query === query);
    const busy = sessions.findLastIndex(session => session.busy);
    return busy >= 0 && busy < sessions.length - 1 ? sessions.at(-1) : undefined;
}

function assertNativeCitation(native, path, start, end, revision) {
    expect(rows(body(native)).some(row => row.citation?.path === path && row.citation.start_line === start &&
        row.citation.end_line === end && (row.publication?.token ?? row.publication) === revision),
        'Independent search did not report the same file, lines and revision');
}

async function searchParity(c, query, label, workspace = c.input.munarium) {
    const view = await workbenchSearch(c, query);
    await c.record(label + '-view', view);
    const observation = view.searchRead;
    expect(!view.error && observation?.request?.name === 'airk_search', view.error || 'Missing native passage search');
    const input = { query, limit: 32, max_bytes: 65536 };
    for (const [key, value] of Object.entries(input)) expect(observation.request.arguments[key] === value, 'Workbench search changed ' + key);
    const cli = await c.cli(['search', '--args', JSON.stringify(input)], { cwd: workspace, timeout: 120_000 });
    const actual = await c.record(label + '-editor', observation.response);
    const control = await c.record(label + '-cli', cli);
    const comparison = await c.process('python', ['-B', path.join(__dirname, 'compare-reads.py'), 'text', actual, control], { allowFailure: true });
    expect(comparison.code === 0, comparison.stderr.trim() || 'Whole native search responses differ');
    for (const hit of rows(body(observation.response))) expect(hit.citation?.path && hit.citation.start_line > 0 &&
        (hit.publication?.token || typeof hit.publication === 'string'), 'Missing native path, line or revision');
    const known = c.input.queries.search.find(item => item.query === query);
    if (known && workspace === c.input.munarium) {
        const hit = view.results.find(row => row.origin?.source_relative_path === known.path);
        expect(hit, 'Search omitted the known fixture file ' + known.path);
        expect(hit.origin.publication.token === await indexedFile(c.cli.bind(c), c.input.index.id, known.path),
            'Search used a stale indexed revision for ' + known.path);
        assertNativeCitation(cli, known.path, hit.startLine, hit.endLine, hit.origin.publication.token);
        const locator = ' · ' + known.path + ' · ' + (hit.startLine === hit.endLine ? 'line ' + hit.startLine : 'lines ' + hit.startLine + '–' + hit.endLine);
        await readView(c, WORKBENCH, '[...document.querySelectorAll(' + JSON.stringify(RESULT + ' .wb-locator') +
            ')].some(node=>node.textContent.includes(' + JSON.stringify(locator) + '))','rendered path and line range of the fixture result');
    }
    const scoring = cli._meta?.[SCORING];
    if (scoring?.state === 'scored') {
        expect(isDeepStrictEqual(view.codeScoring?.scored, scoring.scored), 'Scored rows differ from the CLI');
    }
    const order = await readView(c, WORKBENCH, '[...document.querySelectorAll(' + JSON.stringify(RESULT + ' .wb-locator') + ')].map(el => el.textContent)', 'displayed citation order');
    return { view, cli, order };
}

async function citation(c, view) {
    const expected = c.input.queries.search[0];
    const hit = view.results.find(row => row.origin?.source_relative_path === expected.path);
    expect(hit?.startLine > 0 && hit.endLine >= hit.startLine, 'Search omitted the seeded file or line range');
    const file = path.join(c.input.munarium, expected.path);
    const revision = await indexedFile(c.cli.bind(c), c.input.index.id, expected.path);
    const cli = await c.cli(['search','--args',JSON.stringify({query:expected.query,limit:32,max_bytes:65536})],{cwd:c.input.munarium});
    assertNativeCitation(cli, expected.path, hit.startLine, hit.endLine, revision);
    const source = await fs.readFile(file, 'utf8');
    const locator = ' · ' + expected.path + ' · ' + (hit.startLine === hit.endLine
        ? 'line ' + hit.startLine : 'lines ' + hit.startLine + '–' + hit.endLine);
    const row = '[...document.querySelectorAll(' + JSON.stringify(RESULT) + ')].find(row=>row.querySelector(".wb-locator")?.textContent.endsWith('
        + JSON.stringify(locator) + '))';
    const control = row + '?.querySelector("[data-help-action=open-citation]:not(:disabled)")';
    await readView(c, WORKBENCH, '!!(' + control + ')', 'search result with the expected locator');
    await c.ui.dispatch(WORKBENCH, '!!(' + control + ')', control + '.click()');
    const expectedPassage = {path: expected.path, revision, text: source};
    const shown = await readView(c, WORKBENCH, row + '?.querySelector(".passage > pre")?.textContent', 'inline indexed passage');
    assertPassage({path: expected.path, revision: hit.origin.publication.token, text: shown,
        start: hit.startLine, end: hit.endLine}, expectedPassage);
    const fileButton = row + ' && [...(' + row + ').querySelectorAll(".passage button:not(:disabled)")].find(b=>b.textContent.trim()==="Open file")';
    await c.ui.dispatch(WORKBENCH, '!!(' + fileButton + ')', '(' + fileButton + ').click()');
    const location = await c.ui.until(async () => {
        const value = await c.request('editor');
        return samePath(value?.path, file) && value.line === hit.startLine && value;
    }, 'Open file selected the seeded source and line', 7000);
    await c.record('citation', { result: hit, location, revision });
}

async function workbenchSearch(c, query, { selection = false, timeout = 30_000, view = WORKBENCH } = {}) {
    await c.command('airk.workbench2.open');
    await listen(c, view, 'state', '__airkSuiteWorkbench');
    if (selection) {
        const symbol = c.input.queries.symbols.find(item => item.id === 'function');
        await c.request('select', { file: path.join(c.input.munarium, c.input.queries.files.source.path), line: symbol.line, identifier: symbol.name });
        await c.command('airk.workbench2.searchSelection');
    } else {
        await click(c, view, PAGE_TAB, 'Search');
        await setInput(c, view, SEARCH_INPUT, query);
        await click(c, view, SEARCH + ' button[type="submit"]', 'Search');
    }
    return await readView(c, view,
        '(' + settledSearchAfterBusy.toString() + ')(' + observations('__airkSuiteWorkbench') + ', ' + JSON.stringify(query) + ')',
        'fresh Workbench search completion', timeout);
}

async function openRecords(c) {
    await c.command('airk.workbench2.open');
    await click(c, WORKBENCH, PAGE_TAB, 'Records');
    await readView(c, WORKBENCH, 'document.querySelector(' + JSON.stringify('[aria-label="Records"]') +
        ')?.checkVisibility()', 'project Records');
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
    const view = await workbenchSearch(c, query);
    await c.record('workbench-search', { query, results: view.results, searchRead: view.searchRead, error: view.error });
    expect(view.searchRead?.response && !view.searchRead.response.isError && view.results?.length > 0 && !view.error,
        view.error || 'Workbench did not return a successful, citable search response');
    const known = c.fixture ? 'observatory.md' : c.input.queries.search.find(item => item.query === query)?.path;
    expect(known, 'The review needs an independently named fixture file');
    const selector = '[data-help-action="add-to-context"]:not(:disabled):not([aria-pressed="true"])';
    const first = '[...document.querySelectorAll(' + JSON.stringify(RESULT) + ')].find(row=>' +
        'row.querySelector(".wb-locator")?.textContent.includes(' + JSON.stringify(' · ' + known + ' · ') +
        ') && row.querySelector(' + JSON.stringify(selector) + '))?.querySelector(' + JSON.stringify(selector) + ')';
    await readView(c, WORKBENCH, '!!' + first, 'add cited result to context');
    await c.ui.dispatch(WORKBENCH, '!!' + first, '(()=>{' + first + '.click();return true;})()');
    const attached = await readView(c, WORKBENCH, observations('__airkSuiteWorkbench') +
        '?.at(-1)?.state.composer.items.find(item=>!item.removed)', 'attached citation from the native read');
    const hit = view.results.find(result => result.id === attached.id);
    expect(hit, 'The cited composer item did not come from the settled search');
    const revision = await indexedFile(c.cli.bind(c), c.fixture?.index ?? c.input.index.id, known);
    const cli = await c.cli(['search','--args',JSON.stringify({query,limit:32,max_bytes:65536})],
        {cwd:c.fixture?.source ?? c.input.munarium});
    assertNativeCitation(cli, known, hit.startLine, hit.endLine, revision);
    expect(hit.origin.source_relative_path === known && hit.origin.publication.token === revision,
        'Saved citation differs from the independently named fixture file and revision');
    expect(attached.origin?.source_relative_path === known && attached.origin?.publication?.token === revision &&
        attached.lines?.first === hit.startLine && attached.lines?.last === hit.endLine,
        'Saved attachment changed the independently verified file, revision or selected lines');
    await openRecords(c);
    const formOpen = (await c.ui.document(WORKBENCH, 'document.querySelector(' + JSON.stringify(RECORDS) + ')?.checkVisibility()'))?.value;
    if (!formOpen) await click(c, WORKBENCH, '[aria-label="Records"] button', 'New decision');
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
    const table = 'table[aria-label="Saved records"]';
    await listen(c, WORKBENCH, 'records.result', '__airkSuiteRecordList');
    await click(c, WORKBENCH, '[aria-label="Records"] button', 'Back to first page');
    const listing = await readView(c, WORKBENCH, observations('__airkSuiteRecordList') +
        '?.findLast(message=>message.result?.response?.structuredContent?.schema==="airk.workbench.read-work-list/2")',
    'native project record list');
    const rows = listing.result.response.structuredContent.result.records.filter(row => row.status === 'found');
    const row = rows.findIndex(item => item.ref.id === saved.id && item.ref.class === 'review_note');
    expect(row >= 0, 'The project list omitted the saved review');
    await click(c, WORKBENCH, table + ' tbody tr:nth-child(' + (row + 1) + ') a');
    const selected = '[aria-label="Selected record"]';
    const present = (await c.ui.document(WORKBENCH, '!!' + observations('__airkSuiteRecords')))?.value;
    if (!present) await listen(c, WORKBENCH, 'review.result', '__airkSuiteRecords');
    await click(c, WORKBENCH, selected + ' button', 'Open saved decision');
    await click(c, WORKBENCH, selected + ' button', 'Open receipt');
    const reopen = await readView(c, WORKBENCH, observations('__airkSuiteRecords') +
        '?.findLast(e=>e.result?.status==="found" && e.result.id===' + JSON.stringify(saved.id) + ')', 'reopened native review');
    const citation = reopen.result.citations.find(item => item.status === 'available');
    expect(citation?.locator?.source_relative_path === saved.hit.origin.source_relative_path &&
        citation.locator.publication === saved.hit.origin.publication.token, 'Reopened citation changed file or revision');
    await readView(c, WORKBENCH, 'document.querySelector(' + JSON.stringify(selected) + ').innerText.includes(' +
        JSON.stringify(saved.note) + ')', 'saved note text');
    await c.record('reopened-review', reopen);
    return citation;
}

async function openFromSidebar(c) {
    const before = await c.request('workbenchTabs');
    await click(c, 'renderer', '.activitybar [aria-label^="AIRK"][role="tab"], .activitybar [aria-label^="AIRK"][role="button"]');
    const sidebar = '.part.sidebar .monaco-list-row';
    await renderer(c, '[...document.querySelectorAll(' + JSON.stringify(sidebar) +
        ')].some(row=>row.getClientRects().length && row.textContent.trim()==="Open Workbench")', 'AIRK setup side bar');
    expect(isDeepStrictEqual(await c.request('workbenchTabs'), before), 'Activity Bar opened an editor before Open Workbench');
    await click(c, 'renderer', sidebar, 'Open Workbench');
    await readView(c, WORKBENCH, 'true', 'Workbench opened from setup');
    await c.command('airk.workbench2.open');
    const tabs = await c.request('workbenchTabs');
    expect(tabs.length === 1 && tabs[0].active, 'Open Workbench did not focus the existing editor');
    return tabs;
}

async function sharedProfileWindows(c, fixture, workspace) {
    const secondWorkspace = c.input.munarium;
    const peer = new EditorCase({...c.input,run:c.directory},'peer');
    const privateView = projects => WORKBENCH + ' && ' + JSON.stringify(projects) +
        '.includes(document.querySelector("select[aria-label=Project]")?.value)';
    const searchBoth = async phase => {
        for (const [client, root, index, projectName, query, relative] of [
            [c,workspace,fixture.indexes[0].id,fixture.name,'brass telescope','observatory.md'],
            [peer,secondWorkspace,c.input.index.id,'munarium',c.input.queries.search[0].query,c.input.queries.search[0].path],
        ]) {
            const native = await c.cli(['--root',root,'scope','resolve'],{cwd:root});
            const projects = native.selection?.project_ids ?? native.default?.index_set_ids ?? [];
            const indexes = new Set(native.selection?.index_ids ?? native.default?.index_ids ?? []);
            for (const project of native.default?.index_set_ids ?? []) {
                const memberships = await c.cli(['library','list','--kind','memberships','--set',project,'--all']);
                for (const member of catalogRows(memberships,c.input.health.observation.catalog_clock.namespace,'membership')) {
                    indexes.add(member.index_id);
                }
            }
            expect(projects.length && indexes.has(index) && indexes.size === 1,'Independent window scope differed from ' + index);
            const result = await workbenchSearch(client,query,{view:privateView(projects)});
            const members = body(result.searchRead?.response)?.members?.map(row=>row.index_id);
            expect(!result.error && isDeepStrictEqual(members,[index]) &&
                result.results.some(row=>row.origin.index_id===index && row.origin.source_relative_path===relative) &&
                result.results.every(row=>indexes.has(row.origin.index_id)),
                'Shared-profile search used the other window scope');
            await c.record(phase+'-'+projectName,{scope:native,indexes:[...indexes],results:result.results});
        }
    };
    let peerReady = false, changed = false;
    const leaf = path.basename(secondWorkspace);
    const peerRenderer = '!!document.querySelector(".monaco-workbench") && document.title.includes(' + JSON.stringify(leaf) + ')';
    try {
        await boot(c,{workspace,persistent:true,peerWorkspace:secondWorkspace});
        await c.code(['--new-window',secondWorkspace,'--extensionDevelopmentPath',
            path.join(__dirname,'extension-driver')], {
            AIRK_INTEGRATED_PERSISTENT_WINDOW:'1', AIRK_INTEGRATED_PEER_WORKSPACE:secondWorkspace,
            AIRK_INTEGRATED_PEER_MAILBOX:peer.directory,
        });
        peer.ui = c.ui;
        peer.exited = c.exited;
        const ready = await peer.waitReady();
        peer.driverPid = ready.pid;
        peerReady = true;
        const opened = await peer.request('extension');
        expect(opened.folders.length === 1 && samePath(opened.folders[0],secondWorkspace),
            'The joined window did not open the requested workspace');
        const second = await c.ui.until(()=>c.ui.document(peerRenderer,'document.title','page'),'second window in the existing instance');
        expect(second.target?.id,'The first debugger did not discover the joined window');
        await searchBoth('shared-before');
        const target = ['scope','default','--workspace',workspace];
        await c.cli([...target,'--set',fixture.project]);
        changed = true;
        await searchBoth('shared-default');
        await peer.reload();
        await searchBoth('shared-reloaded');
        await withStoppedService(c,async start=>{
            await start();
            await searchBoth('shared-restarted');
        });
    } finally {
        try {
            if (changed) await c.cli(['scope','default','--workspace',workspace]);
            if (peerReady) {
                await peer.request('closePeer');
                await c.ui.until(async()=>!await c.ui.document(peerRenderer,'true','page'),'shared-profile peer closed');
            }
            await c.close();
        } catch (error) {
            c.fixtureWindowUnverified = true;
            throw error;
        }
    }
}

function connectNotices(saved, defer = false) {
    const rows = [...document.querySelectorAll('.notification-list-item')].filter(note=>note.getClientRects().length);
    const button = (row,label) => [...row.querySelectorAll('.monaco-button')].find(button=>button.textContent.trim()===label);
    const displayed = row => (row.querySelector('.notification-list-item-message')?.innerText ?? row.innerText).trim();
    const success = rows.find(row=>displayed(row).includes(saved));
    const dismiss = success && button(success,'Not now');
    if (defer) {
        if (!dismiss) return false;
        dismiss.click();
        return true;
    }
    return {
        connection:success && {message:displayed(success),defer:Boolean(dismiss)},
        recoveries:rows.filter(row=>button(row,'Copy recovery path')).map(displayed),
    };
}

async function connectPrivateAgent(c) {
    const workspace = path.join(c.directory,'fixture',c.fixtureName);
    expect(/^editor-fixture-[a-f0-9]{32}$/.test(c.fixtureName ?? '') && !samePath(workspace,c.input.munarium),
        'Agent connection requires the private fixture workspace');
    const inventory = await c.cli(['service','inventory']);
    const locations = inventory.inventory?.locations?.filter(row=>row.kind==='state');
    requireInput(locations?.length === 1 && path.isAbsolute(locations[0].path),'The CLI omitted the bound service runtime');
    const runtime = ['--runtime-dir',locations[0].path];
    const hooksStatus = () => c.cli(['agents','hooks','status','--client','codex','--development',...runtime],{cwd:workspace});
    const inspect = async () => {
        const manual = await c.cli(['agents','manual','--client','codex','--project-folder',workspace,...runtime],{cwd:workspace});
        const hooks = await hooksStatus();
        return privateAgentTargets(c.directory,[manual.file,hooks.file]);
    };
    const files = await inspect();
    expect(samePath(files[0],path.join(workspace,'.codex','config.toml')) &&
        samePath(files[1],path.join(c.directory,'home','.codex','hooks.json')),'Native command reported unexpected Codex targets');
    await fs.mkdir(path.dirname(files[0]));
    await fs.writeFile(files[0],'# Private fixture connection settings\n',{flag:'wx'});
    await fs.writeFile(files[1],'{"hooks":{}}\n',{flag:'wx'});
    const read = async () => {
        const observed = await inspect();
        expect(observed.every((file,i)=>samePath(file,files[i])),'Agent connection targets changed after review');
        return Promise.all(observed.map(file=>fs.readFile(file)));
    };
    const before = await read();
    const opened = await boot(c,{workspace,persistent:true});
    expect(opened.folders.length === 1 && samePath(opened.folders[0],workspace),'The editor opened a different project');
    const action = async choice => {
        const invoked = c.command('airk.setupAgent');
        void invoked.catch(()=>{});
        await c.ui.quickPick('Codex','Connect an agent to ' + path.basename(workspace));
        const dialog = '.monaco-dialog-box:has(.monaco-button)';
        await renderer(c,'[...document.querySelectorAll(' + JSON.stringify(dialog) + ')].some(box=>box.getClientRects().length && ' +
            '[...box.querySelectorAll(".monaco-button")].some(button=>button.textContent.trim()==="Connect") && ' +
            '[...box.querySelectorAll(".monaco-button")].some(button=>button.textContent.trim()==="Cancel"))','Connect and Cancel review');
        expect(isDeepStrictEqual(await read(),before),'Settings changed before connection confirmation');
        await click(c,'renderer',dialog+' .monaco-button',choice);
        if (choice === 'Cancel') return invoked;
        const saved = 'AIRK saved the Codex connection for ' + workspace + '. Restart the agent to connect.';
        const observe = '(' + connectNotices.toString() + ')(' + JSON.stringify(saved) + ')';
        const recoveries = new Set();
        let connection;
        await c.ui.until(async () => {
            const notices = (await c.ui.workbench(observe))?.value;
            if (notices?.connection) connection = notices.connection;
            for (const notice of notices?.recoveries ?? []) recoveries.add(notice);
            return connection && recoveries.size >= files.length;
        }, 'saved connection, hooks result and both recovery notices', 12000);
        if (connection.defer) {
            await c.ui.dispatch('!!document.querySelector(".monaco-workbench")',observe + '.connection?.defer',
                '(' + connectNotices.toString() + ')(' + JSON.stringify(saved) + ',true)', 'page');
        }
        await invoked;
        return {message:connection.message,copies:await assertRecoveryCopies(c.directory,[...recoveries],before)};
    };
    await action('Cancel');
    expect(isDeepStrictEqual(await read(),before),'Cancel changed the private settings file bytes');
    const notices = await action('Connect');
    const after = await read();
    assertHookResult(notices.message,before[1],after[1],await hooksStatus());
    expect(!after[0].equals(before[0]),'Connect did not change the project settings file');
    const listed = await c.cli(['agents','list','--project-folder',workspace,'--no-user',...runtime],{cwd:workspace});
    expect(listed.entries?.some(row=>samePath(row.file,files[0]) && row.serverKey==='airk'),
        'Independent connection check did not report the private project entry');
    const hashes = pair => pair.map(bytes=>createHash('sha256').update(bytes).digest('hex'));
    await c.record('private-agent-files',{files,before:hashes(before),after:hashes(after),notices,cancelUnchanged:true});
}

async function projectViews(c, expected) {
    await c.command('airk.management2.workspace');
    const names = JSON.stringify(expected.map(name => name.toLowerCase()));
    const view = await readView(c, MANAGEMENT, '(()=>{const text=document.body.innerText;return ' + names +
        '.every(name=>text.toLowerCase().includes(name)) && text;})()', 'Management lists the expected workspace indexes');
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
    const picker = '.quick-input-widget';
    const reviewNotes = picker + ' .monaco-list-row[role="checkbox"]';
    const pick = '(()=>{const widget=document.querySelector(' + JSON.stringify(picker) + ');' +
        'if(!widget?.getClientRects().length || !widget.innerText.includes("Choose the types of records to export"))return null;' +
        'return [...document.querySelectorAll(' + JSON.stringify(reviewNotes) + ')].find(row=>row.innerText.trim()==="Review notes");})()';
    const rendererOwner = '!!document.querySelector(".monaco-workbench")';
    await c.ui.dispatch(rendererOwner, '!!' + pick,
        '(()=>{const row=' + pick + ';if(!row || row.getAttribute("aria-checked")!=="false")return false;' +
        '(row.querySelector(".monaco-checkbox") ?? row).click();return true;})()', 'page');
    await renderer(c, pick + '?.getAttribute("aria-checked")==="true"', 'Review notes selected for export');
    await click(c, 'renderer', picker + ' button', 'OK');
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

async function selectRecordProject(c, fixture, eventName) {
    const project = JSON.stringify(fixture.project);
    const choices = 'section[aria-label="This window"] ul[aria-label="Projects and indexes"] input';
    const selector = choices + '[value="' + fixture.project + '"]';
    await readView(c, MANAGEMENT, '!!document.querySelector(' + JSON.stringify(selector + ':not(:disabled)') + ')',
        'available fixture index set');
    const script = '(()=>{const controls=[...document.querySelectorAll(' + JSON.stringify(choices) + ')];' +
        'for(const field of controls)if(field.checked!==(field.value===' + project + '))field.click();return true;})()';
    await c.ui.dispatch(MANAGEMENT, '!!document.querySelector(' + JSON.stringify(selector) + ')', script);
    const section = 'section[aria-label="This window"] button';
    await click(c, MANAGEMENT, section, 'Review selection');
    await click(c, MANAGEMENT, section, 'Apply to this window');
    return readView(c, MANAGEMENT, observations(eventName) +
        '?.at(-1)?.state.observations.find(row=>row.operation==="window.scope.apply" && row.ok && ' +
        'row.input.project_ids.length===1 && row.input.project_ids[0]===' + project + ' && !row.input.index_ids.length)',
    'native scope grant');
}

async function prepareRecordBrowse(c, fixture) {
    await c.command('airk.management2.workspace');
    await listen(c, MANAGEMENT, 'state', '__airkSuiteScope');
    const selected = await selectRecordProject(c, fixture, '__airkSuiteScope');
    await c.record('records-window-selection', selected);
    const file = path.join(c.directory, 'retained-record-list.json');
    return { file };
}

async function browseEditorRecords(c, fixture, notes, prepared) {
    const { file } = prepared ?? await prepareRecordBrowse(c, fixture);
    await Promise.all([c.command('airk.workbench2.exportRecords'), writeRetainedRecords(c, file)]);
    const result = JSON.parse(await fs.readFile(file, 'utf8'));
    expect(result.kind === 'records' && result.pages?.length === 1 && result.selection?.mode === 'complete',
        'Expected one complete retained Records page in the editor export');
    expect(isDeepStrictEqual(result.pages[0].request.arguments,
        { view: 'project_list', project_id: fixture.project, classes: [reviewClass], limit: 32 }),
        'Editor export requested a different project, record class or page size');
    const editor = browsePage(result.pages[0].response, fixture.project, 32, 'full_text');
    const cli = browsePage(await c.cli(['records', 'list', '--project', fixture.project, '--class', 'review-note', '--limit', '32']),
        fixture.project, 32, 'full_text');
    expect(editor.next_cursor === null && isDeepStrictEqual(editor, cli),
        'Editor and CLI returned different complete Records pages');
    assertBrowsedNotes(editor.records, notes);
    await c.record('records-cli', cli);
    await c.takeScreenshot('records-browsing');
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
        const recovery = await prompt(c, 'AIRK Service could not be verified. Review the installation.');
        await status(c, 'AIRK Service unverified');
        const verification = await c.request('fixtureInstallVerification');
        expect(verification.state === 'unverified' && verification.code === 'install_record_digest_mismatch',
            'The installed verifier refused the fixture for a different reason');
        await c.takeScreenshot('unverified');
        const after = await readProcessRoster(c);
        await c.record('recovery', { recovery, verification, before, after });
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
        await workbenchSearch(c, query);
        await c.takeScreenshot('previous');
        await c.close();
        c.installed = await c.install();
        const after = await boot(c, { workspace: c.input.munarium });
        await status(c, 'AIRK');
        const second = await boundService(c);
        expect(before.version === c.input.previous.version && after.version === c.input.candidate.version &&
            first.service.installation.install_id === second.service.installation.install_id, 'Upgrade did not reconnect on the same installation');
        const afterSearch = await workbenchSearch(c, query);
        expect(!afterSearch.error && afterSearch.searchRead?.response, 'Updated Workbench did not read from the retained installation');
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
        await fs.mkdir(shim, { recursive: true });
        const wrapper = path.join(shim, 'airk.cmd');
        const foreignFile = path.join(shim, 'foreign-control.cmd');
        const foreignBytes = Buffer.from('@rem Independently owned fixture control\r\n');
        await fs.writeFile(foreignFile, foreignBytes, { flag: 'wx' });
        const search = [shim, path.dirname(c.input.airk)].join(path.delimiter);
        const env = { ...process.env, PATH: search + path.delimiter + process.env.PATH };
        const first = async () => (await c.process('where.exe', ['airk'], { env })).stdout.trim().split(/\r?\n/)[0];
        await fs.writeFile(wrapper, '', { flag: 'wx' });
        c.installed = await c.install();
        await boot(c, { extraPath: search });
        await status(c, 'AIRK');
        expect(samePath(await first(), wrapper) && (await fs.readFile(wrapper)).length === 0,
            'The foreign empty command was changed');
        await c.close();
        const { stdout } = await c.process('pwsh', ['-NoProfile', '-Command',
            '[Environment]::GetFolderPath([Environment+SpecialFolder]::LocalApplicationData)']);
        const launcher = path.join(stdout.trim(), 'AIRK', 'launcher', 'airk-launcher.exe');
        expect(path.isAbsolute(launcher), 'The legacy launcher needs the Windows known-folder path');
        await fs.writeFile(wrapper, '@echo off\r\n"' + launcher + '" %*\r\nexit /b %errorlevel%\r\n');
        expect(samePath(await first(), wrapper), 'Fixture wrapper is not first on PATH');
        await boot(c, { extraPath: search });
        await status(c, 'AIRK');
        const after = await c.ui.until(async () => {
            try { await fs.lstat(wrapper); return false; }
            catch (error) { if (error.code !== 'ENOENT') throw error; }
            const resolved = await first();
            return samePath(resolved, c.input.airk) && resolved;
        }, 'verified shim retirement', 30_000);
        expect((await fs.readFile(foreignFile)).equals(foreignBytes), 'Foreign sibling changed during shim retirement');
        await c.record('legacy-shim', { preservedEmptyCommand: true, after, realCli: c.input.airk });
        expect(samePath(after, c.input.airk), 'PATH did not resolve the installed AIRK executable');
    },
    async '13.1'(c) {
        await boot(c, { workspace: c.input.munarium });
        await status(c, 'AIRK');
        const tabs = await openFromSidebar(c);
        await c.record('workbench-tabs', tabs);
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
        // Management lists the registered workspace folders.
        await c.record('multi-root', await projectViews(c, [c.input.index.name, path.basename(secondRoot)]));
        await c.takeScreenshot('multi-root');
    },
    async '13.2'(c) {
        await boot(c, { workspace: c.input.munarium });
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
        const result = await workbenchSearch(c, c.input.queries.search[0].query);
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
        const source = c.input.queries.files.source.path;
        const revision = await indexedFile(c.cli.bind(c), c.input.index.id, source);
        const definition = c.input.queries.symbols.find(item => item.id === 'function');
        expect(view.results.some(row => row.origin?.source_relative_path === source &&
            row.origin.publication.token === revision && row.startLine <= definition.line && row.endLine >= definition.line),
            'Selection search omitted the independently named definition and revision');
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
        await boot(c, { workspace, persistent:true });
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
        const question = 'How do I make a folder searchable?';
        const title = 'Create your first index';
        const topic = 'index-folder';
        const input = '.help-search input[name="question"]';
        const helpCall = args => c.cli(['tools', 'call', 'airk_help', '--args', JSON.stringify(args)]);
        await readView(c, HELP, 'document.querySelector(".help-start h2")?.textContent === "Getting started"', 'Help home');
        await listen(c, HELP, 'reply', '__airkSuiteHelp');
        await setInput(c, HELP, input, question);
        await click(c, HELP, '.help-search button[type="submit"]', 'Search');
        const answer = await readView(c, HELP, observations('__airkSuiteHelp') + '?.at(-1)?.result', 'Help answer');
        await c.record('help', answer);
        expect(answer.output && !answer.unavailable, 'Folder-free Help did not answer');
        const search = await helpCall({ question });
        const ranked = body(search);
        expect(ranked.documents[0]?.id === topic && isDeepStrictEqual(body(answer.output), ranked),
            'Workbench Help and CLI returned different ranked guides');

        await listen(c, HELP, 'reply', '__airkSuiteHelp');
        await click(c, HELP, '.help-results button', title);
        const article = await readView(c, HELP, observations('__airkSuiteHelp') + '?.at(-1)?.result', 'Help article');
        const canonical = await helpCall({ topic });
        const published = body(canonical);
        expect(!article.unavailable && published.title === title && published.content === ranked.documents[0].text &&
            isDeepStrictEqual(body(article.output), published), 'Workbench Help and CLI returned different guide content');
        const visible = await readView(c, HELP, '(() => {const page=document.querySelector(".help-screen");' +
            'const article=page?.querySelector("article");return article && {title:article.querySelector("h1")?.textContent,' +
            'text:article.innerText, diagnostics:page.innerText, selector:!!page.querySelector("select,textarea,details pre,input:not([type=search])")};})()',
            'readable Help article');
        expect(visible.title === title && /Choose a folder on this computer/.test(visible.text) && !visible.selector &&
            !/Technical details|Complete Help requests|Topic ID|Native tool definition/i.test(visible.diagnostics),
            'Help did not render the guide as readable text without internal controls');
        await c.record('help-article', { editor: article, cli: canonical });
        const tool = await helpCall({ tool: 'search_passages' });
        const definition = body(tool);
        expect(['search_passages', 'airk_search'].includes(definition?.tool) && typeof definition.content === 'string' &&
            definition.content.includes('inputSchema'), 'The CLI did not return the native tool definition');
        await c.record('help-tool', { cli: tool });
        await c.takeScreenshot('help');
    },
    async '13.7'(c) {
        const { workspace, query } = await coveringWorkspace(c);
        const before = await boot(c, { workspace });
        let saved;
        const failures = [];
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
            const choice = 'li:has(#scoring-search)';
            const review = 'section[aria-label="Review Sort passage search results"]';
            const checked = 'document.querySelector(' + JSON.stringify(choice + ' input[type="checkbox"]') + ')?.checked';
            await readView(c, MANAGEMENT, checked + ' === ' + !enabled, 'original editor scoring setting');
            await click(c, MANAGEMENT, choice + ' button', 'Review setting');
            changed = true;
            await click(c, MANAGEMENT, review + ' button', enabled ? 'Turn on' : 'Turn off');
            await readView(c, MANAGEMENT, checked + ' === ' + enabled, 'settled editor scoring setting');
            const actual = await c.cli(['scoring', 'status']);
            expect(actual.search_enabled === enabled, 'CLI scoring setting differs from the reviewed editor setting');
            await c.takeScreenshot(enabled ? 'enabled' : 'disabled');
        }
        try {
            if (before.search_enabled === false) await toggle(true);
            await toggle(false);
            const off = await searchParity(c, query, 'without-scoring');
            await toggle(true);
            const on = await searchParity(c, query, 'with-scoring');
            expect(!isDeepStrictEqual(off.order, on.order), 'Search scoring did not change the order for the recorded query');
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
        const query = c.input.queries.search[0].query;
        const prior = await workbenchSearch(c, query);
        await c.record('prior-search', prior);
        expect(prior.query === query && prior.searchRead?.response && !prior.error, 'Baseline search failed before restart');
        await withStoppedService(c, async start => {
            const next = c.input.queries.search[2].query;
            try {
                await c.command('airk.workbench2.open');
                await click(c, WORKBENCH, PAGE_TAB, 'Search');
                const stopped = await readView(c, WORKBENCH, '(()=>{const field=document.querySelector(' +
                    JSON.stringify(SEARCH_INPUT) + ');const heading=[...document.querySelectorAll("h2,h3")].find(node=>' +
                    'node.textContent==="Start AIRK Service" && node.checkVisibility());return heading && field?.disabled && ' +
                    '{heading:heading.textContent,reason:heading.parentElement.innerText};})()','Search blocked by the stopped service');
                await c.record('native-failure', stopped);
                await c.takeScreenshot('interrupted');
            } finally {
                await start();
            }
            const recovered = await workbenchSearch(c, next);
            await c.record('recovered', recovered);
            await c.takeScreenshot('recovered');
            expect(recovered.query === next && !recovered.error && recovered.searchRead?.response,
                'Fresh search after Start did not replace the retained result and clear the failure');
        });
    },
    async '13.11'(c) {
        await withEditorRecords(c, (fixture, notes) => browseEditorRecords(c, fixture, notes));
    },
    async '13.13'(c) {
        const manifest = JSON.parse(await fs.readFile(path.join(c.installed,'package.json'),'utf8'));
        const {views,viewsContainers,commands} = manifest.contributes;
        expect(isDeepStrictEqual(Object.keys(viewsContainers),['activitybar']) &&
            isDeepStrictEqual(viewsContainers.activitybar.map(item => item.id),['airk']) &&
            isDeepStrictEqual(Object.keys(views),['airk']) &&
            isDeepStrictEqual(views.airk.map(item => item.id),['airk.workbenchLauncher']), 'unexpected_view_contribution');
        for (const id of ['airk.workbench2.open','airk.management2.service','airk.management2.help']) {
            expect(commands.some(command => command.command === id),'missing_editor_command ' + id);
        }
        expect(!commands.some(row => row.command.startsWith('airk.explorer.') || row.command === 'airk.workbench.focus'),
            'retired_view_command');
        await boot(c,{workspace:c.input.munarium});
        await openFromSidebar(c);
        await c.takeScreenshot('activity-bar-workbench');
    },
    async '13.14'(c) {
        await boot(c,{workspace:c.input.munarium});
        const surfaces = [
            ['workbench','airk.workbench2.open',WORKBENCH],
            ['management','airk.management2.service',MANAGEMENT],
            ['help','airk.management2.help',HELP],
        ];
        const modeOn = (view,mode) => readView(c,view,'document.body.dataset.airkAppearance === ' + JSON.stringify(mode) +
            ' && document.querySelector(".airk-appearance-toggle")?.getAttribute("aria-checked") === ' +
            JSON.stringify(String(mode === 'dark')), 'applied ' + mode + ' appearance');
        for (const [,command] of surfaces) await c.command(command);
        for (const [source,command,surface] of surfaces) {
            for (const mode of ['light','dark']) {
                await c.command(command);
                await modeOn(surface,mode === 'dark' ? 'light' : 'dark');
                await click(c,surface,'.airk-appearance-toggle');
                await modeOn(surface,mode);
                for (const [name,reveal,view] of surfaces) {
                    await c.command(reveal);
                    await modeOn(view,mode);
                    await c.takeScreenshot(source + '-' + name + '-' + mode);
                }
            }
        }
    },
    async '13.15'(c) {
        await boot(c,{workspace:c.input.munarium});
        await c.command('airk.management2.service');
        await readView(c,MANAGEMENT,'(window.__airkSuitePanel = performance.timeOrigin)','Management panel identity');
        for (const [action,label] of [['stop','Stop AIRK Service'],['restart','Stop for restart']]) {
            const before = (await c.cli(['service','health'])).observation;
            let stopped = false;
            try {
                const status = await renderedTechnicalDetails(c, 'Service status',
                    'authenticated service observation');
                expect(status.result?.envelope?.result?.observation?.instance === before.instance,
                    'lifecycle_review_instance_mismatch');
                await click(c, MANAGEMENT, 'button', 'Review ' + action);
                const confirm = 'form.confirm';
                const button = confirm + ' button[type="submit"]';
                const phrase = action + ' service';
                await readView(c, MANAGEMENT, 'document.querySelector(' + JSON.stringify(button) + ')?.disabled === true',
                    'Lifecycle confirmation is required');
                await setInput(c, MANAGEMENT, confirm + ' input', phrase);
                stopped = true;
                await click(c, MANAGEMENT, button, label);
                await readView(c, MANAGEMENT, 'document.body.innerText.includes("Start AIRK Service")', 'service exit');
                await c.ui.until(async () => (await c.cli(['service','status'])).service.state === 'not_running',
                    'previous service stopped',90_000);
                await click(c,MANAGEMENT,'button','Start AIRK Service');
                await c.ui.until(async () => { const health=(await c.cli(['service','status'])).service.health;
                    return health?.instance && health.instance !== before.instance; },'replacement service ready',90_000);
                stopped = false;
                const reconnect = await readView(c,MANAGEMENT,'(() => {const buttons=[...document.querySelectorAll("button:not(:disabled)")];' +
                    'return buttons.some(b=>b.textContent==="Reconnect") ? "needed" : buttons.some(b=>b.textContent==="Review stop") && "ready";})()',
                    'Management connection state');
                if (reconnect === 'needed') await click(c,MANAGEMENT,'button','Reconnect');
                await readView(c,MANAGEMENT,'window.__airkSuitePanel === performance.timeOrigin && [...document.querySelectorAll("button:not(:disabled)")].some(b=>b.textContent==="Review stop")',
                    'same Management panel reconnected');
                await c.takeScreenshot(action + '-reconnected');
            } finally {
                if (stopped && (await c.cli(['service','status'])).service.state === 'not_running') await c.cli(['service','start']);
            }
        }
    },
    async '13.16'(c) {
        const [slot] = c.input.recordFixtures[c.id];
        const directory = path.join(c.directory,slot.slot);
        const workspace = path.join(directory,'fixture',slot.fixtureName);
        await withRecordProject(c,[{...slot,directory}],async fixture => {
            const notes = await seedRecords(c,fixture);
            const reader = new EditorCase({...c.input,run:c.directory},'reader');
            try {
                await fs.copyFile(path.join(c.profile,'User','settings.json'),path.join(reader.profile,'User','settings.json'));
                reader.installed = await reader.install();
                const windows = [await boot(c,{workspace}), await boot(reader,{workspace})];
                expect(windows[0].pid !== windows[1].pid && !samePath(c.profile,reader.profile),'private_profiles_not_distinct');
                await c.command('airk.management2.workspace');
                await listen(c,MANAGEMENT,'state','__scopePair');
                await selectRecordProject(c, fixture, '__scopePair');
                const prepared = await prepareRecordBrowse(reader, fixture);
                await c.command('airk.workbench2.open');
                const outcomes = await Promise.allSettled([
                    (async () => {
                        const view = await workbenchSearch(c,'brass telescope');
                        expect(!view.error && view.searchRead?.response,'search_receipt_missing');
                        const result = body(view.searchRead.response);
                        const members = result.members?.map(m=>m.index_id) ?? result.publications?.members?.map(m=>m.index_id);
                        expect(isDeepStrictEqual(members,[fixture.indexes[0].id]),'search_scope_mismatch');
                        const label = await readView(c,WORKBENCH,'document.querySelector("select[aria-label=Project] option:checked")?.textContent','displayed search scope');
                        expect(label.trim() === fixture.name && !/prj_[a-f0-9]{32}/.test(label),'project_display_name_mismatch');
                        await c.record('concurrent-search',{label,members,read:view.searchRead});
                    })(),
                    browseEditorRecords(reader,fixture,notes,prepared),
                ]);
                for (const outcome of outcomes) if (outcome.status === 'rejected') throw outcome.reason;
            } finally {
                const closed = await Promise.allSettled([c.close(),reader.close()]);
                c.fixtureWindowUnverified = closed.some(r => r.status === 'rejected');
                expect(!c.fixtureWindowUnverified,'private_reader_window_cleanup_failed');
            }
            await sharedProfileWindows(c, fixture, workspace);
        });
    },
    async '13.19'(c) {
        const dirs = c.input.recordFixtures[c.id].map(slot => ({...slot, directory:path.join(c.directory,slot.slot)}));
        const cleanup = [];
        const lane = prefix => ({...c, cli:c.cli.bind(c), record:(label,value)=>{
            if (label === 'records-fixture-cleanup') cleanup.push(value);
            return c.record(prefix + '-' + label,value);
        }, get fixtureWindowUnverified(){return c.fixtureWindowUnverified;}});
        try {
            await withRecordProject(lane('first-project'),[dirs[0]], first =>
            withRecordProject(lane('second-project'),[dirs[1]], async second => {
                const folders = dirs.map(slot=>path.join(slot.directory,'fixture',slot.fixtureName));
                const workspace = path.join(c.directory,'can-read.code-workspace');
                await fs.writeFile(workspace,JSON.stringify({folders:folders.map(path=>({path}))}),{flag:'wx'});
                try {
                    const opened = await boot(c,{workspace});
                    expect(opened.folders.length === 2 && folders.every(folder=>opened.folders.some(root=>samePath(root,folder))),
                        'The editor missed a private workspace folder');
                    expect(first.project !== second.project,'Two independently created projects are required');
                    await c.record('can-read-control',[first,second].map(item=>({project:item.project, folders:item.indexes.map(index=>index.name)})));
                    await c.command('airk.workbench2.open');
                    await setInput(c,WORKBENCH,'textarea[data-help-action="message"]','Suite preview only, do not send');
                    await click(c,WORKBENCH,'button[data-help-action="prepare-turn"]','Preview outgoing turn');
                    const value = await readView(c,WORKBENCH,
                        '[...document.querySelectorAll("dl.reviewed dt")].find(node=>node.textContent==="Can read")?.nextElementSibling?.textContent',
                        'the reviewed Can read field');
                    const expected = [first,second].map(item=>({project:item.name,folders:item.indexes.map(index=>index.name)}));
                    assertProjectNames(value,expected);
                    await c.record('can-read',{shown:value,expected});
                } finally {
                    await c.close().catch(error=>{ c.fixtureWindowUnverified = true; throw error; });
                }
            }));
        } finally {
            await c.record('records-fixture-cleanup',{removable:cleanup.length===2 && cleanup.every(result=>result.removable),projects:cleanup});
        }
    },
    async '13.20'(c) {
        await connectPrivateAgent(c);
    },
    async '13.18'(c) {
        const folder = path.join(c.directory, 'untrusted-folder');
        await c.open(folder, c.installed, { installedOnly: true });
        const indicator = await renderer(c, `[...document.querySelectorAll('.statusbar-item')]
            .find(el => el.getBoundingClientRect().height && /Restricted Mode/i.test(el.innerText))?.innerText`,
            'restricted_mode_missing');
        await c.record('restricted-mode', { folder, indicator });
        await c.takeScreenshot('restricted-mode');
    },
    async '13.17'(c) {
        const control = await exitControl(c);
        await boot(c);
        for (const screen of ['service','jobs']) {
            await c.command('airk.management2.' + screen);
            const service = screen === 'service';
            if (!service) {
                await click(c, MANAGEMENT, '[aria-label="Jobs and logs views"] button', 'Logs');
                await click(c, MANAGEMENT, 'button', 'Check recent service logs');
            }
            const title = service ? 'Service status' : 'Recent service logs';
            const details = await renderedTechnicalDetails(c, title, screen + ' previous-exit details');
            const result = details.result?.envelope?.result;
            const notice = JSON.stringify(exitNotice);
            if (service) {
                verifyServiceExit(result.observation, control);
                const count = await readView(c, MANAGEMENT, '[...document.querySelectorAll("[role=status]")]' +
                    '.filter(row=>row.getClientRects().length && row.innerText.includes(' + notice + ')).length + 1', 'Service exit notice count');
                expect(count - 1 === Number(control.forced), 'Service rendered the wrong previous-exit notice');
            } else {
                const position = verifyLogExit(result.page.records, control);
                if (control.forced) await readView(c, MANAGEMENT,
                    'document.querySelectorAll(\'table[aria-label="Log entries"] tbody tr\')[' + position + ']?.innerText.includes(' + notice + ')',
                    'previous exit in the matching log row');
            }
            await c.takeScreenshot(screen + '-previous-exit');
        }
        await c.record('exit-control',control);
    },
    async '13.10'(c) {
        const { workspace, index, query } = await coveringWorkspace(c);
        const memberships = await c.cli(['library', 'list', '--kind', 'memberships', '--index', index.id]);
        requireInput(memberships.page?.items?.some(item => item.value.index_id === index.id), 'The covering index is not in an index set');
        await c.record('memberships', memberships);
        await boot(c, { workspace });
        const { cli, view } = await searchParity(c, query, 'covering-index', workspace);
        for (const result of [body(cli), body(view.searchRead.response)]) {
            expect(result.schema === 'airk.combined-read/1' && result.selection?.selection?.owner === 'window' &&
                isDeepStrictEqual(result.selection.index_ids, [index.id]) &&
                result.members?.length === 1 && result.members[0].index_id === index.id,
                'Search did not return a combined window body limited to the covering index');
        }
        const selection = body(view.searchRead.response).selection;
        const projects = catalogRows(await c.cli(['library','list','--kind','projects','--all']),
            c.input.health.observation.catalog_clock.namespace,'project');
        const active = await c.cli(['--root',workspace,'scope','resolve']);
        const projectIds = active.selection.project_ids;
        const names = projectIds.map(id => projects.find(project => project.id === id)?.name);
        expect(names.length && names.every(Boolean) && isDeepStrictEqual(active.selection.index_ids,selection.index_ids),
            'display_scope_catalog_mismatch');
        const displayed = await readView(c,WORKBENCH,
            '(()=>{const option=document.querySelector("select[aria-label=Project] option:checked");' +
            'return option && {id:option.value,name:option.textContent.trim()};})()', 'resolved scope label');
        expect(displayed.name === names[projectIds.indexOf(displayed.id)] && !/(?:idx|prj)_[a-f0-9]{32}/i.test(displayed.name),
            'scope_display_name_mismatch');
        await c.record('displayed-scope',{displayed,projectIds,indexIds:selection.index_ids});
        await c.takeScreenshot('covering-index');
    },
};

module.exports = { cases, saveNote, coveringWorkspace, settledSearchAfterBusy, boot, workbenchSearch, WORKBENCH, SEARCH_INPUT, PAGE_TAB };
