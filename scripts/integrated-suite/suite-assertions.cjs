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
    assert.deepEqual(display.split(',').map(name=>name.trim()).sort(), [...expected].sort(),
        'Can read did not name both independently provisioned projects');
}

function assertRemovedScope(members, result, surviving) {
    assert.deepEqual([...members].sort(), [surviving], 'Search still admitted the removed folder');
    assert.deepEqual([...result].sort(), [surviving], 'Search returned the removed folder');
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

module.exports = { assertPassage, indexedFile, privateAgentTargets, assertProjectNames, assertRemovedScope, assertScrubbed, assertRecovery };