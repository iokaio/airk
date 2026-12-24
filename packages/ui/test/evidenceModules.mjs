// SPDX-License-Identifier: Apache-2.0
// Loads modules of src/evidence for a test, without a browser.
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';

const { build } = createRequire(new URL('../../admin/package.json', import.meta.url))('esbuild');
const resolveDir = fileURLToPath(new URL('../src/evidence/', import.meta.url));

export async function evidenceModules(...names) {
  const bundled = await build({ stdin: { contents: names.map(name => `export * as ${name} from './${name}';`).join('\n'), resolveDir },
    bundle: true, write: false, format: 'esm', platform: 'node' });
  return import('data:text/javascript;base64,' + Buffer.from(bundled.outputFiles[0].contents).toString('base64'));
}
