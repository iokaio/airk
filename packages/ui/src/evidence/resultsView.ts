// SPDX-License-Identifier: Apache-2.0
// Find and Map change: the rows, the notices about unsearched folders,
// and paging. Counts are the service's own.
import { PAGE_SIZES, type PageSize } from './host';
import { icon } from './icons';
import { fileName, isRoot, positionText, writtenCitationText, writtenPath } from './locator';
import type { EvidenceRow } from './rows';
import { baseParts, baseScope, wholeFolders } from './selection';
import { strayed, type ListPane } from './state';
import { arrowKeys, button, message, notice, problemMessage, select, type Child, type Context } from './view';
import type { ReadStatus } from './wire';
import { CATEGORIES, checkText, emptyText, exclusions, filterChips, folderName, gapText, HITS, isCut, lineOutOfRangeEmpty, listingText, listOf, MAP_FOCUS, MATCHES, missingText, plural, ROLES, totalText, wholeWordTipApplies } from './words';

function rowView<N>(context: Context<N>, row: EvidenceRow, pane: ListPane): N {
  const { h, c, s } = context, { source } = row, open = pane.preview?.row === row.key, search = row.role === null;
  const shownPath = source ? writtenPath(source, s.scopes.list) : null;
  const position = source === null ? null : !search || source.location === null ? writtenCitationText(source, s.scopes.list)
    : 'Lines' in source.location ? `${source.location.Lines.start === source.location.Lines.end ? 'Line' : 'Lines'} ${positionText(source.location)}` : positionText(source.location, source.cells);
  const what = source ? writtenCitationText(source, s.scopes.list) : row.label;
  const body = [
    h('span', { class: 'ev-row-head' }, icon(h, row.icon), h('span', { class: `ev-role ev-tone-${row.tone}` }, row.label), position ? h('span', { class: 'ev-mono ev-locator' }, position) : null),
    search && source && shownPath && shownPath !== fileName(source.at.path) ? h('span', { class: 'ev-mono ev-path' }, shownPath) : null,
    h('span', { class: row.quoted ? 'ev-row-text ev-quoted' : 'ev-row-text' }, row.text),
    h('span', { class: 'ev-row-foot' }, h('span', null, row.folder), row.category ? h('span', { class: 'ev-sr' }, `, ${CATEGORIES[row.category]}`) : null, h('span', { class: 'ev-dot' }, '·'), h('span', null, row.reason),
      source && checkText(row.check, row.staleness ?? null) ? h('span', { class: 'ev-warn' }, ` · ${checkText(row.check, row.staleness ?? null)}`) : null,
      row.others.length ? h('span', null, ` · ${plural(row.others.length, 'more place')}`) : null),
    // The other ends have checks of their own. One that is not verified is named, so the row never looks better than its evidence.
    ...row.others.map((other, index) => { const check = checkText(row.otherChecks[index] ?? null, row.otherStaleness?.[index] ?? null); return check && h('span', { class: 'ev-row-foot ev-warn' }, `${writtenCitationText(other, s.scopes.list)}: ${check}`); }),
  ];
  return h('li', { key: row.key, class: `ev-row${open ? ' ev-row-current' : ''}` },
    source ? h('button', { type: 'button', class: 'ev-row-open', 'aria-current': open ? 'true' : undefined, 'data-focus': `row:${row.key}`, onClick: () => c.openRow(row) }, ...body)
      : h('div', { class: 'ev-row-open ev-row-static' }, ...body),
    source ? h('label', { class: 'ev-row-check' }, h('input', { type: 'checkbox', checked: pane.checked.includes(row.key),
      'data-focus': `check:${row.key}`, onChange: () => c.toggle(row) }), h('span', { class: 'ev-sr' }, `Include ${what} in the citations`)) : null);
}

