// SPDX-License-Identifier: Apache-2.0
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

const parity = JSON.parse(readFileSync(join(__dirname,
    '../../../../fixtures/split/parity/airkctl_reads_print_what_airk_printed.json'), 'utf8'));
const published = JSON.parse(parity.cases['catalog status'].stdout);
const control = JSON.parse(readFileSync(join(__dirname, '../../src/test/fixtures/setupNativeControl.json'), 'utf8'));

export const setupBinding = control.catalogDetail.detail.item.value.backing.binding as string;
export const setupIndex = control.catalogDetail.detail.item.value.id as string;

export function setupCatalogDetail(id: string, removed = false) {
    const reply = structuredClone(control.catalogDetail);
    reply.detail.item.value.id = id;
    if (removed) reply.detail.item = null;
    return reply;
}

export function setupIndexStatus(available: boolean) {
    const reply = structuredClone(published);
    if (!available) {
        // The MCP summary's unpublished state has no publication or file count.
        Object.assign(reply.structuredContent, { index_state: 'unavailable', publication: null, files: null });
        reply.content[0].text = JSON.stringify(reply.structuredContent);
    }
    return reply;
}

export function setupIndexProgress(state: 'idle' | 'queued' | 'running' | 'failed' | 'paused' | 'settled', done = 96, total = 312) {
    if (state === 'idle' || state === 'queued' || state === 'settled') return structuredClone(control[state]);
    const reply = structuredClone(control.progress);
    const { observation } = reply;
    reply.project = observation.worker.project = observation.job.project = setupBinding;
    reply.project_paused = observation.progress.paused = state === 'paused';
    observation.job.kind = 'index';
    observation.job.state = state === 'failed' ? 'failed' : 'running';
    observation.progress.phase = 'extracting';
    observation.progress.captured_files = done;
    observation.progress.total_files = total;
    return reply;
}