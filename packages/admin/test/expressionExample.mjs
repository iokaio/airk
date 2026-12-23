// SPDX-License-Identifier: Apache-2.0
// The fictional source excerpts in query language mock 2. The native search request
// remains visible to the test, while this fixture supplies a small fixed result set.
import { checksOfResults, cite, context, status } from './evidenceFixture.mjs';

const examples = [
  ['src/payouts.rs', 48, 'let receipt = settle_batch(batch, ledger)?;', 'submit_payouts'],
  ['src/retry.rs', 73, 'settle_batch(pending, ledger)', 'retry_pending'],
  ['src/close.rs', 119, 'let result = settle_batch(ready, ledger);', 'close_day'],
];
const results = examples.map(([path, line, text, name]) => {
  const citation = cite('exporter', path, { Lines: { start: line, end: line } });
  return { at: citation.at, path, revision: citation.revision, content_hash: citation.content_hash, category: 'code',
    hit: 'reference', text, citation, definition: { name, start_line: line - 3, end_line: line + 3 } };
});

export function expressionExample(operation, body) {
  if (operation !== 'evidence.read') return undefined;
  const { op, input } = body.operation;
  const response = output => {
    const state = status(['exporter'], { scope: body.base.name });
    state.members[0].name = 'Payments';
    return { status: 'evidence_read', reply: { status: state, result: { op, output }, context: context(['exporter'], body) } };
  };
  if (op === 'search' && input.query === 'settle_batch') return response({
    results, verification: checksOfResults(results), total: { kind: 'exact', count: results.length },
    filtered: { hid_every_match: false, hidden: ['tests'] },
  });
  if (op !== 'read') return undefined;
  const row = results.find(row => row.path === input.path);
  if (!row) return undefined;
  const { start } = row.citation.location.Lines, lines = { start: start - 2, end: start + 2 };
  return response({ kind: 'code', at: row.at, path: row.path, language: 'rust', lines, total_lines: start + 20, truncated: false,
    text: ['pub fn ' + row.definition.name + '(batch: Batch) -> Result<Receipt> {', '    validate(&batch)?;', '    ' + row.text, '    Ok(receipt)', '}'].join('\n'),
    verification: 'matched', citation: { ...row.citation, location: { Lines: lines } } });
}
