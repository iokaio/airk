// SPDX-License-Identifier: Apache-2.0
// The words of the extension: its manifest, its README and the text written in
// its sources. The names that folders and groups replaced must not come back.
import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import { createRequire } from 'node:module';
import { join } from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { report } from '../../../ui/test/oldNames.mjs';

const require = createRequire(import.meta.url), root = fileURLToPath(new URL('../../', import.meta.url));
/** Names of 1.9 screens that this extension no longer has. */
const RETIRED = /\b(?:AIRK (?:Explorer|Management|Services)|[Cc]onversations?|[Rr]ecordings?|[Rr]ecipes?|[Ss]aved search(?:es)?|[Cc]ase reviews?|[Cc]oding turns?|Records)\b/;

test('no command, setting or walkthrough text uses a retired name', () => {
  const manifest = JSON.parse(readFileSync(join(root, 'package.json'), 'utf8')), shown = [];
  const visit = (value, path) => {
    if (typeof value === 'string') {
      if (/(^|\.)(title|description|markdownDescription|label|name|shortTitle|enumDescriptions\.\d+|contents|altText)$/i.test(path)) shown.push([path, value]);
    } else if (value && typeof value === 'object') for (const [key, child] of Object.entries(value)) visit(child, path ? path + '.' + key : key);
  };
  visit(manifest.contributes, '');
  assert.ok(shown.length > 20);
  assert.deepEqual(report(shown), []);
  assert.deepEqual(shown.filter(([, text]) => RETIRED.test(text)), []);
});

test('no text written in the extension uses a retired name', () => {
  const ts = require('typescript'), shown = [];
  const files = directory => readdirSync(directory, { withFileTypes: true }).flatMap(entry =>
    entry.isDirectory() ? ['test', 'generated'].includes(entry.name) ? [] : files(join(directory, entry.name))
      : /\.tsx?$/.test(entry.name) && !entry.name.endsWith('.d.ts') ? [join(directory, entry.name)] : []);
  for (const path of files(join(root, 'src'))) {
    const source = ts.createSourceFile(path, readFileSync(path, 'utf8'), ts.ScriptTarget.Latest, true);
    const visit = node => {
      if (ts.isStringLiteralLike(node) || ts.isJsxText(node) || ts.isTemplateHead(node) || ts.isTemplateMiddle(node) || ts.isTemplateTail(node)) {
        shown.push([path.slice(root.length), node.text.replace(/\s+/g, ' ')]);
      }
      ts.forEachChild(node, visit);
    };
    visit(source);
  }
  assert.ok(shown.length > 500);
  assert.deepEqual(report(shown), []);
  assert.deepEqual(shown.filter(([, text]) => text.includes(' ') && RETIRED.test(text)), []);
});
