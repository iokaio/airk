// SPDX-License-Identifier: Apache-2.0
// The read-only preview: code lines, worksheet cells, document text and slides,
// each with its original position.
import { icon } from './icons';
import { additionalRootLabel, citationKey, columnLetters, fileName, mappedText, parseCell, parseRange, positionText, previewInput, writtenCitationText, writtenPath, type Source } from './locator';
import { checkOf, checksOf, relatedSources, sourceIcon, type SourceLink } from './rows';
import type { Preview } from './state';
import { button, notice, type Child, type Context } from './view';
import type { ContentStaleness, DocumentExcerpt, DocumentReply, ReadOutput, SourceCheckState } from './wire';
import { CHECKS, checkText, folderName, gapText, listOf, shortRevision, UNAVAILABLE } from './words';

function codeLines<N>({ h }: Context<N>, output: Extract<ReadOutput, { kind: 'code' }>, source: Source): N {
  const cited = source.location && 'Lines' in source.location ? source.location.Lines : null;
  const lines = output.text.replace(/\r?\n$/, '').split(/\r?\n/);
  return h('div', { class: 'ev-code', tabindex: 0, role: 'region', 'aria-label': `Indexed text of ${output.at.path}` },
    h('table', null, h('tbody', null, ...lines.map((text, index) => {
      const number = output.lines.start + index, marked = cited !== null && number >= cited.start && number <= cited.end;
      return h('tr', { class: marked ? 'ev-cited' : '' }, h('th', { scope: 'row' }, marked ? h('span', { class: 'ev-sr' }, 'Cited line ') : null, number), h('td', null, h('code', null, text || ' ')));
    }))));
}

type Bounds = { left: number; right: number; top: number; bottom: number };
function gridBounds(excerpts: readonly DocumentExcerpt[], requested: string | null | undefined): Bounds | null {
  const range = requested ? parseRange(requested) : null;
  const cells = excerpts.flatMap(excerpt => excerpt.cell ? parseCell(excerpt.cell) ?? [] : []);
  if (range) return { left: range.from.column, right: range.to.column, top: range.from.row, bottom: range.to.row };
  if (cells.length === 0) return null;
  return { left: Math.min(...cells.map(cell => cell.column)), right: Math.max(...cells.map(cell => cell.column)),
    top: Math.min(...cells.map(cell => cell.row)), bottom: Math.max(...cells.map(cell => cell.row)) };
}
const span = (from: number, to: number, most: number): number[] => Array.from({ length: Math.min(to - from + 1, most) }, (_, index) => from + index);

function worksheet<N>(context: Context<N>, excerpts: readonly DocumentExcerpt[], replies: readonly DocumentReply[], source: Source): Child<N> {
  const { h, s } = context, bounds = gridBounds(excerpts, previewInput(source, null, s.scopes.list)?.range);
  if (bounds === null) return excerpts.map(excerpt => paragraph(context, excerpt, true));
  const byCell = new Map(excerpts.flatMap(excerpt => excerpt.cell ? [[excerpt.cell.toUpperCase(), excerpt] as const] : []));
  const missing = new Set(replies.flatMap(reply => (reply.unavailable ?? []).flatMap(item => item.cell ? [item.cell.toUpperCase()] : [])));
  const cited = source.cells ? parseRange(source.cells) : null, citedRow = source.location && 'WorksheetRow' in source.location ? source.location.WorksheetRow.row : null;
  const marked = (column: number, row: number) => cited
    ? column >= cited.from.column && column <= cited.to.column && row >= cited.from.row && row <= cited.to.row : row === citedRow;
  const columns = span(bounds.left, bounds.right, 24), rows = span(bounds.top, bounds.bottom, 200);
  const lead = excerpts.filter(excerpt => { const cell = excerpt.cell ? parseCell(excerpt.cell) : null; return cell && cited && marked(cell.column, cell.row); }).slice(0, 4);
  const cut = columns.length < bounds.right - bounds.left + 1 || rows.length < bounds.bottom - bounds.top + 1;
  return [
    ...lead.map(excerpt => h('p', { class: 'ev-cell-lead' }, h('span', { class: 'ev-mono ev-accent' }, excerpt.cell!),
      excerpt.header ? h('span', { class: 'ev-muted' }, `${excerpt.header.text}:`) : null, h('span', null, excerpt.text))),
    h('div', { class: 'ev-sheet', tabindex: 0, role: 'region', 'aria-label': `Cells around ${positionText(source.location, source.cells)}` }, h('table', null,
      h('thead', null, h('tr', null, h('td', null, h('span', { class: 'ev-sr' }, 'Row')), ...columns.map(column => h('th', { scope: 'col', class: rows.some(row => marked(column, row)) ? 'ev-accent' : '' }, columnLetters(column))))),
      h('tbody', null, ...rows.map(row => h('tr', null, h('th', { scope: 'row', class: columns.some(column => marked(column, row)) ? 'ev-accent' : '' }, row),
        ...columns.map(column => {
          const name = `${columnLetters(column)}${row}`, excerpt = byCell.get(name);
          return h('td', { class: marked(column, row) ? 'ev-cited' : '' }, marked(column, row) ? h('span', { class: 'ev-sr' }, 'Cited. ') : null,
            excerpt ? excerpt.text : missing.has(name) ? h('em', { class: 'ev-muted' }, 'not readable') : '',
            excerpt?.hidden ? h('em', { class: 'ev-muted' }, ' (hidden cell)') : null,
            excerpt?.formula ? h('span', { class: 'ev-formula' }, `Formula ${excerpt.formula.text}${excerpt.formula.cached ? ' · saved value' : ' · no saved value'}`) : null);
        })))))),
    cut ? h('p', { class: 'ev-muted' }, 'This preview shows the first cells of the range. Open the original for the rest.') : null,
  ];
}

