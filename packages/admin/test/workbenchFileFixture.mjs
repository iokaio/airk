// SPDX-License-Identifier: Apache-2.0
// One file of the Exporter index as the service gives it: its listing, its facts and its lines.
import { indexes, project } from '../../ui/test/fixtures/workbenchSearch.mjs';
import { NAME_OF } from './workbenchFixture.mjs';

export const retryPath = 'src/retry.rs';
export const retryLines = ['// Retries for the exporter.', '', 'pub const RETRY_LIMIT: u32 = 3;', 'pub const RETRY_WAIT: u64 = 500;', '',
  'pub fn should_retry(attempt: u32) -> bool {', '    attempt < RETRY_LIMIT', '}'];
export const CARD = `document.querySelector('main section[aria-label="Indexed file"]')`;
export const CARD_SAYS = text => `(${CARD}?.innerText ?? '').replace(/\\s+/g, ' ').includes(${JSON.stringify(text)})`;
export const CARD_BUTTON = name => `[...(${CARD}?.querySelectorAll('button') ?? [])].find(node => ${NAME_OF}(node) === ${JSON.stringify(name)})`;
/** What the card shows for one line: the number beside it and its text. */
export const CARD_LINE = number => `(() => { const row = ${CARD}?.querySelectorAll('.wk-file-line')[${number - 1}]; return row && [row.children[0].innerText, row.children[1].innerText]; })()`;

/** Every line ends with a line break, and a read is cut at `max_bytes` while its citation keeps the lines that were asked for. */
export function indexedFile({ path = retryPath, lines = retryLines, info, listing, before, pages = false } = {}) {
  const asked = [], index = indexes[0];
  let hash = '4d'.repeat(32), { publication } = index;
  const reply = (body, data, pointer, failed = false) => {
    const member = { index_id: index.id, outcome: failed ? 'failed' : 'complete', is_error: failed, result: { content: [], structuredContent: {
      scope_observation: { selection: { owner: 'admin', scope_identity: 'ab'.repeat(32), catalog_revision: 7 }, members: [{ index_id: index.id }] }, ...data } } };
    const value = { schema: 'airk.combined-read/1',
      selection: { selection: { owner: 'admin', scope_identity: 'ab'.repeat(32), catalog_revision: 7 }, index_ids: body.selection.index_ids, project_ids: [project] },
      publication_vector: { authority: 'cd'.repeat(32), members: [failed ? { index_id: index.id, state: 'unobserved', publication: null } : { index_id: index.id, publication }] },
      members: [member], partial: failed, truncated: false,
      ranking: pointer !== undefined ? [{ index_id: index.id, result_pointer: '/members/0/result/structuredContent' + pointer, origin: { index_id: index.id, project_ids: [project],
        source_root_id: index.rootId, source_relative_path: path, publication_ref: { member: 0 } } }] : [] };
    return { status: 'tool_result', result: { isError: false, structuredContent: value, content: [{ type: 'text', text: JSON.stringify(value) }] } };
  };
  /** The index publishes again. Only its newest version can be read from then on. */
  const publish = (next = {}) => {
    const revision = '7c'.repeat(32), generation = publication.generation + 1;
    publication = { ...publication, generation, revision, token: ['airk-r1', publication.incarnation, generation, revision].join(':') };
    ({ lines = lines, hash = hash } = next);
  };
  return { asked, publish, answer: async (operation, body) => {
    const call = operation === 'search.call' ? body.method?.tools_call : undefined;
    if (!call || body.selection.index_ids.length !== 1 || body.selection.index_ids[0] !== index.id) return undefined;
    const named = call.arguments.origin_publication ?? call.arguments.revision;
    if (named !== undefined && named !== publication.token) return reply(body, { error: call.arguments.revision ? { code: 'read_failed',
      message: 'current revision expired; repeat the request against the current index', retryable: false } : { code: 'origin_publication_expired', retryable: true } }, undefined, true);
    const { start_line: first, end_line: last, max_bytes: budget } = call.arguments;
    if (call.tool === 'airk_list_files') {
      await listing;
      return reply(body, { paths: [path] }, '/paths/0');
    }
    if (call.tool === 'airk_file_info') {
      const other = await before?.('info');
      return reply(body, { path, publication, content_hash: hash, indexed_lines: lines.length,
        extraction_method: pages ? 'pdf' : 'utf8', source: { root: index.root, relative_path: path }, ...info, ...other }, '');
    }
    if (call.tool !== 'airk_read_file' || call.arguments.path !== path) return undefined;
    asked.push([first, last]);
    const refused = await before?.('lines', first, last, named);
    if (refused) return refused;
    if (pages && last > first) {
      return reply(body, { error: { code: 'invalid_arguments', field: 'range',
        message: 'range crosses document locations; request one page/block/slide at a time' } }, undefined, true);
    }
    const whole = new TextEncoder().encode(lines.slice(first - 1, last).map(line => line + '\n').join(''));
    const truncated = whole.length > budget;
    return reply(body, { read: { status: 'content', requested_path: path, resolved_path: path, publication }, truncated,
      hits: [{ text: new TextDecoder().decode(whole.slice(0, budget)), truncated,
        citation: { path, start_line: first, end_line: last, content_hash: hash } }] }, '/hits/0');
  } };
}
