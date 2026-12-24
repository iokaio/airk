// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import test from 'node:test';
import { person } from './person.mjs';

test('a failed look reports browser paths without their query or fragment', async () => {
  const base = 'http://127.0.0.1:8031';
  const address = path => base + path + '?l=fixture-proof#fixture-fragment';
  const browser = {
    observation: { page_events: [{ reason: address('/admin/report') }] },
    async evaluate(expression) {
      if (expression.includes('performance.getEntriesByType')) {
        return [address('/admin/enter'), 'complete', 'signed in', '302 ' + address('/admin/resource')].join('\n');
      }
      if (expression.includes("document.querySelector('main')")) return '';
      return { error: address('/admin/evaluation') };
    },
  };
  await assert.rejects(person(browser).see(JSON.stringify(address('/admin/condition')), { patience: 0 }), error => {
    assert.equal(error.message.includes('fixture-proof'), false, 'A launch proof escaped the diagnostic');
    assert.equal(error.message.includes('fixture-fragment'), false, 'An address fragment escaped the diagnostic');
    for (const path of ['enter', 'resource', 'evaluation', 'condition', 'report']) {
      assert.ok(error.message.includes(base + '/admin/' + path), 'Missing diagnostic path: ' + path);
    }
    return true;
  });
});
