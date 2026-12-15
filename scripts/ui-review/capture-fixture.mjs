// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { realpath, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { observeBrowserControls } from './browser-control-inventory.mjs';

const sizes = [
  { label: 'panel', width: 1280, height: 800 },
  { label: 'browser', width: 1520, height: 1000 },
];
const modes = ['dark', 'light'];
const switchSelector = 'button.airk-appearance-toggle[role="switch"]';

/** Capture a settled production page from its disposable loopback fixture. */
export async function captureFixturePage(browser, { origin, directory, scene, fullPage = false }) {
  const fixture = new URL(origin);
  assert.equal(fixture.protocol, 'http:');
  assert.equal(fixture.hostname, '127.0.0.1');
  assert.ok(fixture.port, 'Use the disposable fixture server origin');
  assert.equal(fixture.origin, origin);
  assert.match(scene, /^[a-z0-9]+(?:-[a-z0-9]+)*$/);
  const destination = await realpath(directory);
  const onFixture = 'location.origin === ' + JSON.stringify(origin);
  assert.ok(await browser.evaluate(onFixture), 'Capture only the supplied loopback fixture');
  const control = 'document.querySelector(' + JSON.stringify(switchSelector) + ')';
  const checked = control + '?.getAttribute("aria-checked")';
  await browser.observed(onFixture + ' && ["true", "false"].includes(' + checked + ')');
  const initial = await browser.evaluate(checked) === 'true' ? 'dark' : 'light';
  if (process.env.AIRK_UI_REVIEW_CONTROL_INVENTORY === '1') {
    const inventory = await observeBrowserControls(browser);
    await writeFile(join(destination, scene + '-controls.json'), JSON.stringify(inventory, null, 2) + '\n', { flag: 'wx' });
  }

  // Setting the capture palette is fixture setup, including on pages with a modal open.
  const setMode = async mode => {
    const setting = JSON.stringify(String(mode === 'dark'));
    await browser.evaluate('(() => { const button = ' + control + '; if (!button || button.matches(":disabled")) throw Error("Appearance control unavailable"); if (button.getAttribute("aria-checked") !== ' + setting + ') button.click(); })()');
    await browser.observed(onFixture + ' && ' + checked + ' === ' + setting + ' && document.body.dataset.airkAppearance === ' + JSON.stringify(mode));
  };
  const paths = [];
  const scroll = fullPage ? await browser.evaluate('({ x: window.scrollX, y: window.scrollY })') : undefined;
  try {
    for (const { label, width, height } of sizes) {
      await browser.call('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false });
      for (const mode of modes) {
        await setMode(mode);
        if (fullPage) await browser.evaluate('window.scrollTo(0, 0)');
        await browser.evaluate('document.fonts.ready.then(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))))');
        const content = fullPage ? (await browser.call('Page.getLayoutMetrics')).cssContentSize : undefined;
        const screenshot = await browser.call('Page.captureScreenshot', content
          ? { format: 'png', captureBeyondViewport: true, clip: { x: 0, y: 0, width, height: Math.max(height, Math.ceil(content.height)), scale: 1 } }
          : { format: 'png' });
        const path = join(destination, scene + '-' + mode + '-' + label + '.png');
        await writeFile(path, Buffer.from(screenshot.data, 'base64'), { flag: 'wx' });
        paths.push(path);
      }
    }
  } finally {
    await browser.call('Emulation.clearDeviceMetricsOverride');
    if (await browser.evaluate(onFixture)) {
      await setMode(initial);
      if (scroll) await browser.evaluate('window.scrollTo(' + scroll.x + ', ' + scroll.y + ')');
    }
  }
  return paths;
}

/**
 * Capture the whole page that a DOM test has brought to a state of the drawing. This does nothing unless
 * AIRK_WORKBENCH_CAPTURE_DIRECTORY names a checked directory, so an ordinary test run takes no images.
 */
export async function captureScene(browser, scene) {
  const directory = process.env.AIRK_WORKBENCH_CAPTURE_DIRECTORY;
  if (!directory) return [];
  return await captureFixturePage(browser, { origin: await browser.evaluate('location.origin'), directory, scene, fullPage: true });
}
