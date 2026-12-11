// SPDX-License-Identifier: Apache-2.0
import { once } from 'node:events';
import { createServer } from 'node:http';
import { fileURLToPath } from 'node:url';
import { build } from 'esbuild';

export async function startAdminReviewFixture(browser) {
  const root = fileURLToPath(new URL('../', import.meta.url));
  const style = await build({ absWorkingDir: root, entryPoints: ['src/browser.css'], bundle: true, write: false });
  const server = createServer((request, response) => {
    if (request.url === '/review.css') {
      return response.writeHead(200, { 'Content-Type': 'text/css' }).end(style.outputFiles[0].contents);
    }
    return response.writeHead(200, { 'Content-Type': 'text/html' }).end(
      '<!doctype html><html><head><meta charset="utf-8"><link rel="stylesheet" href="/review.css"></head>' +
      '<body class="airk-surface"><div id="app"></div></body></html>',
    );
  });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  const origin = 'http://127.0.0.1:' + server.address().port;
  const close = () => {
    const closed = once(server, 'close');
    server.close();
    server.closeAllConnections();
    return closed;
  };
  try {
    await browser.call('Page.navigate', { url: origin });
    await browser.observed("document.readyState === 'complete' && !!document.getElementById('app')");
    return { origin, close };
  } catch (error) {
    await close();
    throw error;
  }
}
