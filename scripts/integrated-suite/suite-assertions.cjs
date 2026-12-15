// SPDX-License-Identifier: Apache-2.0
const assert = require('node:assert/strict');
const fs = require('node:fs/promises');
const path = require('node:path');

function nativeBody(value) {
    if (value?.structuredContent) return value.structuredContent;
    const text = value?.content?.find?.(part => part.type === 'text')?.text;
    return typeof text === 'string' ? JSON.parse(text) : value;
}

async function indexedFile(cli, index, relative) {
    let info = nativeBody(await cli(['tools', 'call', 'airk_file_info', '--index', index,
        '--args', JSON.stringify({path: relative, response_mode: 'full'})]));
    if (info?.schema === 'airk.combined-read/1') {
        assert.deepEqual(info.members.map(row => row.index_id), [index]);
        info = nativeBody(info.members[0].result);
    }
    const content = Array.isArray(info?.content) ? info : info?.content ?? info;
    const revision = content?.read?.publication?.token ?? content?.publication?.token;
    assert.match(revision ?? '', /^(?:airk-r1:[a-f0-9]{32}:\d+:)?[a-f0-9]{64}$/i, 'Independent file observation omitted its indexed revision');
    return revision;
}

function assertPassage(actual, expected) {
    assert.equal(actual.path, expected.path, 'The citation named the wrong file');
    assert.equal(actual.revision, expected.revision, 'The citation used the wrong indexed revision');
    assert.ok(Number.isInteger(actual.start) && Number.isInteger(actual.end) &&
        actual.start > 0 && actual.end >= actual.start, 'The citation line range is invalid');
    if (expected.start !== undefined) assert.equal(actual.start, expected.start, 'The citation started at the wrong line');
    const lines = expected.text.replace(/\r\n/g, '\n').split('\n');
    assert.ok(actual.end <= lines.length, 'Cited lines are outside the seeded file');
    assert.equal(actual.text.replace(/\r\n/g, '\n').trimEnd(),
        lines.slice(actual.start - 1, actual.end).join('\n').trimEnd(), 'The displayed lines differ from the seeded file');
}

async function privateAgentTargets(directory, reported) {
    const root = await fs.realpath(directory);
    const inside = (parent, target) => {
        const rel = path.relative(parent, target);
        return rel && !path.isAbsolute(rel) && rel !== '..' && !rel.startsWith('..' + path.sep);
    };
    const files = [];
    for (const file of reported) {
        assert.ok(typeof file === 'string' && path.isAbsolute(file) && inside(directory, file),
            'Installed agent command omitted a private target or reported an out-of-case path');
        for (let ancestor = file; inside(directory, ancestor); ancestor = path.dirname(ancestor)) {
            try {
                const actual = await fs.realpath(ancestor);
                assert.ok(inside(root, actual), 'An agent target resolves outside the case directory');
            } catch (error) {
                if (error.code !== 'ENOENT') throw error;
                // A dangling link is not a missing file.
                await fs.lstat(ancestor).then(() => assert.fail('An agent target is a dangling link'),
                    error => { if (error.code !== 'ENOENT') throw error; });
            }
        }
        files.push(file);
    }
    assert.equal(new Set(files).size, reported.length, 'Native command repeated an agent target');
    return files;
}

function assertProjectNames(display, expected) {
    assert.doesNotMatch(display,/could not (?:name|confirm)/i,'Can read contained an unnamed scope');
    const actual = display.split(' · ').map(group => {
        const [project, ...folders] = group.split(': ');
        return [project, folders.join(': ').split(', ').sort()];
    }).sort(([left],[right])=>left.localeCompare(right));
    const organized = expected.map(({project,folders})=>[project,[...folders].sort()])
        .sort(([left],[right])=>left.localeCompare(right));
    assert.deepEqual(actual,organized,'Can read did not match each project to its fixture folders');
}

async function assertRecoveryCopies(directory, notices, originals) {
    const reported = notices.map(message => /^The recovery copy at (.+?) holds your earlier settings\./.exec(message)?.[1]);
    assert.equal(reported.length,originals.length,'Connect did not show one recovery notice per file');
    const copies = await privateAgentTargets(directory,reported);
    const remaining = [...originals];
    for (const copy of copies) {
        const bytes = await fs.readFile(copy);
        const match = remaining.findIndex(expected=>expected.equals(bytes));
        assert.ok(match >= 0,'Recovery copy did not hold either original settings file');
        remaining.splice(match,1);
    }
    return copies;
}

function assertHookResult(message, original, current, status) {
    assert.ok(message.includes('Recording hooks installed.'),'Connect did not report installing the recording hooks');
    assert.ok(!current.equals(original),'The hooks file did not change');
    const {hooks} = JSON.parse(current.toString('utf8'));
    assert.ok(status.events?.length && status.events.every(event=>event.installed && event.current &&
        hooks?.[event.event]?.some(entry=>entry.hooks?.some(hook=>hook.type === 'command' && hook.command))),
        'The hooks file and the independent hook status did not confirm the reported install');
}

function assertRemovedScope(members, result, surviving) {
    assert.deepEqual([...members].sort(), [surviving], 'Search still admitted the removed folder');
    assert.deepEqual([...result].sort(), [surviving], 'Search returned the removed folder');
}

const signOutNote = 'Signing out ends access in every AIRK tab in this browser and clears unsent messages. ' +
    'Run airk open to open AIRK again. An agent that is already working keeps running. ' +
    'Answer its permission questions or stop it before you sign out.';

function assertSignOutNote(text) {
    assert.ok(text.replace(/\s+/g,' ').trim().includes(signOutNote),
        'The signed-in page did not explain what sign-out clears and what the agent keeps doing');
}

function assertScrubbed(text, protectedText) {
    for (const fragment of protectedText) {
        assert.ok(fragment && !text.includes(fragment), 'The old tab still exposes project text after sign-out');
    }
}

function assertRecovery(actual, expected) {
    assert.equal(actual.document, expected.document, 'The original recovery document was replaced');
    assert.equal(actual.draft, expected.draft, 'Recovery lost the unsent draft');
    assert.equal(actual.scope, expected.scope, 'Recovery changed the selected scope');
    assert.equal(actual.previews, 0, 'An old preview remained usable');
    assert.equal(actual.canSend, false, 'A stale preview could be sent after recovery');
    assert.equal(actual.searches, 1, 'No search may be resubmitted before Retry');
    assert.equal(actual.submissions, 0, 'An unsent draft started an agent');
}

module.exports = { assertPassage, indexedFile, privateAgentTargets, assertProjectNames, assertRecoveryCopies, assertHookResult,
    assertRemovedScope, assertScrubbed, assertRecovery, assertSignOutNote };