/** Group headings follow the service's order. A category that returns later gets a second heading, never a new place. */
function rowList<N>(context: Context<N>, pane: ListPane): Child<N>[] {
  const { h, s } = context, grouped = s.tab === 'find' ? s.find.order === 'category' : s.map.order === 'category';
  const groups: { label: string | null; rows: EvidenceRow[] }[] = [];
  for (const row of pane.rows) {
    const label = grouped ? (row.category ? CATEGORIES[row.category] : row.role ? ROLES[row.role] : null) : null, last = groups[groups.length - 1];
    if (last && last.label === label) last.rows.push(row); else groups.push({ label, rows: [row] });
  }
  const list = (rows: readonly EvidenceRow[], label: string) => h('ul', { class: 'ev-rows', 'aria-label': label }, ...rows.map(row => rowView(context, row, pane)));
  return groups.flatMap(group => [group.label ? h('h3', { class: 'ev-group' }, group.label) : null, list(group.rows, group.label ?? 'Results')]);
}

export function chipRow<N>(context: Context<N>): Child<N> {
  const { h, c, s } = context, expression = s.tab === 'find' && s.findMode === 'expression', operation = s.panes.find.sent?.operation;
  if (expression && operation?.op !== 'search') return null;
  const fields = expression && operation?.op === 'search' ? operation.input : s.find;
  const chips = filterChips(expression && operation?.op === 'search' ? operation.input.filters : s.filters);
  const extra = s.tab === 'find' ? [expression || fields.match !== 'terms' ? MATCHES[fields.match] : null,
    fields.kind ? 'Only ' + HITS[fields.kind].toLowerCase() : expression ? 'Everything' : null]
    : [s.map.focus ? 'Only ' + MAP_FOCUS[s.map.focus].toLowerCase() : null];
  if (chips.length === 0 && extra.every(item => item === null)) return null;
  const fixed = (label: string) => h('span', { class: 'ev-chip ev-chip-fixed' }, label);
  return h('div', { class: 'ev-chips', 'aria-label': expression ? 'Search settings' : undefined },
    ...chips.map(chip => expression ? fixed(chip.label) : h('button', { type: 'button', key: `${chip.field}:${chip.value}`, class: 'ev-chip', 'aria-label': `Remove the filter ${chip.label}`,
      'data-focus': `chip:${chip.field}:${chip.value}`, 'data-fallback': 'filter', onClick: () => c.removeChip(chip) }, h('span', null, chip.label), icon(h, 'close', 12))),
    ...extra.map(label => label ? fixed(label) : null),
    expression ? null : button(context, 'Clear filters', c.clearFilters, { kind: 'link', fallback: 'filter', focus: 'clear-filters' }));
}

/** What was searched, from the reply's own selection: "1 repository and 1 folder searched". */
export function searchedText(status: ReadStatus): string {
  const { include } = status.selection, repositories = include.filter(arm => arm.mode === 'repository').length;
  const whole = include.every(arm => arm.mode === 'subtree' && isRoot(arm.at));
  if (whole) return `${plural(status.members.length, 'folder')} searched`;
  return `${listOf([repositories ? plural(repositories, 'repository', 'repositories') : '', include.length - repositories ? plural(include.length - repositories, 'folder') : ''].filter(Boolean))} searched`;
}
export function coverageNotice<N>(context: Context<N>, status: ReadStatus): Child<N> {
  const gaps = (status.coverage_gaps ?? []).filter(gap => gap.reason === 'member_unavailable'), [first] = gaps;
  if (!first) return null;
  return notice(context, gapText(first, status, context.s.scopes.list),
    gaps.some(gap => gap.cause === 'not_indexed') ? button(context, 'Index status', () => context.c.navigate('folders'), { kind: 'link' }) : null,
    gaps.length > 1 ? button(context, `${plural(gaps.length - 1, 'more gap')}`, context.c.openDetails, { kind: 'link', focus: 'gaps' }) : null);
}

function asksLocation(pane: ListPane, status: ReadStatus): boolean {
  const unsettled = pane.missing.filter(gap => gap.evidence === 'unique_definition'), several = unsettled.some(gap => gap.gap === 'ambiguous');
  return (strayed(pane.origin, pane.targets) || unsettled.length > 0) && (status.members.length > 1 || !several);
}

