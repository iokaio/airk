// SPDX-License-Identifier: Apache-2.0
// What each outcome of a public command means to the extension. The documents
// are written here by hand from the contract of `airk.cli/1`.
import assert from 'node:assert/strict';
import test from 'node:test';
import { CommandError, commandResult } from '../airkctl/reply';

const failed = (code: string, message: string, more: Record<string, unknown> = {}) =>
    JSON.stringify({ schema: 'airk.cli/1', command: 'service.start', ok: false, error: { code, message, retryable: false, ...more } });

test('a success carries its complete data', () => {
    const data = { started: true, future: [1, null] };
    assert.deepEqual(commandResult(0, JSON.stringify({ schema: 'airk.cli/1', command: 'service.start', ok: true, data }) + '\n'), { exitCode: 0, class: 'success', data });
});

for (const [exit, klass, code] of [
    [1, 'refused', 'folder_not_found'], [2, 'usage', 'usage'], [3, 'service_missing', 'service_not_running'], [4, 'incompatible_pair', 'pair_mismatch'],
    [5, 'unsupported_capability', 'capability_missing'], [6, 'outcome_unknown', 'outcome_unknown'], [7, 'installation_unverified', 'record_unreadable'], [8, 'internal', 'internal'],
] as const) {
    test(`exit ${exit} is ${klass} and keeps the code, sentence and hint`, () => {
        assert.deepEqual(commandResult(exit, failed(code, 'It did not work.', { hint: 'Run airk service start.' })), {
            exitCode: exit, class: klass, error: { code, message: 'It did not work.', retryable: false, hint: 'Run airk service start.' },
        });
    });
}

test('a failure may name its job, its request and when to try again', () => {
    const more = { retryable: true, retry_after_ms: 1500, job_id: 'job_1', request_id: 'req_1' };
    assert.deepEqual(commandResult(1, failed('busy', 'AIRK is busy.', more)).error, { code: 'busy', message: 'AIRK is busy.', ...more });
});

test('an exit code and a document that disagree are not a success', () => {
    const invalid = { code: 'cli_reply_invalid', message: 'The AIRK reply and its exit code disagree.', retryable: false };
    assert.deepEqual(commandResult(1, '{"schema":"airk.cli/1","command":"open","ok":true,"data":{}}'), { exitCode: 1, class: 'internal', error: invalid });
    assert.deepEqual(commandResult(0, failed('busy', 'AIRK is busy.')), { exitCode: 0, class: 'internal', error: invalid });
});

for (const [name, text] of [
    ['nothing', ''], ['a table', 'Folders\n  docs'], ['another schema', '{"schema":"airk.cli/2","command":"open","ok":true,"data":{}}'],
    ['an ok without data', '{"schema":"airk.cli/1","command":"open","ok":true}'], ['data and an error', '{"schema":"airk.cli/1","command":"open","ok":true,"data":{},"error":{"code":"a","message":"b","retryable":false}}'],
    ['two documents', '{"schema":"airk.cli/1","command":"open","ok":true,"data":{}}\n{"schema":"airk.cli/1"}'],
] as const) {
    test(`${name} on exit 0 is not a success`, () => {
        assert.deepEqual(commandResult(0, text), { exitCode: 0, class: 'internal', error: { code: 'cli_reply_invalid', message: 'AIRK did not return a readable reply.', retryable: false } });
    });
}

test('an older airk that refuses the command line is named as such', () => {
    assert.deepEqual(commandResult(2, ''), { exitCode: 2, class: 'usage', error: { code: 'usage', message: 'This AIRK does not accept the command.', retryable: false } });
});

test('a command that was stopped never reports its partial output', () => {
    const whole = '{"schema":"airk.cli/1","command":"open","ok":true,"data":{}}';
    assert.equal(commandResult(0, whole, 'timeout').error?.code, 'command_timeout');
    assert.equal(commandResult(0, whole, 'overflow').error?.code, 'command_output_too_large');
    assert.equal(commandResult(null, '').class, 'internal');
});

test('the error of a command shows the sentence of AIRK', () => {
    const error = new CommandError(['service', 'start'], commandResult(1, failed('port_in_use', 'Port 7300 is in use.')));
    assert.deepEqual([error.message, error.code, error.retryable], ['Port 7300 is in use.', 'port_in_use', false]);
});
