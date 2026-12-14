// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { mkdtemp, readFile, rm, watch } from 'node:fs/promises';
import { join } from 'node:path';
import { once } from 'node:events';
import { openPage } from './catalogSetup.mjs';
import { editorJourney } from '../../vscode/scripts/catalog-management-journey.mjs';

export async function terminal(fixture, args, input) {
  const child = spawn(fixture.cli, ['--service-runtime-dir',fixture.control,...args],
    {stdio:['pipe','pipe','pipe'],windowsHide:true});
  const stdout = [], stderr = [];
  child.stdout.on('data', bytes => stdout.push(bytes));
  child.stderr.on('data', bytes => stderr.push(bytes));
  const closed = once(child,'close');
  child.stdin.end(input === undefined ? undefined : JSON.stringify(input));
  const [code] = await closed;
  assert.equal(code,0,Buffer.concat(stderr).toString());
  return Buffer.concat(stdout);
}

export async function download(press, button, file, directory) {
  const events = watch(directory,{signal:AbortSignal.timeout(15000)});
  const result = (async () => {
    for await (const event of events) {
      if (event.filename !== file) continue;
      // The browser puts an empty file in place first and fills it when the download ends.
      try { const bytes = await readFile(join(directory,file)); if (bytes.length) return bytes; }
      catch (error) { if (error.code !== 'ENOENT') throw error; }
    }
    throw Error('Download ended before '+file);
  })();
  try {
    await press(button);
    const bytes = await result;
    await rm(join(directory,file));
    return bytes;
  } finally { await events.return(); }
}