function emptyView<N>(context: Context<N>, pane: ListPane, status: ReadStatus): N {
  const { c, h, s } = context, { include } = status.selection;
  if (pane.hidEveryMatch) return message(context, 'filter', 'No matches with these filters', 'Matches exist outside them.',
    s.tab === 'find' && s.findMode === 'expression' ? null : button(context, 'Clear filters', c.clearFilters, { kind: 'primary', fallback: 'filter' }));
  // A map request cannot name a folder. So the user chooses one when several places hold the target, when the only one
  // is not in the folder where the user started, and when a limit ended the lookup before it could tell.
  const unsettled = pane.missing.filter(gap => gap.evidence === 'unique_definition'), stray = strayed(pane.origin, pane.targets), several = unsettled.some(gap => gap.gap === 'ambiguous');
  if (s.tab === 'map' && asksLocation(pane, status)) {
    const { asked } = s.map, { origin } = pane, members = status.members.length > 1 ? status.members : [], from = members.filter(member => member.index_id === origin);
    const home = origin === null ? '' : s.scopes.list?.folders.find(folder => folder.id === origin)?.name ?? 'another folder', named = home ? ` The overview named the one in ${home}.` : '';
    const [title, text] = stray ? ['Which location do you mean?', `The overview named ${asked} in ${home}, but AIRK found it in ${listOf([...new Set(pane.targets.map(target => folderName(status, target.at.index_id)))])}. That answer is not shown here.`]
      : several ? ['Which location do you mean?', `More than one place holds ${asked}.${named}`] : ['The lookup is incomplete', `A limit ended the lookup of ${asked}, so AIRK cannot tell which place it names.${named}`];
    return message(context, 'folder', title!, `${text}${members.length ? ' A folder that you choose here also becomes the place to search.' : ' Search fewer locations.'}`,
      ...[...from, ...members.filter(member => member.index_id !== origin)].slice(0, 12).map((member, index) => button(context, member.name, () => c.mapIn(member.index_id), { icon: 'folder', kind: index === 0 && from.length ? 'primary' : 'plain', focus: `map-in:${member.index_id}` })),
      button(context, 'Edit locations', () => c.openWhere(), { kind: 'link', focus: 'edit-locations' }));
  }
  const lineLimit = s.tab === 'map' ? lineOutOfRangeEmpty(pane.missing) : null;
  if (lineLimit) return message(context, 'warning', lineLimit.title, lineLimit.text);
  const wholeWords = wholeWordTipApplies(s.tab, s.findMode, pane.sent?.operation);
  const { title, text } = emptyText(s.tab === 'find' ? 'match' : 'evidence', pane.total, { cut: isCut(status), searched: status.members.length > 0, wholeWords });
  const places = include.slice(0, 6).map(arm => `${folderName(status, arm.at.index_id)}${isRoot(arm.at) ? '' : `: ${arm.at.path}`}`);
  return message(context, 'search', title,
    status.members.length === 0 ? 'No folder of this selection answered.' : h('span', null, `Searched ${listOf(places)}${include.length > 6 ? ` and ${plural(include.length - 6, 'more location')}` : ''}. `, text),
    button(context, 'Edit locations', () => c.openWhere(), { focus: 'edit-locations' }));
}