const sameExcerpt = (excerpt: DocumentExcerpt, source: Source): boolean => source.location !== null && JSON.stringify(excerpt.location) === JSON.stringify(source.location);
function paragraph<N>({ h }: Context<N>, excerpt: DocumentExcerpt, marked: boolean): N {
  const position = positionText(excerpt.location, excerpt.cell);
  return h('div', { class: 'ev-paragraph' },
    excerpt.heading_path?.length ? h('p', { class: 'ev-heading-path' }, excerpt.heading_path.join(' / ')) : null,
    h('div', { class: marked ? 'ev-excerpt ev-cited' : 'ev-excerpt' }, ...excerpt.text.split(/\r?\n/).map(line => h('p', null, line))),
    h('p', { class: 'ev-muted' }, position.charAt(0).toUpperCase() + position.slice(1), excerpt.hidden ? ' · hidden in the original' : ''));
}
function slide<N>({ h }: Context<N>, excerpt: DocumentExcerpt): N {
  const [title = '', ...body] = excerpt.text.split(/\r?\n/).filter(line => line.trim() !== '');
  return h('div', { class: 'ev-slide' }, h('h3', null, title), ...body.map(line => h('p', null, line)),
    h('p', { class: 'ev-muted' }, `Slide ${'Slide' in excerpt.location ? excerpt.location.Slide.number : ''}${excerpt.hidden ? ' · hidden in the original' : ''}`));
}

function documentBody<N>(context: Context<N>, replies: readonly DocumentReply[], source: Source): Child<N>[] {
  const { h } = context, excerpts = replies.flatMap(reply => reply.locations), last = replies[replies.length - 1]!;
  const sheets = excerpts.length > 0 && excerpts.every(excerpt => 'WorksheetRow' in excerpt.location);
  const candidates = replies.flatMap(reply => reply.candidates ?? []);
  const lost = [...new Set(replies.flatMap(reply => (reply.unavailable ?? []).flatMap(item => item.content)))].map(kind => UNAVAILABLE[kind] ?? 'some content');
  const outcome = { found: null, nothing_found: 'Nothing is indexed at this position.', ambiguous: 'More than one table fits. Search for one of these ranges.', incomplete: 'The indexed text ends before this position.' }[last.outcome];
  return [
    outcome ? notice(context, outcome) : null,
    candidates.length ? h('ul', { class: 'ev-list-plain' }, ...candidates.map(item => h('li', null, h('span', { class: 'ev-mono' }, `${item.sheet}!${item.range}`), ` · ${item.header}`))) : null,
    ...(sheets ? [worksheet(context, excerpts, replies, source)]
      : excerpts.map(excerpt => 'Slide' in excerpt.location ? slide(context, excerpt) : paragraph(context, excerpt, sameExcerpt(excerpt, source)))),
    lost.length ? h('p', { class: 'ev-muted' }, `Not readable here: ${listOf(lost)}.`) : null,
    replies.some(reply => reply.hidden_cells_omitted) ? h('p', { class: 'ev-muted' }, 'Hidden cells are left out.') : null,
    last.indexed_detail_limited ? h('p', { class: 'ev-muted' }, 'The index holds only part of the detail of this file.') : null,
  ];
}

