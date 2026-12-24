// SPDX-License-Identifier: Apache-2.0
// Render local, static design examples only. No server or installed AIRK.
import {createRequire} from 'node:module';
import {fileURLToPath} from 'node:url';
import {strict as assert} from 'node:assert';

const {chromium} = createRequire(import.meta.url)('playwright-core');
const scenes = {
  typing: ['find.html', 1170, 534],
  results: ['find.html', 1200, 790],
  correction: ['find.html', 1170, 514],
  console: ['terminal.html', 1090, 532],
  refusal: ['terminal.html', 1090, 174],
  builder: ['find.html', 1170, 820],
  vscode: ['editor.html', 1050, 1010],
};
const wanted = process.argv.slice(2);
const browser = await chromium.launch({headless: true, args: ['--disable-background-networking']});
try {
  for (const name of wanted.length ? wanted : Object.keys(scenes)) {
    assert(Object.hasOwn(scenes, name));
    const [file, width, height] = scenes[name];
    const page = await browser.newPage({viewport: {width, height}, offline: true, deviceScaleFactor: 1.4});
    const errors = [];
    page.on('pageerror', error => errors.push(error.message));
    page.on('requestfailed', request => errors.push(request.url()));
    await page.goto(new URL(file + '#' + name, import.meta.url).href);
    for (const frame of page.frames()) {
      await frame.evaluate(() => document.fonts.ready);
      const overflow = await frame.evaluate(() => [...document.querySelectorAll(
        'html, body, .ev, .ev-main, .ev-results, .ev-preview-body, .ev-code, dialog[open], pre, .terminal'
      )].filter(el => el.clientHeight && (el.scrollHeight > el.clientHeight + 1 || el.scrollWidth > el.clientWidth + 1))
        .map(el => [el.className || el.tagName, el.scrollWidth - el.clientWidth, el.scrollHeight - el.clientHeight]));
      if (overflow.length) errors.push(JSON.stringify(overflow));
    }
    const bytes = await page.screenshot({path: fileURLToPath(new URL(name + '.png', import.meta.url)), animations: 'disabled'});
    console.log(name, bytes.length, ...errors);
    if (errors.length || bytes.length > 300000) process.exitCode = 1;
    await page.close();
  }
} finally {
  await browser.close();
}
