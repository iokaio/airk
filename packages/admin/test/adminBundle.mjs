// SPDX-License-Identifier: Apache-2.0
// Build the browser UI from source in the file shape projectShellFixture serves.
import { createHash } from 'node:crypto';
import { readFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import { build } from 'esbuild';

const root = fileURLToPath(new URL('../', import.meta.url));
const digest = bytes => 'sha256-' + createHash('sha256').update(bytes).digest('base64');

/** `manual` replaces the generated Help manifest. A test of the page can so bring topics of its own. */
export async function adminBundle(manual) {
  const plugins = manual === undefined ? [] : [{ name: 'manual', setup: own => own.onLoad({ filter: /[\\/]help-manifest\.json$/ }, () => ({ contents: JSON.stringify(manual), loader: 'json' })) }];
  const [script, style] = await Promise.all([
    build({ absWorkingDir: root, entryPoints: ['src/main.tsx'], bundle: true, write: false, plugins,
      platform: 'browser', format: 'iife', target: 'es2022', jsx: 'automatic', jsxImportSource: 'preact' }),
    build({ absWorkingDir: root, entryPoints: ['src/browser.css'], bundle: true, write: false }),
  ]).then(outputs => outputs.map(output => output.outputFiles[0].contents));
  const html = (await readFile(new URL('../src/index.html', import.meta.url), 'utf8'))
    .replace('{{APP_CSS}}', '/admin/assets/test.css').replace('{{APP_CSS_SRI}}', digest(style))
    .replace('{{APP_JS}}', '/admin/assets/test.js').replace('{{APP_JS_SRI}}', digest(script));
  return {
    'index.html': { bytes: html },
    'test.js': { bytes: script, type: 'text/javascript' },
    'test.css': { bytes: style, type: 'text/css' },
  };
}