export function resultsView<N>(context: Context<N>): N {
  const { h, c, s } = context, tab = s.tab as 'find' | 'map', pane = s.panes[tab], { status } = pane;
  const expression = tab === 'find' && s.findMode === 'expression', search = pane.sent?.operation;
  const asked = expression ? search?.op === 'search' ? search.input.query : null : s[tab].asked;
  const wrap = (...children: Child<N>[]) => h('section', { class: 'ev-results', 'data-scroll': 'results', 'aria-label': 'Results', 'aria-busy': String(pane.phase === 'loading' || pane.phase === 'more'),
    onKeyDown: arrowKeys('.ev-row-open'), onScroll: (event: Event) => c.setScroll((event.currentTarget as HTMLElement).scrollTop) }, ...children);
  if (pane.phase === 'loading' && pane.rows.length === 0) {
    const folders = s.scopes.list && s.base ? plural(foldersOf(context), 'folder') : 'the index';
    return wrap(chipRow(context), message(context, 'clock', `Searching ${folders}…`, tab === 'find' ? 'Ranking the matches and checking their sources.' : 'Following definitions, uses, tests and requirements.', button(context, tab === 'find' ? 'Cancel search' : 'Cancel', c.cancel, { focus: 'cancel' })));
  }
  if (pane.problem && pane.rows.length === 0) return wrap(chipRow(context), problemMessage(context, pane.problem));
  if (status === null || asked === null) {
    return wrap(tab === 'find' ? message(context, 'search', 'Find evidence', 'Search code, configuration and Office documents together. Press Enter to search.')
      : message(context, 'branch', 'Map a change', 'Name a symbol, a file and line, or a requirement ID. AIRK lists the edit site, the requirement, the tests and possible consumers.'));
  }
  // An opening can carry a page size of its own. It is shown as it is.
  const perPage: number = tab === 'map' ? s.preferences.per_page_map : s.find.limit ?? s.preferences.per_page_find;
  const { group } = baseScope(s.base, s.scopes.list), excluded = exclusions(status, pane.sent?.locations, s.scopes.list);
  const shownLineLimit = tab === 'map' && pane.rows.length === 0 && !pane.hidEveryMatch && !asksLocation(pane, status)
    && lineOutOfRangeEmpty(pane.missing) !== null;
  const open = tab === 'map' ? [...new Set(pane.missing.filter(item => !shownLineLimit || item.evidence !== 'line_out_of_range').map(item => missingText(item, status)))] : [];
  return wrap(chipRow(context), coverageNotice(context, status),
    ...(pane.rows.length ? rowList(context, pane) : [emptyView(context, pane, status)]),
    pane.problem ? h('div', { class: 'ev-notice', role: 'alert' }, icon(h, 'warning'), h('div', { class: 'ev-notice-text' }, `${pane.problem.title}. ${pane.problem.text}`),
      pane.problem.action === 'reload' ? button(context, 'Load current results', c.reload, { kind: 'link', icon: 'refresh', focus: 'reload' })
        : pane.problem.action === 'retry' && pane.continuation !== null ? button(context, 'Try again', c.more, { kind: 'link' }) : null) : null,
    pane.rows.length ? h('div', { class: 'ev-paging' },
      pane.continuation !== null ? button(context, pane.phase === 'more' ? 'Loading more…' : 'More results', c.more, { kind: 'link', icon: 'plus', focus: 'more', disabled: pane.phase !== 'ready' })
        : h('span', { class: 'ev-muted' }, listingText({ rows: pane.rows.length, total: pane.total, more: false, cut: isCut(status), stale: pane.problem?.kind === 'changed' })),
      select(context, 'Per page', String(perPage), [...new Set([...PAGE_SIZES, perPage])].sort((a, b) => a - b).map(size => [String(size), String(size)] as const),
        value => c.setPageSize(Number(value) as PageSize), { focus: 'per-page' })) : null,
    status.members.length === 0 ? null : h('p', { class: 'ev-muted ev-totals' }, pane.total ? totalText(pane.total, tab === 'find' ? 'match' : 'result', tab === 'find' ? 'matches' : 'results') : '', h('span', { class: 'ev-dot' }, '·'), searchedText(status)),
    ...open.map(text => h('p', { class: 'ev-open-question' }, icon(h, 'warning', 16), h('span', null, text))),
    pane.rows.some(row => row.role === 'test') ? h('p', { class: 'ev-open-question' }, icon(h, 'warning', 16), h('span', null, 'No tests ran.')) : null,
    ...excluded.slice(0, 8).map(({ folder, path }) => h('p', { class: 'ev-excluded' }, icon(h, 'folder', 16), h('span', null, `Excluded ${path || folder}`))),
    excluded.length > 8 ? h('p', { class: 'ev-muted' }, plural(excluded.length - 8, 'more exclusion')) : null,
    group && s.scopes.list && baseParts(s.base)?.kind === 'group' && !wholeFolders(group, s.scopes.list) ? button(context, 'Edit group', () => c.navigate('groups'), { kind: 'link', icon: 'group' }) : null);
}
const foldersOf = <N>({ s }: Context<N>): number => {
  const { folder, group } = baseScope(s.base, s.scopes.list);
  return folder ? 1 : new Set(group?.rules.filter(rule => rule.mode !== 'exclude').map(rule => rule.at.index_id) ?? []).size || 1;
};
