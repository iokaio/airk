// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { readFile, readdir } from 'node:fs/promises';
import path from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import ts from 'typescript';
import { build } from 'esbuild';

const root = fileURLToPath(new URL('../../../', import.meta.url));
const names = [
  ['claude', 'Claude Code'], ['copilot', 'GitHub Copilot'], ['grok', 'Grok'],
  ['agy', 'Google Antigravity'], ['codex', 'Codex'], ['gemini', 'Gemini CLI'],
  ['cursor', 'Cursor'], ['roo', 'Roo Code'], ['junie', 'JetBrains Junie'],
];
const agentTokens = new Set([
  ...names.flat(), 'claude-code', 'claude_code', 'antigravity', 'vscode', 'Copilot', 'Gemini',
]);
const install = ['claude', 'copilot', 'grok', 'agy', 'codex', 'gemini'];
const connect = [['claude', 'claude'], ['copilot', 'vscode'], ['codex', 'codex']];
const hooks = [['claude', 'claude-code'], ['copilot', 'copilot'], ['codex', 'codex']];
const signIn = ['claude', 'codex'];
const portableLaunch = ['claude', 'copilot', 'codex'];
const windowsLaunch = ['claude', 'copilot', 'grok', 'agy', 'codex'];
const other = ['cursor', 'roo', 'junie'];

test('the generated inventory, connection, recording and sign-in menus have the reviewed agent capabilities', async () => {
  const bundled = await build({
    entryPoints: [path.join(root, 'packages/contracts-gen/i3.agent-catalog.ts')],
    bundle: true, write: false, platform: 'node', format: 'esm',
  });
  const { AGENT_CATALOG } = await import('data:text/javascript;base64,' + Buffer.from(bundled.outputFiles[0].text).toString('base64'));
  assert.deepEqual(Object.keys(AGENT_CATALOG).sort(), ['linux', 'macos', 'windows']);
  const ids = (rows, capability) => rows.filter(row => row[capability]).map(row => row.id);
  const pairs = (rows, capability) => rows.filter(row => row[capability]).map(row => [row.id, row[capability]]);
  for (const [platform, rows] of Object.entries(AGENT_CATALOG)) {
    assert.deepEqual(rows.map(row => [row.id, row.display_name]), names, platform);
    assert.deepEqual(ids(rows, 'detect_installed'), install, platform);
    assert.deepEqual(pairs(rows, 'connect_client'), connect, platform);
    assert.deepEqual(pairs(rows, 'hook_client'), hooks, platform);
    assert.deepEqual(ids(rows, 'manage_skills'), install, platform);
    assert.deepEqual(ids(rows, 'manage_permissions'), install, platform);
    assert.deepEqual(ids(rows, 'sign_in_check'), signIn, platform);
    assert.deepEqual(ids(rows, 'launch_workbench'), platform === 'windows' ? windowsLaunch : portableLaunch, platform);
    assert.deepEqual(pairs(rows, 'sign_in_command'), [
      ['claude', 'claude auth login'], ['copilot', 'copilot login'], ['grok', 'grok login'],
      ['agy', 'agy acp --login'], ['codex', 'codex login'],
    ], platform);
    assert.deepEqual(rows.filter(row => !row.detect_installed && !row.launch_workbench).map(row => row.id), other, platform);
    const cannotStart = 'Workbench cannot start this agent.';
    assert.deepEqual(rows.filter(row => row.workbench_unavailable_reason)
      .map(row => [row.id, row.workbench_unavailable_reason]), [
      ...(platform === 'windows' ? [] : [['grok', cannotStart], ['agy', cannotStart]]),
      ['gemini', 'Workbench does not support starting Gemini CLI. Use Google Antigravity (agy).'],
      ['cursor', cannotStart],
      ['roo', cannotStart],
      ['junie', cannotStart],
    ], platform);
  }
});

