// SPDX-License-Identifier: Apache-2.0
// Feed the two page hosts Rust-emitted wire cases and capture the exercised states when requested.
import { readFile, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { isDeepStrictEqual } from 'node:util';

const { cases } = JSON.parse(await readFile(new URL('../../contracts-gen/search_expression.cases.json', import.meta.url), 'utf8'));
export function expressionCase(id) {
  const fixture = cases.find(item => item.id === id);
  if (!fixture) throw new Error('Missing Core search expression case ' + id);
  return fixture;
}

export const suggestionCases = ['parse-settle-batch', 'parse-settle-batch-definition', 'parse-settle-batch-reference'];
export const expressionFields = fields => ({ match: 'terms', kind: null, filters: {}, ...fields });

/** Only named Core cases answer. Incidental requests from partial typing get the host fixture's default refusal. */
export function expressionFixtures(...ids) {
  const selected = ids.map(expressionCase);
  return request => selected.find(({ request: expected }) =>
    request.op === expected.op && (request.op === 'parse' ? request.expr === expected.expr
      : isDeepStrictEqual(expressionFields(request.fields), expressionFields(expected.fields))))?.reply;
}

export const builderFooterVisible = `(() => {
  return ['copy', 'cancel', 'apply'].every(name => {
    const button = document.querySelector('.ev-dialog-builder[open] [data-focus="builder-' + name + '"]');
    if (!button) return false;
    const { left, top, right, bottom } = button.getBoundingClientRect();
    return left >= 0 && right <= innerWidth && top >= 0 && bottom <= innerHeight
      && button.contains(document.elementFromPoint((left + right) / 2, (top + bottom) / 2));
  });
})()`;

export async function checkBuilderAtTwiceZoom(browser, user, width, height) {
  // At 200 percent one CSS pixel takes two physical pixels in each direction.
  await browser.call('Emulation.setDeviceMetricsOverride', { width: width / 2, height: height / 2, deviceScaleFactor: 2, mobile: false });
  await user.see(builderFooterVisible);
  await browser.evaluate("document.querySelector('[data-focus=builder-kind]').focus()");
  await user.see(`(() => {
    const field = document.querySelector('[data-focus=builder-kind]');
    const form = field.form;
    const footer = form.nextElementSibling;
    const { left, right, top, bottom } = field.getBoundingClientRect();
    return field === document.activeElement && form.scrollTop > 0 && top >= form.getBoundingClientRect().top
      && bottom <= Math.min(form.getBoundingClientRect().bottom, footer.getBoundingClientRect().top)
      && field === document.elementFromPoint((left + right) / 2, (top + bottom) / 2);
  })()`);
  await user.see(builderFooterVisible);
  await browser.call('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false });
}

export async function captureExpression(browser, name) {
  const root = process.env.AIRK_FIND_CAPTURES;
  if (!root) return;
  if (!/^(browser|editor)-(typing|results|results-preview|correction|builder)(-dark|-light|-longest|-512)?$/.test(name)) throw new Error('Unknown Find capture name');
  await browser.evaluate('document.fonts.ready.then(() => true)');
  const { data } = await browser.call('Page.captureScreenshot', { format: 'png' });
  await writeFile(join(root, name + '.png'), Buffer.from(data, 'base64'), { flag: 'wx' });
}
