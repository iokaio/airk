// SPDX-License-Identifier: Apache-2.0
// The approved Payments Usage study, with independently recorded agent and folder counts.
import { folder, payments } from './shellFixture.mjs';

export const usagePath = '/admin/manage/usage';
const tools = ['project_overview', 'search', 'read_source', 'map_change', 'related_code', 'airk_help'];
export const usageFolders = () => {
  const state = payments();
  state.folders.push(folder(44, 'Work', 'D:\\work'), folder(45, 'Private retired name', 'D:\\old', { removed: 'retained' }));
  return state;
};

export function usageRead(rows, more = {}) {
  return { tools, first_day: '2026-11-22', last_day: '2026-12-21', incomplete: null, periods: [
    { days: 7, rows, folders_left_out: 0 }, { days: 30, rows, folders_left_out: 0 },
  ], ...more };
}

export function count(agent, tool, calls, failed = 0, folder = null, removed = false) {
  return { agent, tool, calls, failed, of: folder === null ? { kind: 'agent' } : { kind: 'folder', index_id: folder.id, removed } };
}

export function example(state = usageFolders()) {
  const [exporter, specs, importer, , retired] = state.folders;
  const stats = [
    ['codex', null, [12, 81, 64, 13, 22, 4], [0, 3, 1]],
    ['codex', exporter, [10, 60, 40, 12, 17, 0], [0, 2, 1]],
    ['codex', specs, [6, 39, 18, 3, 7, 0], [0, 2]],
    ['codex', importer, [4, 23, 6, 2, 5, 0], [0, 1]],
    ['claude_code', null, [8, 43, 35, 8, 12, 2], [0, 2]],
    ['claude_code', exporter, [6, 28, 25, 6, 8, 0], [0, 1]],
    ['claude_code', importer, [3, 20, 8, 4, 5, 0], [0, 1]],
    ['claude_code', specs, [2, 10, 2, 0, 0, 0], []],
    ['cursor', null, [3, 18, 12, 2, 5, 1], []],
    ['cursor', specs, [2, 14, 9, 1, 2, 0], []],
    ['cursor', exporter, [2, 8, 3, 1, 3, 0], []],
    ['unknown', null, [1, 5, 3, 0, 0, 1], [0, 1]],
    ['unknown', retired, [1, 5, 3, 0, 0, 0], [0, 1], true],
  ];
  return usageRead(stats.flatMap(([agent, folder, calls, failed, removed]) =>
    calls.flatMap((value, index) => value ? [count(agent, tools[index], value, failed[index], folder, removed)] : [])));
}