const isCode = (output: ReadOutput): output is Extract<ReadOutput, { kind: 'code' }> => output.kind === 'code';
/** Where the shown text ends, when that is not the end of what was asked for. */
function cutText(output: ReadOutput): string | null {
  if (isCode(output)) return output.truncated ? `The preview ends at line ${output.lines.end.toLocaleString('en-US')} of ${output.total_lines.toLocaleString('en-US')}. Open the original for the rest.` : null;
  if (!output.truncated && !output.limit_reached) return null;
  const limit = output.limit_reached === 'time' ? ', because the time limit was reached' : output.limit_reached === 'size' ? ', because the size limit was reached' : '';
  return `This excerpt is not complete${limit}. Open the original for the rest.`;
}
/** The state of the original, from the read of this very file. An earlier check of a list row does not count here. */
function sourceState(preview: Preview): { pill: string; warn: boolean; check: SourceCheckState | null; staleness: ContentStaleness | null } {
  const [first] = preview.pages, check = first && isCode(first) ? first.verification : null;
  const staleness = first?.staleness ?? null;
  if (preview.problem?.action === 'locate' || check === 'missing') return { pill: 'Unavailable', warn: true, check, staleness };
  if (preview.problem?.action === 'refresh' || check === 'mismatch' || check === 'changed_during_check') return { pill: 'Stale', warn: true, check, staleness };
  if (staleness === 'file_in_use' || check === 'file_in_use') return { pill: 'May be out of date', warn: true, check, staleness: staleness ?? 'file_in_use' };
  return { pill: 'Read only', warn: false, check, staleness };
}
/** What "Copy location" did, where a person sees it. When the clipboard refused, the location is there to select. */
function copiedLine<N>({ h, c }: Context<N>, { copied, source }: Preview): Child<N> {
  if (copied === null) return null;
  return copied ? h('p', { class: 'ev-copied ev-good' }, icon(h, 'check'), 'Copied the location to the clipboard')
    : h('p', { class: 'ev-original ev-warn' }, 'The location could not be copied. Select it and copy it yourself: ', h('code', null, c.locationText(source)));
}
export function previewView<N>(context: Context<N>, preview: Preview): N {
  const { h, c, s } = context, pane = s.panes[s.tab], { source, pages, problem } = preview;
  const status = preview.status ?? pane.status, folder = status ? folderName(status, source.at.index_id) : '', state = sourceState(preview);
  const row = s.tab === 'overview' || preview.row === null ? undefined : s.panes[s.tab].rows[preview.row];
  const parts = source.at.path.split('/'), rootLabel = additionalRootLabel(source.at, s.scopes.list), position = source.location && !('Lines' in source.location) ? positionText(source.location, source.cells).split('!') : [];
  const documents = pages.flatMap(page => isCode(page) ? [] : [page]), last = pages[pages.length - 1], cut = last && preview.continuation === null ? cutText(last) : null;
  const mapped = mappedText(source.location), marked = documents.some(page => page.locations.some(excerpt => sameExcerpt(excerpt, source)));
  const links: SourceLink[] = row && s.tab !== 'overview' ? relatedSources(row, s.panes[s.tab].rows) : [], seen = new Set([source, ...links.map(link => link.source)].map(citationKey));
  const checks = s.tab === 'overview' ? s.panes.overview.reply?.verification : checksOf(s.panes[s.tab].rows);
  for (const other of preview.others) if (!seen.has(citationKey(other))) links.push({ source: other, label: 'compare', check: checkOf(checks, other.at) });
  // A document that is stored by lines is cited as code is. The row knows from the service which of them it is.
  const look = row && (row.icon === 'document' || row.icon === 'sheet') && sourceIcon(source) === 'code' ? row.icon : sourceIcon(source);
  // The list already shows this text. It helps to find the place, but the source behind it is gone or changed.
  const reference = problem && state.warn && pages.length === 0 && row ? row.text : null;
  const again = !problem ? null : problem.action === 'retry' ? button(context, 'Try again', c.retryPreview, { focus: 'preview-retry' })
    : problem.action === 'reload' ? button(context, 'Load current results', c.reload, { icon: 'refresh', focus: 'preview-retry' })
      : problem.action === 'where' ? button(context, 'Choose locations', () => c.openWhere(), { focus: 'preview-retry' })
        : problem.action === 'refresh' ? button(context, 'Refresh index', c.requestRefresh, { kind: 'primary', icon: 'refresh', focus: 'preview-retry' })
          : problem.action === 'locate' ? h('div', { class: 'ev-actions' }, button(context, 'Copy location', () => { void c.copyLocation(source); }, { kind: 'primary', icon: 'copy', focus: 'copy-location' }),
            button(context, 'Refresh index', c.requestRefresh, { icon: 'refresh', focus: 'preview-retry' }), copiedLine(context, preview)) : null;
  return h('section', { class: 'ev-preview', 'aria-labelledby': 'ev-preview-title', 'aria-busy': String(preview.phase === 'loading') },
    h('header', { class: 'ev-preview-head' },
      h('button', { type: 'button', class: 'ev-button ev-link ev-back', onClick: c.backToList, 'data-focus': 'back' }, icon(h, 'back'), h('span', null, s.tab === 'overview' ? 'Back to overview' : 'Back to results')),
      h('div', { class: 'ev-preview-title' }, icon(h, look, 20), h('h2', { id: 'ev-preview-title', tabindex: -1, 'aria-label': writtenPath(source, s.scopes.list) }, fileName(source.at.path)), h('span', { class: `ev-pill${state.warn ? ' ev-pill-warn' : ''}` }, state.pill),
        s.tab === 'overview' ? button(context, null, c.closePreview, { icon: 'close', label: 'Close the preview', kind: 'bare', focus: 'close-preview' }) : null),
      h('p', { class: 'ev-crumbs' }, [folder, rootLabel, ...parts.slice(0, -1), ...position].filter(Boolean).join(' / '), h('span', { class: 'ev-dot' }, '·'), h('span', { title: source.revision }, `Revision ${shortRevision(source.revision)}`))),
    h('div', { class: 'ev-preview-body', tabindex: -1 },
      state.staleness === 'file_in_use'
        ? notice(context, 'This file is in use by another program. This is the earlier indexed text and may be out of date.', button(context, 'Refresh index', c.requestRefresh, { kind: 'link', focus: 'preview-refresh' }))
        : state.check !== null && state.check !== 'matched' ? notice(context, `${CHECKS[state.check] ?? 'Source not checked'}. This is the indexed text.`, button(context, 'Refresh index', c.requestRefresh, { kind: 'link', focus: 'preview-refresh' })) : null,
      preview.phase === 'loading' && pages.length === 0 ? h('p', { class: 'ev-muted', role: 'status' }, 'Loading the preview…') : null,
      mapped && pages.length > 0 && !marked ? notice(context, `${mapped} The preview shows the file from its start.`) : null,
      ...pages.flatMap(page => isCode(page) ? [codeLines(context, page, source)] : []),
      ...(documents.length ? documentBody(context, documents, source) : []),
      cut ? h('p', { class: 'ev-warn' }, cut) : null,
      ...(preview.status?.coverage_gaps ?? []).map(gap => h('p', { class: 'ev-warn' }, gapText(gap, preview.status!, s.scopes.list))),
      problem ? h('div', { class: 'ev-inline-problem', role: 'alert' }, h('strong', null, problem.title), h('p', null, problem.text), again) : null,
      reference ? h('div', { class: 'ev-paragraph' }, h('p', { class: 'ev-muted' }, 'This earlier text is for reference only. Check the source again before you cite it.'), h('div', { class: 'ev-excerpt' }, h('p', null, reference))) : null,
      preview.continuation !== null ? button(context, preview.phase === 'loading' ? 'Loading more…' : 'Show more of this file', c.morePreview, { icon: 'plus', kind: 'link', focus: 'preview-more', disabled: preview.phase !== 'ready' }) : null,
      row ? h('p', { class: 'ev-reason' }, row.reason) : null,
      links.length ? h('ul', { class: 'ev-links' }, ...links.map(({ source: other, label, check }, index) => h('li', null, button(context,
        `${label === 'referenced' ? 'Referenced by' : 'Compare with'} ${writtenCitationText(other, s.scopes.list)}`, () => c.openSource(other, [source]), { icon: sourceIcon(other), kind: 'link', focus: `link:${index}` }),
      check === 'matched' ? null : h('span', { class: check === null ? 'ev-muted' : 'ev-warn' }, checkText(check))))) : null),
    problem?.action === 'locate' ? null : h('footer', { class: 'ev-preview-foot' },
      preview.original ? h('p', { class: 'ev-original' }, preview.original) : null,
      copiedLine(context, preview),
      button(context, 'Copy location', () => { void c.copyLocation(source); }, { icon: 'copy', kind: 'link', focus: 'copy-location' }),
      button(context, 'Open original', () => { void c.openOriginal(source); }, { icon: 'open', focus: 'open-original' })));
}
