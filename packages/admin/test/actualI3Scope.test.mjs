// SPDX-License-Identifier: Apache-2.0
// Complete packets from a separately observed real TLS/I3 fixture. The browser
// callbacks replay those exact packets; they do not replace live transport proof.
import assert from 'node:assert/strict';
import test from 'node:test';
import {readFile} from 'node:fs/promises';
import {createHash,webcrypto} from 'node:crypto';
import {createServer} from 'node:http';
import {once} from 'node:events';
import {resolve,join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {build} from 'esbuild';
import {browserSkip,browserHarness} from '../../ui/test/browserHarness.mjs';
import {person} from './person.mjs';

const root=fileURLToPath(new URL('../',import.meta.url));
const capture=process.env.AIRK_ACTUAL_I3_SCOPE_CAPTURE;
const skip=capture?false:'Set AIRK_ACTUAL_I3_SCOPE_CAPTURE to a complete private native capture.';
async function packets(){
 const directory=resolve(capture),read=async name=>JSON.parse(await readFile(join(directory,name),'utf8'));
 const execution=await read('execution.json');assert.equal(execution.complete,true);assert.deepEqual(execution.post_input_drift,[]);assert.equal(execution.fixture_removed,true);
 assert.equal(execution.result.cleanup.managed_stop.record.phase,'complete');
 const grant=await read('grant.json'),result=await read('read.json'),pages={};
 for(const kind of ['indexes','projects','memberships'])pages[kind]=await read(`catalog-${kind}.json`);
 const grantRaw=await readFile(join(directory,'grant.response.raw')),readRaw=await readFile(join(directory,'read.response.raw'));
 assert.equal(createHash('sha256').update(grantRaw).digest('hex'),'2a47cb34a1c4a7716363d7e649ffe48edbf138843f6cf4e69f4717373a2ad6e3');
 assert.equal(createHash('sha256').update(readRaw).digest('hex'),'ac626fa8150aa9d489175dfd0e0902a4ebeca8ecf51ad2c92030ccbe47955a87');
 assert.deepEqual(JSON.parse(grantRaw),grant.envelope);assert.deepEqual(JSON.parse(readRaw),result.envelope);
 const body=result.envelope.result.result.structuredContent;
 assert.notEqual(body.publication_vector.authority,grant.envelope.result.scope_identity);
 assert.equal(body.selection.selection.owner,'admin');
 assert.equal(body.selection.selection.scope_identity,grant.envelope.result.scope_identity);
 return {grant,result,pages,execution};
}

const proof = `
  import { returnedSearchScopeMatches, searchBody } from './src/SearchScreen';
  import { createBrowserNativeMetadataCodec } from '../ui/src/nativeMetadataCodec';
  export async function verifyCapture(result, binding, subtle, check = () => {}) {
    if (!returnedSearchScopeMatches(result, binding)) throw Error('The native scope did not match the captured grant.');
    const logical = await createBrowserNativeMetadataCodec(subtle).materializeNativeMetadata(searchBody(result), check);
    check();
    if (!returnedSearchScopeMatches(logical, binding, true)) throw Error('A restored member did not match the captured grant.');
    return logical;
  }
`;
const bindingFor = ({ grant }) => ({
  scopeIdentity: grant.envelope.result.scope_identity,
  catalogRevision: grant.request.admin_scope_grant.selection.expected_catalog_revision,
  indexIds: grant.request.admin_scope_grant.selection.index_ids,
  projectIds: grant.request.admin_scope_grant.selection.project_ids,
});
async function bundle(contents, platform, format) {
  return (await build({ absWorkingDir: root, stdin: { resolveDir: root, contents }, bundle: true, write: false,
    platform, format, jsx: 'automatic', jsxImportSource: 'preact' })).outputFiles[0].text;
}

test('actual native Admin grant and distinct combined authority pass the production scope and metadata readers', { skip }, async () => {
  const fixture = await packets();
  const compiled = await bundle(proof, 'node', 'esm');
  const { verifyCapture } = await import('data:text/javascript;base64,' + Buffer.from(compiled).toString('base64'));
  const raw = fixture.result.envelope.result, snapshot = structuredClone(raw);
  const binding = bindingFor(fixture);
  const logical = await verifyCapture(raw, binding, webcrypto.subtle);
  assert.equal(logical.members.length, 2);
  assert.ok(logical.members.every(member => member.result.scope_observation.selection.owner === 'admin'));
  assert.deepEqual(raw, snapshot);
  await assert.rejects(verifyCapture(raw, { ...binding, scopeIdentity: '00'.repeat(32) }, webcrypto.subtle), /did not match/);
  await assert.rejects(verifyCapture(raw, binding, webcrypto.subtle, () => { throw Error('Scope changed'); }), /Scope changed/);
});

test('actual I3 compressed result uses browser Web Crypto and shared Details copies the exact native response',
  { skip: browserSkip || skip }, async () => {
    const fixture = await packets();
    const script = await bundle(proof + `
      import { h, render } from 'preact';
      import { presentationComponents } from '../ui/src/presentation';
      window.showCapture = async (raw, binding) => {
        const logical = await verifyCapture(raw, binding, crypto.subtle);
        const details = presentationComponents(h).TechnicalDetails({ value: raw, filename: 'evidence.json' });
        render(details, document.getElementById('root'));
        return logical;
      };
    `, 'browser', 'iife');
    const server = createServer((_, response) => {
      response.setHeader('Content-Type', 'text/html');
      response.end('<!doctype html><div id="root"></div>');
    });
    server.listen(0, '127.0.0.1');
    await once(server, 'listening');
    let browser;
    try {
      browser = await browserHarness();
      const user = person(browser);
      await browser.call('Page.navigate', { url: 'http://127.0.0.1:' + server.address().port + '/' });
      await user.see('document.getElementById("root")');
      await browser.evaluate(script);
      const raw = fixture.result.envelope.result;
      const logical = await browser.evaluate('window.showCapture(' + JSON.stringify(raw) + ',' + JSON.stringify(bindingFor(fixture)) + ')');
      assert.ok(JSON.stringify(logical).includes('boundaryscopeproof'));
      assert.equal(await browser.evaluate('document.querySelector("details").open'), false);
      await browser.evaluate('Object.defineProperty(navigator,"clipboard",{configurable:true,value:{writeText:async value=>{window.copied=value;}}})');
      await user.open('document.querySelector("details")');
      await user.press('[...document.querySelectorAll("details button")].find(node => node.textContent.trim() === "Copy JSON")');
      await user.see('typeof window.copied === "string"');
      assert.equal(await browser.evaluate('window.copied'), JSON.stringify(raw, null, 2) + '\n');
    } finally {
      try { await browser?.close(); } finally { await new Promise((resolve, reject) => server.close(error => error ? reject(error) : resolve())); }
    }
  });
