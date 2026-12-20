// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { test } from 'node:test';
import { basename } from 'node:path';
import { createWindowsProfile } from '../../packages/ui/test/browserProfiles.mjs';
import { openFixtureChromium } from './browser-edge.mjs';
import { adminBundle } from '../../packages/admin/test/adminBundle.mjs';
import { projectShellFixture, projectBase } from '../../packages/admin/test/projectShellFixture.mjs';
import { describe, indexes, project as fixtureProject, respond, query, passages, scopeIdentity } from '../../packages/ui/test/fixtures/workbenchSearch.mjs';
import { checkAgentLocation, checkRenderedFacts } from './browser-admin.mjs';
import { openIndexedFixture, readFixtureAnswer } from './browser-workbench.mjs';
import { indexedFile } from '../../packages/admin/test/workbenchFileFixture.mjs';
import suite from './suite-assertions.cjs';

const require = createRequire(import.meta.url);
const {SEARCH_INPUT, PAGE_TAB} = require('./extension-cases.cjs');
const flags = {skip:process.env.AIRK_TEST_BROWSER_FIXTURES !== '1',timeout:60000};

test('the built browser and editor expose the installed suite search and agent locators', flags, async () => {
  const executablePath = process.env.AIRK_BROWSER;
  assert.equal(basename(executablePath ?? '').toLowerCase(), 'chrome.exe');
  const files = await adminBundle();
  const executable = 'C:/Fixture/Codex/codex.exe';
  const binding = '6a'.repeat(32);
  const settingsEntries = [{key:'workbench.records.conversation.capture',kind:'choice',value:'outline'},
    {key:'workbench.records.conversation.retention',kind:'choice',value:'days_90'}];
  const indexed = indexedFile({path:'src/csv.rs',lines:['first private line','second private line']});
  let left = false;
  const fixture = await projectShellFixture(files,{async scopedResult({operation,body}) {
    if (left && operation === 'project.describe') return describe(indexes.slice(1,2),{catalog_revision:8});
    if (left && operation === 'catalog.page') {
      const {page} = respond(operation,body);
      const items = body.catalog_page.request.kind === 'memberships'
        ? [{kind:'membership',value:{project_id:fixtureProject,index_id:indexes[1].id,revision:2,
          rules:[{id:'rule_'+'6b'.repeat(16),mode:'subtree',reviewed_root:'6c'.repeat(32),
            at:{index_id:indexes[1].id,source_root_id:indexes[1].rootId,path:''}}]}}]
        : page.items;
      return {page:{...page,revision:8,items}};
    }
    if (operation === 'workbench.client_inventory') return {clients:[{adapter_id:'codex',executable}]};
    if (operation === 'agents.settings') return {status:'agent_settings',document:{schema:'airk.agent.settings/1',
      path:'agent-settings.json',exists:true,revision:'12'.repeat(8),digest:'fe'.repeat(32),section:'',
      sections:[],problems:[],entries:settingsEntries}};
    if (operation === 'catalog.page' && body.catalog_page.request.kind === 'indexes') {
      const response = respond(operation,body);
      return {...response,page:{...response.page,items:response.page.items.slice(0,1).map(item=>({
        ...item,value:{...item.value,backing:{...item.value.backing,binding}},
      }))}};
    }
    if (operation === 'usage.document') return {status:'usage_document',
      document:body.usage_document.read === 'policy' ? {mode:'aggregates_only'} : {
        status:'partial',report:{start_unix_ms:1796256000000,end_unix_ms_exclusive:1796860800000,calls:18,
          operations:{search:{calls:18,successful:17,failed:1}},clients:{codex:18},outside_scope_or_window:2},
        health:{complete_history:false},lifetime:{calls:18},
      }};
    if (operation === 'workbench.scope') return {...body,identity:'78'.repeat(32),
      selection:{owner:'admin',scope_identity:scopeIdentity,catalog_revision:body.expected_catalog_revision}};
    if (operation === 'search.call' && body.method.tools_call.tool === 'airk_search') return passages(operation,body);
    if (operation === 'search.call') {
      const args = body.method.tools_call.arguments;
      const read = body.method.tools_call.tool;
      if (read === 'airk_read_file' && args.start_line === 88) return respond(operation,body);
      const custom = await indexed.answer(operation,body);
      if (custom !== undefined) return custom;
    }
    if (operation === 'search.call' && body.method.tools_call.tool === 'airk_outline') return {
      status:'tool_result',result:{isError:true,structuredContent:{error:{code:'not_available',message:'No outline'}},content:[]}};
    if (['project.describe','catalog.page','catalog.detail','search.call','files.browse'].includes(operation)) return respond(operation,body);
  }});
  let chromium, profile;
  try {
    profile = await createWindowsProfile();
    chromium = await openFixtureChromium(executablePath, profile);
    const context = await chromium.browser.newContext();
    context.setDefaultTimeout(7000);
    try {
      const page = await context.newPage();
      await page.goto(fixture.origin + '/admin/spaces/service/manage/agents');
      await page.getByRole('button',{name:'Find installed agents',exact:true}).click();
      const table = page.getByRole('table',{name:'Detected agents',exact:true});
      const row = table.getByRole('row').filter({has:page.getByRole('button',{name:'Details for Codex',exact:true})});
      await table.getByRole('columnheader',{name:'Location',exact:true}).waitFor();
      const headings = await table.getByRole('columnheader').allTextContents();
      assert.ok(headings.includes('Location'));
      const cell = row.getByRole('cell').nth(headings.indexOf('Location'));
      await checkAgentLocation(cell,executable);
      await assert.rejects(checkAgentLocation(cell,'C:/Fixture/Wrong.exe'),/independent CLI inventory/);

      await page.goto(fixture.origin + '/admin/spaces/service/manage/records');
      const settings = page.getByRole('region',{name:'Record settings',exact:true});
      await checkRenderedFacts(settings,{Capture:'Outline only',Retention:'90 days'});
      await assert.rejects(checkRenderedFacts(settings,{Capture:'Full text'}),/independent CLI read/);
      await page.goto(fixture.origin + '/admin/spaces/service/manage/usage');
      await page.getByRole('combobox',{name:/^Index and source folder\b/}).selectOption(binding);
      await page.getByRole('combobox',{name:/^Date range\b/}).selectOption('7');
      await page.getByRole('button',{name:'Show usage',exact:true}).click();
      const report = page.locator('section.panel').filter({has:page.getByRole('heading',{name:/^Usage for Exporter/})});
      await checkRenderedFacts(report,{'Recorded calls':'18'});
      await assert.rejects(checkRenderedFacts(report,{'Recorded calls':'17'}),/independent CLI read/);
      await page.goto(fixture.origin + projectBase + '/workbench/search');
      await page.getByRole('search').getByRole('combobox',{name:'Scope',exact:true}).selectOption(indexes[0].id);
      await page.locator(SEARCH_INPUT).fill(query);
      await page.getByRole('button',{name:'Search',exact:true}).click();
      const result = page.getByRole('list',{name:'Search results',exact:true}).locator('li').first();
      await result.locator('[data-help-action=open-citation]').click();
      await result.getByRole('heading',{name:'Indexed passage',exact:true}).waitFor();
      const passage = await result.locator('.passage > pre').innerText();
      const expected = await import('node:fs/promises').then(fs=>
        fs.readFile(new URL('../../fixtures/workbench-v2/workspace/exporter/src/csv.rs',import.meta.url),'utf8'));
      suite.assertPassage({path:'src/csv.rs',revision:indexes[0].publication.token,start:88,end:89,text:passage},
        {path:'src/csv.rs',revision:indexes[0].publication.token,start:88,text:expected});
      assert.throws(()=>suite.assertPassage({path:'src/csv.rs',revision:indexes[0].publication.token,start:89,end:90,text:passage},
        {path:'src/csv.rs',revision:indexes[0].publication.token,start:88,text:expected}),/wrong line/);

      await result.locator('.wk-result-add').click();
      await result.locator('.wk-result-add[aria-pressed="true"]').waitFor();
      await page.locator('[data-help-action=message]:visible').fill('Keep this private draft');
      const card = await openIndexedFixture(page,'Exporter','src/csv.rs');
      await card.getByText('first private line',{exact:true}).waitFor();
      await page.getByRole('navigation',{name:'Workbench pages'}).getByRole('link',{name:'Evidence',exact:true}).click();
      const answer = await readFixtureAnswer(page,indexes[0].id,'src/csv.rs');
      await answer.getByText(/first private line/).filter({visible:true}).waitFor();
      const nav = page.getByRole('navigation',{name:'Workbench pages'});
      left = true;
      await nav.getByRole('link',{name:'Management',exact:true}).click();
      await page.getByRole('button',{name:'Refresh project',exact:true}).click();
      await page.getByText('The folders of this project changed. Removed: Exporter. Your message was kept; 1 context item from the old folders was removed. Search again.',{exact:true}).waitFor();
      await nav.getByRole('link',{name:'Evidence',exact:true}).click();
      await answer.waitFor({state:'detached'});
      await nav.getByRole('link',{name:'Search',exact:true}).click();
      await card.waitFor({state:'detached'});
      await result.waitFor({state:'detached'});

      const editor = await context.newPage();
      const {workbenchHtml} = require('../../packages/vscode/out/workbench/webview.js');
      const {initialState} = require('../../packages/vscode/out/workbench/model.js');
      const nonce = 'installed-suite-editor';
      const tag = '<script nonce="' + nonce + '">';
      await editor.setContent(workbenchHtml(nonce).replace(tag,tag +
        'window.sent=[];window.acquireVsCodeApi=()=>({postMessage(packet){sent.push(packet)}});'));
      const project = 'prj_' + '12'.repeat(16);
      const index = indexes[0];
      const state = {...initialState(), project, projects:[{id:project,name:'Private suite project',indexes:indexes.slice(0,2)}]};
      const present = state => editor.evaluate(state=>window.dispatchEvent(new MessageEvent('message',{data:{type:'state',state}})),state);
      await present(state);
      await editor.locator(PAGE_TAB).filter({hasText:'Search'}).waitFor();
      assert.match(await editor.title(),/Workbench/);
      assert.equal(await editor.evaluate(()=>document.visibilityState),'visible');
      await editor.locator(SEARCH_INPUT).fill('seeded editor query');
      await editor.locator('form[role="search"]').getByRole('button',{name:'Search',exact:true}).click();
      const search = await editor.evaluate(()=>sent.findLast(packet=>packet.type==='search'));
      assert.equal(search?.query,'seeded editor query');
      const hit = {id:'fixture-row',name:'Indexed file fixture',indexId:index.id,indexName:index.name,
        relative:'src/csv.rs',startLine:88,endLine:89,sourceState:'current',coverage:'complete',text:passage,
        origin:{index_id:index.id,source_relative_path:'src/csv.rs',publication:index.publication}};
      const searched = {...state,initialized:true,query:search.query,asked:{query:search.query,kind:'code'},results:[hit]};
      await present(searched);
      const editorRow = editor.locator('ul[aria-label="Search results"] > li').filter({hasText:' · src/csv.rs · lines 88–89'});
      await editorRow.locator('[data-help-action=open-citation]').click();
      assert.deepEqual(await editor.evaluate(()=>sent.findLast(packet=>packet.type==='row.open')),{type:'row.open',id:hit.id});
      await present({...searched,rows:{[hit.id]:{opened:{text:passage,truncated:false,observation:{}}}}});
      assert.equal(await editorRow.locator('.passage > pre').innerText(),passage);
      await editorRow.getByRole('button',{name:'Open file',exact:true}).click();
      assert.deepEqual(await editor.evaluate(()=>sent.findLast(packet=>packet.type==='open')),{type:'open',id:hit.id});
      await editorRow.locator('[data-help-action="add-to-context"]:not([aria-pressed="true"])').click();
      assert.equal(await editor.evaluate(()=>sent.findLast(packet=>packet.type==='context')?.id),hit.id);
      await editor.locator(PAGE_TAB).filter({hasText:'Records'}).click();
      await editor.locator(PAGE_TAB + '[aria-current="page"]').filter({hasText:'Records'}).waitFor();
      assert.match(await editor.title(),/Workbench/);
      assert.equal(await editor.evaluate(()=>document.visibilityState),'visible');
      await editor.locator(PAGE_TAB).filter({hasText:'Search'}).click();
      await present({...state,step:{id:'start'}});
      await editor.getByRole('heading',{name:'Start AIRK Service',exact:true}).waitFor();
      assert.equal(await editor.locator(SEARCH_INPUT).isDisabled(),true);
    } catch (error) {
      const current = context.pages().at(-1);
      const body = await current?.locator('body').innerText().catch(()=>undefined);
      throw new Error((body ?? '').slice(0,1300),{cause:error});
    } finally {
      await context.close();
    }
  } finally {
    try {
      await chromium?.close();
      await profile?.remove();
    } finally { await fixture.close(); }
  }
});