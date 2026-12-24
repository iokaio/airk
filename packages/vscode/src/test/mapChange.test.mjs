// SPDX-License-Identifier: Apache-2.0
// Where a file of an editor lies in the approved folders, and what Map change
// asks for it. The folder lists are written by hand.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { build } from 'esbuild';

const { outputFiles: [bundle] } = await build({ entryPoints: [fileURLToPath(new URL('../webviews/mapChange.ts', import.meta.url))], bundle: true, write: false, format: 'esm', platform: 'neutral', logLevel: 'warning' });
const { activeSourceOf, openingFor } = await import(`data:text/javascript;base64,${Buffer.from(bundle.text).toString('base64')}`);

const root = (id, path, more = {}) => ({ id, primary: true, alias: null, path, ...more });
const folder = (id, name, ...roots) => ({ id, name, roots, complete: true });
const LIST = { complete: true, groups: [], folders: [
  folder('work', 'Work', root('w1', 'D:\\work'), root('w2', 'D:\\shared\\rules', { primary: false, alias: 'rules' }), root('w3', 'D:\\shared\\old', { primary: false })),
  folder('exporter', 'Exporter', root('e1', 'D:\\work\\exporter')),
] };
const source = (path, more = {}) => ({ path, name: path.split('\\').at(-1), line: 87, symbol: 'settlement_date', unsaved: false, ...more });
const opening = (value, list = LIST) => openingFor(value, { kind: 'ok', value: list });