// Existing launch/recognition boundaries are tracked separately from the UI migration.
// Keep the allowance specific to a file, syntax and ordered roster. Remove entries
// as their callers switch to the generated catalog.
const retained = [
  // Inline Rust fixtures live beside these implementations.
  'crates/airk-https/src/admin_plane/local.rs array: claude, copilot, grok, agy, codex, gemini',
  'crates/airkctl/src/agents/manage.rs array: claude, codex, copilot',
  'crates/airkctl/src/workbench/acp.rs array: claude, copilot, grok, agy, codex',
  'crates/airkctl/src/workbench/acp.rs array: grok, agy',
  'crates/airkctl/src/workbench/auth.rs array: copilot, grok, agy',
  'crates/airkctl/src/workbench/claude.rs array: claude, codex, grok, antigravity, gemini',
  // CLI parsing and the existing UI and recognizer lists.
  'crates/airkctl/src/cli.rs array: claude, codex, copilot',
  'crates/airkctl/src/cli/workbench/chat/live.rs match: claude, codex, copilot, grok, agy, gemini',
  'crates/airkctl/src/workbench/agent_feedback.rs match: claude, codex, copilot, grok',
  'crates/airkctl/src/workbench/agent_feedback.rs match: codex, grok, copilot, agy',
  'packages/admin/src/AgentProfiles.tsx array: claude, codex, copilot, grok, agy, gemini',
  'packages/admin/src/agents.tsx array: claude, codex, copilot',
  'packages/admin/src/agents.tsx array: claude, codex, vscode',
  'packages/admin/src/agents.tsx array: claude, codex, vscode',
  'packages/admin/src/agents.tsx map: claude, copilot, grok, agy, codex, vscode, gemini',
  'packages/admin/src/agents.tsx options: claude, codex, vscode',
  'packages/admin/src/recordSettings.tsx map: claude_code, codex, copilot, grok, antigravity',
  'packages/admin/src/usage.tsx map: claude_code, codex, cursor, gemini',
  'packages/ui/src/workbench/roleSurface.ts map: claude, codex, copilot, grok',
  'packages/vscode/src/airkctl/agents/management.ts array: claude, codex, copilot, grok, agy, gemini',
  'packages/vscode/src/airkctl/agents/managementHost.ts map: claude, codex, vscode, copilot',
  'packages/vscode/src/airkctl/agents/recognizer.ts array: codex, claude, copilot, gemini, antigravity, cursor, roo, junie',
  'packages/vscode/src/airkctl/features/windowAgents.ts array: claude, codex, vscode',
  'packages/vscode/src/airkctl/features/windowAgents.ts array: claude, codex, vscode',
  'packages/vscode/src/airkctl/features/windowAgents.ts map: claude, codex, copilot',
  'packages/vscode/src/explorerContracts.ts array: claude, codex, vscode',
  'packages/vscode/src/management/impact/impact.ts map: claude_code, codex, copilot, grok',
  'packages/vscode/src/management/native.ts map: claude_code, codex, copilot, grok, antigravity',
  'packages/vscode/src/model.ts array: vscode, claude, codex, cursor, gemini, antigravity, roo, junie',
  'packages/vscode/src/serviceExtension.ts array: claude, codex, copilot',
  'packages/vscode/src/serviceExtension.ts array: claude, codex, vscode',
  'packages/vscode/src/serviceExtension.ts map: claude, codex, copilot, gemini, cursor, roo',
  'packages/vscode/src/serviceHttp.ts array: codex, claude_code, vscode',
];

function literal(node) {
  return node && (ts.isStringLiteralLike(node) || ts.isIdentifier(node)) ? node.text : undefined;
}

function arrayAgent(node) {
  if (ts.isStringLiteralLike(node)) return node.text;
  if (ts.isArrayLiteralExpression(node) && node.elements.length) return arrayAgent(node.elements[0]);
  if (!ts.isObjectLiteralExpression(node)) return undefined;
  const property = node.properties.find(entry => ts.isPropertyAssignment(entry)
    && ['id', 'agent', 'client', 'adapter_id'].includes(literal(entry.name)));
  if (!property) return undefined;
  const initializer = ts.isAsExpression(property.initializer) ? property.initializer.expression : property.initializer;
  return ts.isStringLiteralLike(initializer) ? initializer.text : undefined;
}

