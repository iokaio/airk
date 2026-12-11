// SPDX-License-Identifier: Apache-2.0
// UI projection on explicitly synthetic native ResourceSnapshot fields; no hardware qualification.
import assert from 'node:assert/strict';
import test from 'node:test';
import {build} from 'esbuild';
import {fileURLToPath} from 'node:url';
const root=fileURLToPath(new URL('../',import.meta.url));
const built=await build({absWorkingDir:root,stdin:{contents:"export {resourceSummaryOf} from './src/pages';",resolveDir:root,sourcefile:'resources-summary-test.ts'},bundle:true,write:false,format:'esm',platform:'node',jsx:'automatic',jsxImportSource:'preact'});
const {resourceSummaryOf}=await import(`data:text/javascript;base64,${Buffer.from(built.outputFiles[0].text).toString('base64')}`);
const gib=1024**3;
test('resource summary shows observed memory and request capacity with policy reserved for Technical details',()=>{
 const rows=Object.fromEntries(resourceSummaryOf({status:'resources',observation:{configuration:{query_concurrency:16},logical_cpus:8,resident_workers:1,resident_limit:4,observed_rss_bytes:2*gib,available_memory_bytes:8*gib,detected_memory_bytes:16*gib,memory_reserved_bytes:3*gib,memory_limit_bytes:6*gib,query_headroom_bytes:gib,running_jobs:2,waiting_projects:3,telemetry_complete:true,pressure:false,provider_drain_error:false}}));
 assert.deepEqual(rows, {
   'Concurrent evidence requests': '16', 'Logical CPUs': '8', 'Resident workers': '1 of 4 slots',
   'Service memory in use': '2.0 GiB', 'System memory available': '8.0 GiB', 'System memory detected': '16.0 GiB',
   'Running jobs': '2', 'Waiting indexes': '3',
 });
});
test('missing, invalid and unsafe measurements remain unavailable rather than guessed or zero-filled',()=>{
 assert.deepEqual(resourceSummaryOf({status:'health'}),[]);
 const rows=Object.fromEntries(resourceSummaryOf({status:'resources',observation:{configuration:{query_concurrency:4.5},logical_cpus:-1,observed_rss_bytes:Number.MAX_SAFE_INTEGER+1}}));
 assert.deepEqual(rows, {
   'Concurrent evidence requests': 'Unavailable', 'Logical CPUs': 'Unavailable', 'Resident workers': 'Unavailable',
   'Service memory in use': 'Unavailable', 'System memory available': 'Unavailable', 'System memory detected': 'Unavailable',
   'Running jobs': 'Unavailable', 'Waiting indexes': 'Unavailable',
 });
 const partial=Object.fromEntries(resourceSummaryOf({status:'resources',observation:{logical_cpus:8,running_jobs:0}}));
 assert.equal(partial['Logical CPUs'],'8');
 assert.equal(partial['Running jobs'],'0');
 assert.equal(partial['Resident workers'],'Unavailable');
});
test('provider failures and memory pressure remain explicit even with complete telemetry',()=>{
 const snapshot={telemetry_complete:true,pressure:true,provider_drain_error:false};
 assert.equal(Object.fromEntries(resourceSummaryOf({status:'resources',observation:snapshot})).Resources,'Memory pressure. Background work may wait.');
 snapshot.provider_drain_error=true;assert.equal(Object.fromEntries(resourceSummaryOf({status:'resources',observation:snapshot})).Resources,'Provider recovery needs attention');
});