test('the folder with the longest root holds the file, whatever the case of the path', () => {
  assert.deepEqual(activeSourceOf({ path: 'd:\\Work\\Exporter\\src\\csv.rs', unsaved: true }, LIST), { at: { index_id: 'exporter', source_root_id: 'e1', path: 'src/csv.rs' }, unsaved: true });
  assert.deepEqual(activeSourceOf({ path: 'D:\\work\\exporter-old\\csv.rs', unsaved: false }, LIST), { at: { index_id: 'work', source_root_id: 'w1', path: 'exporter-old/csv.rs' }, unsaved: false });
  assert.equal(activeSourceOf({ path: 'D:\\other\\csv.rs', unsaved: false }, LIST), null);
  assert.equal(activeSourceOf(null, LIST), null);
  assert.equal(activeSourceOf({ path: 'D:\\work\\csv.rs', unsaved: false }, null), null, 'nothing is guessed before the folders are known');
});
test('a root in the long form of Windows is the same place as the short one of the editor', () => {
  const long = { complete: true, groups: [], folders: [
    folder('drive', 'Drive', root('d1', '\\\\?\\D:\\')), folder('work', 'Work', root('w1', '\\\\?\\D:\\work')), folder('exporter', 'Exporter', root('e1', 'D:\\work\\exporter')),
    folder('share', 'Share', root('s1', '\\\\?\\UNC\\files\\team')), folder('rules', 'Rules', root('r1', '\\\\files\\team\\rules')),
  ] };
  const at = path => activeSourceOf({ path, unsaved: false }, long)?.at ?? null, place = (index_id, source_root_id, path) => ({ index_id, source_root_id, path });
  for (const [path, expected] of [
    ['d:\\notes.md', place('drive', 'd1', 'notes.md')], ['D:\\work\\a.rs', place('work', 'w1', 'a.rs')], ['\\\\?\\D:\\work\\a.rs', place('work', 'w1', 'a.rs')],
    ['D:\\work\\exporter\\a.rs', place('exporter', 'e1', 'a.rs')], ['D:\\work-old\\a.rs', place('drive', 'd1', 'work-old/a.rs')], ['D:\\work\\exporter-old\\a.rs', place('work', 'w1', 'exporter-old/a.rs')],
    ['\\\\FILES\\Team\\plan.md', place('share', 's1', 'plan.md')], ['\\\\files\\team\\rules\\dates.md', place('rules', 'r1', 'dates.md')], ['\\\\files\\team-old\\plan.md', null], ['E:\\notes.md', null],
  ]) assert.deepEqual(at(path), expected, path);
  // Two folders approved the same root, each with its own spelling.
  const twice = { ...long, folders: [...long.folders, folder('copy', 'Work copy', root('c1', 'D:\\Work')), folder('team', 'Team', root('t1', '\\\\files\\team'))] };
  for (const [path, names] of [['D:\\work\\a.rs', 'Work and Work copy'], ['\\\\files\\team\\plan.md', 'Share and Team']]) {
    assert.equal(activeSourceOf({ path, unsaved: false }, twice), null);
    assert.match(opening(source(path), twice).note, new RegExp(`${names} hold this file\\. Choose one`));
  }
});
test('a symbol is mapped in its folder, with the line and the unsaved changes', () => {
  assert.deepEqual(opening(source('D:\\work\\exporter\\src\\csv.rs', { unsaved: true })), {
    base: { kind: 'named', name: 'folder:Exporter' }, locations: {}, target: { kind: 'target', target: 'settlement_date' },
    note: 'settlement_date from csv.rs:87. This file has unsaved changes. The results cover the saved index, so lines can differ.',
  });
});
test('without a symbol the line is mapped, and an added source folder is named by its alias', () => {
  const none = { symbol: null };
  assert.deepEqual(opening(source('D:\\work\\exporter\\src\\csv.rs', none)).target, { kind: 'target', target: 'src/csv.rs:87' });
  assert.deepEqual(opening(source('D:\\shared\\rules\\dates.md', none)), {
    base: { kind: 'named', name: 'folder:Work' }, locations: {}, target: { kind: 'target', target: '@rules/dates.md:87' }, note: 'From dates.md:87.',
  });
});
test('a source folder without a name maps a symbol only', () => {
  const file = 'D:\\shared\\old\\dates.md';
  assert.deepEqual(opening(source(file, { symbol: null })), { tab: 'map', base: { kind: 'named', name: 'folder:Work' }, locations: {},
    note: 'dates.md:87 is in a source folder of Work that has no name. Select a symbol, then map the change.' });
  assert.deepEqual(opening(source(file)).target, { kind: 'target', target: 'settlement_date' });
});
test('a file outside the folders maps nothing, and a list with gaps does not say that it is outside', () => {
  const file = source('D:\\other\\notes.md');
  assert.deepEqual(opening(file), { tab: 'map', base: null, note: 'notes.md is not in an approved folder. Add its folder in Admin, then map the change.' });
  assert.deepEqual(opening(file, { ...LIST, complete: false }), { tab: 'map', base: null, note: 'AIRK could not read all of your folders, so it did not find the folder of notes.md. Choose it under Where to search.' });
  assert.deepEqual(openingFor(file, { kind: 'unreachable' }), { tab: 'map', base: null, note: 'AIRK could not read your folders, so it did not map notes.md:87. Try again.' });
});
test('two folders that hold the same root leave the choice to the user', () => {
  const twice = { ...LIST, folders: [...LIST.folders, folder('copy', 'Exporter copy', root('c1', 'd:\\WORK\\exporter'))] }, file = 'D:\\work\\exporter\\src\\csv.rs';
  assert.equal(activeSourceOf({ path: file, unsaved: false }, twice), null);
  assert.deepEqual(opening(source(file, { unsaved: true }), twice), { tab: 'map', base: null, locations: {}, target: { kind: 'target', target: 'settlement_date' },
    note: 'settlement_date from csv.rs:87. Exporter and Exporter copy hold this file. Choose one under Where to search. This file has unsaved changes. The results cover the saved index, so lines can differ.' });
  assert.deepEqual(opening(source(file, { symbol: null }), twice).target, { kind: 'target', target: 'src/csv.rs:87' });
  // The two folders spell the file in two ways, so no line can be the target of both.
  const spelled = { ...LIST, folders: [...LIST.folders, folder('rules', 'Rules', root('r1', 'D:\\shared\\rules'))] };
  assert.equal('target' in opening(source('D:\\shared\\rules\\dates.md', { symbol: null }), spelled), false);
});
