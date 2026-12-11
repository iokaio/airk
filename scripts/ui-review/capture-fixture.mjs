// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { realpath, writeFile } from 'node:fs/promises';
import { join } from 'node:path';

const sizes = [
  { label: 'panel', width: 1280, height: 800 },
  { label: 'browser', width: 1520, height: 1000 },
];
const modes = ['dark', 'light'];
const control = mode => 'input[type="radio"][name="airk-appearance"][value="' + mode + '"]';

/** Capture a settled production page from its disposable loopback fixture. */
export async function captureFixturePage(browser, { origin, directory, scene }) {
  const fixture = new URL(origin);
  assert.equal(fixture.protocol, 'http:');
  assert.equal(fixture.hostname, '127.0.0.1');
  assert.ok(fixture.port, 'Use the disposable fixture server origin');
  assert.equal(fixture.origin, origin);
  assert.match(scene, /^[a-z0-9]+(?:-[a-z0-9]+)*$/);
  const destination = await realpath(directory);
  const onFixture = 'location.origin === ' + JSON.stringify(origin);
  assert.ok(await browser.evaluate(onFixture), 'Capture only the supplied loopback fixture');
  await browser.observed(onFixture + ' && !!document.querySelector(".airk-appearance-toggle input:checked")');
  const initial = await browser.evaluate('document.querySelector(".airk-appearance-toggle input:checked").value');
  assert.ok(modes.includes(initial));

  const setMode = async mode => {
    const choice = 'document.querySelector(' + JSON.stringify(control(mode)) + ')';
    await browser.evaluate('(() => { const input = ' + choice + '; if (!input || input.matches(":disabled")) throw Error("Appearance control unavailable"); input.click(); })()');
    await browser.observed(onFixture + ' && ' + choice + '?.checked && !!document.querySelector("[data-airk-appearance=' + mode + ']")');
  };
  const paths = [];
  try {
    for (const { label, width, height } of sizes) {
      await browser.call('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false });
      for (const mode of modes) {
        await setMode(mode);
        await browser.evaluate('document.fonts.ready.then(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))))');
        const screenshot = await browser.call('Page.captureScreenshot', { format: 'png' });
        const path = join(destination, scene + '-' + mode + '-' + label + '.png');
        await writeFile(path, Buffer.from(screenshot.data, 'base64'), { flag: 'wx' });
        paths.push(path);
      }
    }
  } finally {
    await browser.call('Emulation.clearDeviceMetricsOverride');
    if (await browser.evaluate(onFixture)) await setMode(initial);
  }
  return paths;
}
