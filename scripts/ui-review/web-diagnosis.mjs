// SPDX-License-Identifier: Apache-2.0
// Collect the actual loaded resources and rendered geometry before public path projection.
import { createHash } from 'node:crypto';
import { writeFile } from 'node:fs/promises';
import path from 'node:path';

export async function observeWorkbenchPage(browser, folder, name) {
  const dom = await browser.evaluate(`(() => {
    const box = node => {
      const rect = node.getBoundingClientRect(), style = getComputedStyle(node);
      return { tag: node.tagName, className: node.className, x: rect.x, y: rect.y, width: rect.width,
        height: rect.height, display: style.display, font: style.fontFamily,
        background: style.backgroundColor, gridColumns: style.gridTemplateColumns };
    };
    const visible = selector => [...document.querySelectorAll(selector)].filter(node => node.getClientRects().length);
    const timing = [...performance.getEntriesByType('navigation'), ...performance.getEntriesByType('resource')];
    return { route: location.pathname, viewport: [innerWidth, innerHeight], title: document.title,
      resources: [document.URL, ...[...document.querySelectorAll('link[rel=stylesheet],script[src]')].map(node => node.href || node.src)]
        .map(url => ({ url, status: timing.find(entry => entry.name === url)?.responseStatus, pathname: new URL(url).pathname })),
      stylesheets: [...document.styleSheets].map(sheet => ({ path: new URL(sheet.href).pathname, rules: sheet.cssRules.length })),
      boxes: visible('body,.wb-project-shell,.wb-project-shell > header,.wb-project-shell > main,.wb-project-coverage,.wb-compose,.wk-task,ul[aria-label="Search results"],.wk-agent,.wk-shell,.wk-rail,.wk-header,.wk-columns,.wk-composer').map(box),
      headings: visible('h1,h2,h3').map(node => node.innerText),
      navigation: visible('nav').map(node => ({label: node.getAttribute('aria-label'), links: [...node.querySelectorAll('a')].map(a => a.innerText)})),
      landmarks: visible('aside,main,header,footer,[role=tablist]').map(box),
      html: document.querySelector('.wk-shell,.wb-project-shell').outerHTML };
  })()`);
  const observed = [];
  for (const resource of dom.resources) {
    const response = await browser.evaluate(`fetch(${JSON.stringify(resource.url)}, { credentials: 'same-origin', cache: 'no-store' })
      .then(async reply => ({status: reply.status, type: reply.headers.get('content-type'), content: await reply.text()}))`);
    if (response.status !== 200) throw Error('Workbench resource unavailable: ' + resource.pathname);
    const bytes = Buffer.from(response.content, 'utf8');
    const file = resource.pathname === dom.route ? 'served.html' : path.basename(resource.pathname);
    await writeFile(path.join(folder, name + '-' + file), bytes);
    observed.push({ path: resource.pathname, loadedStatus: resource.status, servedStatus: response.status, type: response.type, bytes: bytes.length,
      sha256: createHash('sha256').update(bytes).digest('hex') });
  }
  await writeFile(path.join(folder, name + '-dom.html'), dom.html);
  delete dom.html;
  dom.resources = observed;
  await writeFile(path.join(folder, name + '-diagnosis.json'), JSON.stringify(dom, null, 2));
}