function agentLists(file, source) {
  const results = [];
  function record(kind, candidates) {
    const agents = candidates.filter(value => agentTokens.has(value));
    if (new Set(agents).size > 1) results.push(kind + ': ' + agents.join(', '));
  }
  if (file.endsWith('.rs')) {
    // Rust array literals following [, &[ or vec![ with two or more string elements.
    for (const list of source.matchAll(/\[\s*"[^"\r\n]+"(?:\s*,\s*"[^"\r\n]+")+\s*,?\s*\]/g)) {
      record('array', [...list[0].matchAll(/"([^"]+)"/g)].map(match => match[1]));
    }
    for (const arms of source.matchAll(/(?:^[ \t]*"[^"\r\n]+"\s*=>\s*"[^"\r\n]+"[ \t]*,?[ \t]*(?:\r?\n|$)){2,}/gm)) {
      record('match', [...arms[0].matchAll(/"([^"]+)"\s*=>/g)].map(match => match[1]));
    }
    return results;
  }
  const parsed = ts.createSourceFile(file, source, ts.ScriptTarget.Latest, true);
  function visit(node) {
    if (ts.isArrayLiteralExpression(node)) record('array', node.elements.map(arrayAgent));
    if (ts.isObjectLiteralExpression(node)) {
      record('map', node.properties.filter(entry => ts.isPropertyAssignment(entry)
        && ts.isStringLiteralLike(entry.initializer) && agentTokens.has(entry.initializer.text))
        .map(entry => literal(entry.name)));
    }
    if (ts.isJsxElement(node) && node.openingElement.tagName.getText(parsed) === 'select') {
      const options = node.children.filter(child => ts.isJsxElement(child)
        && child.openingElement.tagName.getText(parsed) === 'option');
      record('options', options.map(option => literal(option.openingElement.attributes.properties
        .find(attr => ts.isJsxAttribute(attr) && attr.name.getText(parsed) === 'value')?.initializer)));
    }
    ts.forEachChild(node, visit);
  }
  visit(parsed);
  return results;
}

async function* sources(directory) {
  for (const entry of await readdir(path.join(root, directory), { withFileTypes: true })) {
    if (['generated', 'tests', 'test', 'fixtures', 'tests.rs'].includes(entry.name)) continue;
    const file = directory + '/' + entry.name;
    if (entry.isDirectory()) yield* sources(file);
    else if (entry.isFile() && /\.(?:[cm]?[jt]sx?|rs)$/.test(file)
      && !/[._](?:test|tests|fixture|cases|generated|schema)\.[^.]+$/.test(file)
      && file !== 'crates/airk-core/src/workbench_owner/agent_catalog.rs') yield file;
  }
}

async function findRosters() {
  const actual = [];
  const tokens = [...agentTokens];
  const roots = ['packages', 'crates'];
  for (const group of roots) {
    for (const entry of await readdir(path.join(root, group), { withFileTypes: true })) {
      if (!entry.isDirectory()) continue;
      const directory = group + '/' + entry.name + '/src';
      try {
        for await (const file of sources(directory)) {
          const source = await readFile(path.join(root, file), 'utf8');
          if (!tokens.some(token => source.includes(token))) continue;
          for (const list of agentLists(file, source)) actual.push(file + ' ' + list);
        }
      } catch (error) {
        if (error.code !== 'ENOENT' || error.path !== path.join(root, directory)) throw error;
      }
    }
  }
  return actual.sort();
}

function unreviewedLists(actual, allowed = retained) {
  const allowances = allowed.slice();
  return actual.filter(list => {
    const index = allowances.indexOf(list);
    if (index < 0) return true;
    allowances.splice(index, 1);
    return false;
  });
}

test('production source adds no hand-written agent lists outside the catalog owners', async () => {
  assert.deepEqual(unreviewedLists(await findRosters()), [],
    'derive agent lists from the native catalog or its generated values');
});

test('the source guard detects a new roster, including in a partially migrated file', () => {
  const path = 'packages/admin/src/AgentProfiles.tsx';
  for (const [file, injection] of [
    [path, "export const newAgents = ['claude', 'gemini']"],
    ['packages/example/src/Agents.tsx', '<select><option value="claude">Claude Code</option><option value="codex">Codex</option></select>'],
    ['packages/example/src/menu.ts', "const items = [{id: 'copilot'}, {id: 'agy'}]"],
    ['packages/example/src/labels.ts', "const names = { claude: 'Claude Code', codex: 'Codex' }"],
    ['crates/example/src/menu.rs', 'const CLIENTS: &[&str] = &["claude", "codex"];'],
    ['crates/example/src/names.rs', 'match id {\n  "claude" => "Claude Code",\n  "codex" => "Codex",\n  _ => id,\n}'],
  ]) {
    const lists = agentLists(file, injection).map(list => file + ' ' + list);
    assert.equal(lists.length, 1, file);
    assert.deepEqual(unreviewedLists(lists), lists, file);
    assert.deepEqual(unreviewedLists([...lists, ...lists], lists), lists,
      'an existing roster allowance does not admit a duplicate');
  }
});
