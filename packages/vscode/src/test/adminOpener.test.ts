// SPDX-License-Identifier: Apache-2.0
// Standalone Admin launches through the verified airk image.
import { strict as assert } from 'node:assert';
import { test } from 'node:test';
import { ADMIN_PAGES } from '../explorerContracts';
import { AdminOpener, adminArgs, desktopFallback } from '../airkctl/features/adminOpener';
import type { InvokeResult } from '../airkctl/session';

const index = 'idx_' + '12'.repeat(16), set = 'prj_' + '34'.repeat(16);
test('admin arguments name the page and at most one index-library prefill, in airkctl flag form', () => {
    for (const page of ADMIN_PAGES) { assert.deepEqual(adminArgs({ page }), ['--page', page]); }
    assert.deepEqual(adminArgs({ page: 'index-library', forFolder: 'C:\\Users\\me\\My Docs' }), ['--page', 'index-library', '--for-folder', 'C:\\Users\\me\\My Docs']);
    assert.deepEqual(adminArgs({ page: 'index-library', showIndex: index }), ['--page', 'index-library', '--show-index', index]);
    assert.deepEqual(adminArgs({ page: 'index-library', showSet: set }), ['--page', 'index-library', '--project', set]);
    for (const bad of [
        { page: 'settings' }, { page: 'overview', forFolder: '/src' }, { page: 'index-library', showIndex: set }, { page: 'index-library', showSet: index },
        { page: 'index-library', forFolder: '/src', showIndex: index }, { page: 'index-library', forFolder: '--page' }, { page: 'index-library', forFolder: '' },
    ]) { assert.throws(() => adminArgs(bad as never), /AIRK Management cannot open this page/, JSON.stringify(bad)); }
});

test('standalone Admin invokes the browser launcher with the reviewed page', async () => {
    const calls: string[][] = [];
    const logs: string[] = [];
    const opener = new AdminOpener({
        open: async args => {
            calls.push([...args]);
            return { exitCode: 0, class: 'success', stdout: '', stderr: '' };
        },
        log: line => { logs.push(line); },
    });
    await opener.open({ page: 'index-library', showIndex: index });
    assert.deepEqual(calls, [['--page', 'index-library', '--show-index', index]]);
    assert.deepEqual(logs, ['AIRK Management (index-library) opened in the browser.']);
});

test('desktop launch recovery only uses a clean local bookmark on desktop refusal', () => {
    const path = '/admin/spaces/service/manage/overview';
    const address = 'http://127.0.0.1:49152' + path;
    const diagnostic = (value: string, code = 'admin_open_failed') => ({ code, message: 'Desktop refused.\n' + value });
    assert.match(desktopFallback(diagnostic(address), path) ?? '', /127\.0\.0\.1:49152\/admin\/spaces\/service\/manage\/overview/);
    assert.equal(desktopFallback(diagnostic(address, 'admin_launch_refused')), undefined);
    assert.equal(desktopFallback(diagnostic(address + '?l=one-time-secret')), undefined);
    assert.equal(desktopFallback(diagnostic(address), '/admin/spaces/service/manage/help'), undefined);
});

test('a failed launcher does not retain its stdout', async () => {
    const opener = new AdminOpener({
        open: async () => ({ exitCode: 4, class: 'refused', stdout: 'sensitive stdout', stderr: '' }),
        log: () => {},
    });
    await assert.rejects(opener.open({ page: 'overview' }), (error: { result?: InvokeResult }) => {
        assert.equal(error.result?.stdout, '');
        return true;
    });
});