export async function catalogExports(ui, fixture) {
  const {browser, see, press, choose, type, open} = ui;
  const directory = await mkdtemp(join(process.env.TEMP,'airk-catalog-exports-'));
  // The project list is exported from Details in the Member indexes panel. The
  // page reads every page of the list by itself.
  const list = "[...document.querySelectorAll('section.panel')].find(node=>node.checkVisibility() && node.querySelector('h2')?.textContent==='Member indexes')";
  const control = list+".querySelector('.wb-export')";
  const select = (scope,tag,label) => "[...("+scope+").querySelectorAll('"+tag+"')].find(el=>el.textContent.trim()==="+JSON.stringify(label)+")";
  const button = label => "[...document.querySelectorAll('main button')].find(el=>el.checkVisibility() && el.textContent.trim()==="+JSON.stringify(label)+")";
  const wire = "window.wire.filter(row=>row.operation==='catalog.page' && row.input.catalog_page.request.kind==='projects')";
  const projected = "window.wire.filter(row=>row.operation==='workbench.result.export')";
  const filter = 'keep';
  try {
    await browser.call('Browser.setDownloadBehavior',{behavior:'allow',downloadPath:directory});
    await openPage(ui,'Projects');
    await see(wire+'.length===2 && '+control);
    const calls = await browser.evaluate(wire);
    const catalog = JSON.parse((await terminal(fixture,['--output','json','library','list','--kind','projects','--all'])).toString());
    assert.equal(catalog.status,'catalog_list');
    const native = catalog.pages;
    assert.equal(native.length,2);
    const pages = calls.map((call,index) => {
      assert.equal(call.status,200);
      assert.deepEqual(call.output.result,native[index]);
      assert.equal(native[index].page.revision,fixture.exportRevision);
      assert.deepEqual(call.input,{catalog_page:{request:{kind:'projects',index_id:null,project_id:null,
        after:index ? native[0].page.continuation : null, expected_catalog_revision:index ? fixture.exportRevision : null,
        limit:32,max_bytes:49152}}});
      return {request:call.input,response:{kind:'ok',status:200,envelope:call.output}};
    });
    const cliPages = pages.map((page,index)=>({request:page.request,response:native[index]}));
    const retainedItems = native.flatMap(value=>value.page.items);
    const seeds = Array.from({length:33},(_,n)=>'Export '+(n%5===0?'keep':'set')+' '+String(n).padStart(2,'0'));
    assert.deepEqual(retainedItems.map(item=>item.value.name).filter(name=>name.startsWith('Export ')).sort(),seeds.sort());
    const matching = retainedItems.filter(item=>item.value.name.toLowerCase().includes(filter));
    assert.equal(matching.length,7);
    const rowIds = native.flatMap((result,index)=>result.page.items.map((_,row)=>
      (index+1)+':/page/items/'+row));
    const expected = new Map();
    const compare = async () => {
      await open(control+".closest('details.airk-technical-details')");
      await open(control);
      for (const scope of ['complete','subset']) {
        const subset = scope==='subset';
        if (subset) {
          await press(select(control,'button','Select rows'));
          await see(control+".querySelectorAll('input[type=checkbox]').length==="+retainedItems.length);
          await type(control+".querySelector('input[type=search]')",filter);
        }
        const selection = subset ? {mode:'subset',filter,rows:rowIds} : {mode:'complete'};
        for (const format of ['json','markdown']) {
          await choose(control+".querySelector('select')",format);
          const observed = await browser.evaluate(projected+'.length');
          const bytes = await download(press,select(control,'button','Save '+(subset?'selected':'complete')+' export'),
            'airk-workbench-catalog.'+(format==='json'?'json':'md'),directory);
          const records = await browser.evaluate(projected+'.slice('+observed+')');
          assert.equal(records.length,1);
          const call = records[0];
          const capture = {schema:'airk.workbench.export-request/1',kind:'catalog',format,selection,pages};
          assert.deepEqual(call.input,capture);
          assert.equal(call.status,200,JSON.stringify(call.output));
          assert.deepEqual(bytes,Buffer.from(call.output.result.document,'utf8'));
          const cli = await terminal(fixture,['result','export','retained','--output','json'],{...capture,pages:cliPages});
          assert.deepEqual(bytes,cli);
          const key = scope+'-'+format;
          if (expected.has(key)) assert.deepEqual(bytes,expected.get(key));
          else expected.set(key,bytes);
          if (format==='json') {
            const doc = JSON.parse(bytes);
            assert.equal(doc.schema,'airk.workbench.export-document/1');
            assert.equal(doc.complete,true);
            assert.equal(doc.continuation,null);
            assert.equal(doc.loaded_rows,retainedItems.length);
            assert.equal(doc.omitted_by_filter,subset?retainedItems.length-matching.length:0);
            assert.equal(doc.omitted_by_selection,0);
            assert.deepEqual(doc.pages.flatMap(page=>page.rows.map(row=>row.value)),subset?matching:retainedItems);
            assert.deepEqual(doc.pages.map(page=>page.native_payload_omitted),[subset,subset]);
            if (!subset) assert.deepEqual(doc.pages.map(page=>page.response),native);
          }
        }
        if (subset) await press(select(control,'button','Use complete result'));
      }
    };
    await compare();
    await browser.call('Network.enable');
    const network = offline=>browser.call('Network.emulateNetworkConditions',{offline,latency:0,downloadThroughput:-1,uploadThroughput:-1});
    await network(true);
    try {
      await press(button('Refresh'));
      await see("[...document.querySelectorAll('[role=alert] h3')].some(el=>el.checkVisibility() && el.textContent==='Could not load your projects')");
      assert.equal(await browser.evaluate(wire+'.length'),2);
    } finally { await network(false); }
    // The failure takes the place of the list, so the list is read again first.
    await press(button('Try again'));
    await see(wire+'.length===4 && '+control);
    assert.deepEqual((await browser.evaluate(wire)).slice(2).map(call=>call.input),calls.map(call=>call.input));
    await compare();
    assert.equal(await browser.evaluate(wire+'.length'),4);
    await editorJourney(fixture,new Map(),false,{pages,expected});
    console.log('Browser, VS Code and CLI delivered identical projector bytes for complete/filtered JSON and Markdown before and after a failed reload at revision '+fixture.exportRevision+'.');
  } finally { await rm(directory,{recursive:true,force:true}); }
}
