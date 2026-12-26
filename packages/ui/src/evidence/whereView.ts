// SPDX-License-Identifier: Apache-2.0
// "Where to search": one folder or group, then repositories and subfolders in it.
import type { ScopeList } from './host';
import { icon, type IconName } from './icons';
import { fileName, isRoot } from './locator';
import { atKey, baseParts, canApply, choiceSummary, folderBase, groupBase, rowState, whereWords, type ChoiceMode } from './selection';
import type { Branch, WhereDialog } from './state';
import { arrowKeys, button, notice, type Child, type Context } from './view';
import type { LocationRow } from './wire';
import { gapText, isCut, plural } from './words';

const MODES: Record<ChoiceMode, string> = { repository: 'This repository', subtree: 'Include subtree', exclude: 'Exclude subtree' };
const modeText = (mode: ChoiceMode, kind: LocationRow['kind']): string => mode === 'subtree' && kind === 'repository' ? 'Entire subtree' : MODES[mode];
const NESTED = 24;

function baseSelect<N>(context: Context<N>, where: WhereDialog, list: ScopeList): N {
  const { h, c } = context, parts = baseParts(where.draft.base), current = parts ? `${parts.kind}:${parts.name}` : '';
  const option = (kind: 'folder' | 'group', name: string) => h('option', { value: `${kind}:${name}`, selected: current === `${kind}:${name}` }, `${name} · ${kind === 'folder' ? 'Indexed folder' : 'Saved group'}`);
  return h('label', { class: 'ev-field' }, h('span', { class: 'ev-sr' }, 'Start from'), h('select', { value: current, 'data-focus': 'where-base', onChange: (event: Event) => {
    const value = (event.currentTarget as HTMLSelectElement).value, name = value.slice(value.indexOf(':') + 1);
    if (value) c.whereBase(value.startsWith('group:') ? groupBase(name) : folderBase(name));
  } }, current === '' ? h('option', { value: '' }, 'Choose a folder or group') : null,
  h('optgroup', { label: 'Indexed folders' }, ...list.folders.map(folder => option('folder', folder.name))),
  list.groups.length ? h('optgroup', { label: 'Saved groups' }, ...list.groups.map(group => option('group', group.name))) : null));
}

const nameOf = (where: WhereDialog, row: LocationRow): string => where.members[row.at.index_id]?.name ?? 'A folder';
type Drawn = { row: LocationRow; depth: number; name: string };
/** The rows on screen, parents before children. Only branches that the user opened are drawn. */
export function drawnRows(where: WhereDialog): Drawn[] {
  const top = where.branches['']?.rows ?? [], starts = top.filter(row => row.level === 0), drawn: Drawn[] = [];
  const name = (row: LocationRow, parent: LocationRow | null) => isRoot(row.at) ? nameOf(where, row) + (row.path.startsWith('@') ? ` · ${row.path.slice(1)}` : '')
    : parent && !isRoot(parent.at) && row.at.path.startsWith(`${parent.at.path}/`) ? row.at.path.slice(parent.at.path.length + 1) : row.at.path;
  const below = (row: LocationRow, depth: number, children: readonly LocationRow[]) => {
    for (const child of children) {
      drawn.push({ row: child, depth, name: name(child, row) });
      const key = atKey(child.at);
      if (where.expanded.includes(key)) below(child, depth + 1, where.branches[key]?.rows ?? []);
    }
  };
  // One whole folder needs no row of its own: "Entire selection" says the same.
  const single = starts.length === 1 && isRoot(starts[0]!.at) && baseParts(where.draft.base)?.kind === 'folder';
  let start: LocationRow | null = null;
  for (const row of top) {
    if (row.level === 0) { start = row; if (!single) drawn.push({ row, depth: 0, name: name(row, null) }); continue; }
    if (start === null) continue;
    below(start, single ? 0 : 1, [row]);
  }
  return drawn;
}

function placeRow<N>(context: Context<N>, where: WhereDialog, { row, depth, name }: Drawn, repositories: readonly LocationRow[], tree: boolean): N {
  const { h, c } = context, key = atKey(row.at), state = rowState(where.draft, row, repositories.map(item => item.at)), open = where.expanded.includes(key);
  const included: ChoiceMode = row.kind === 'repository' ? 'repository' : 'subtree', nested = row.kind === 'repository' && repositories.some(other => other !== row && atKey(other.at) !== key && other.at.index_id === row.at.index_id && other.at.source_root_id === row.at.source_root_id && (isRoot(other.at) || row.at.path.startsWith(`${other.at.path}/`)));
  const branch = where.branches[key], covered = state.check === 'on' && state.inherited, modes: ChoiceMode[] = row.kind === 'repository' ? ['repository', 'subtree', 'exclude'] : ['subtree', 'exclude'];
  const hint = state.own === null && state.check === 'excluded' ? 'Excluded above' : covered && !where.draft.entire ? 'Included above' : nested ? 'Nested repository' : row.coverage === 'repository_uncertain' ? 'Repository unclear' : '';
  const check = where.draft.entire && state.own === null && state.check === 'on' ? 'off' : state.check;
  return h('li', { key, class: `ev-place ev-place-${state.own ?? 'none'}`, style: `--ev-depth:${Math.min(depth, 12) * NESTED}px` },
    tree && row.children && row.level !== 0 ? h('button', { type: 'button', class: 'ev-button ev-bare ev-expand', 'aria-expanded': String(open), 'aria-label': `${open ? 'Close' : 'Open'} ${name}`, onClick: () => c.expand(row) }, icon(h, 'chevron', 16)) : h('span', { class: 'ev-expand' }),
    h('label', { class: 'ev-place-name' },
      h('input', { type: 'checkbox', class: check === 'excluded' ? 'ev-excluded-box' : '', checked: check === 'on', indeterminate: check === 'mixed' || check === 'excluded', disabled: state.own === null && state.inherited && (!where.draft.entire || state.check === 'excluded'),
        'data-place': '', 'data-focus': `place:${key}`, 'aria-describedby': hint ? `ev-hint-${key}` : undefined, onChange: () => c.choosePlace(row, state.own === null ? included : null) }),
      icon(h, (row.kind === 'repository' ? 'branch' : 'folder') as IconName), h('span', { title: row.path }, name)),
    hint ? h('span', { class: 'ev-muted ev-hint', id: `ev-hint-${key}` }, hint) : null,
    h('select', { class: `ev-mode${state.own === null ? ' ev-mode-none' : ''}`, 'aria-label': `How to use ${name}`, value: state.own ?? '', onBlur: c.leavePlace, onChange: (event: Event) => { const value = (event.currentTarget as HTMLSelectElement).value; c.choosePlace(row, value === '' ? null : value as ChoiceMode, true); } },
      h('option', { value: '', selected: state.own === null }, state.own === null ? '…' : 'Not selected'), ...modes.map(mode => h('option', { value: mode, selected: state.own === mode }, state.own === 'exclude' && mode === 'exclude' ? 'Excluded' : modeText(mode, row.kind)))),
    branch && open && branch.phase !== 'ready' ? branchState(context, key, branch) : null,
    branch && open && branch.phase === 'ready' && branch.continuation !== null ? button(context, 'More locations', () => c.loadBranch(key), { kind: 'link', icon: 'plus', focus: `more:${key}` }) : null);
}
function branchState<N>(context: Context<N>, key: string, branch: Branch): Child<N> {
  const { h, c } = context;
  if (branch.phase === 'loading') return h('span', { class: 'ev-muted', role: 'status' }, 'Loading locations…');
  if (branch.phase !== 'failed') return null;
  return h('span', { class: 'ev-inline-problem', role: 'alert' }, h('span', null, `${branch.problem?.title ?? 'The locations could not be loaded'}. ${branch.problem?.text ?? ''}`), button(context, 'Try again', () => c.loadBranch(key), { kind: 'link', focus: `retry:${key}` }));
}
/** `12 of 340 locations loaded`: the service's own total, and what it did not examine. */
function loadedText(branch: Branch): string {
  const { rows, total, status } = branch, cut = status !== null && isCut(status), loaded = rows.length.toLocaleString('en-US');
  if (total === null || total.kind === 'unknown') return `${plural(rows.length, 'location')} loaded. The total is unknown.`;
  if (total.kind === 'at_least') return `${loaded} loaded of at least ${plural(total.count, 'location')}.`;
  return total.count === rows.length ? cut ? `${plural(rows.length, 'location')} loaded. Not everything was examined.` : `All ${plural(rows.length, 'location')} loaded.` : `${loaded} of ${plural(total.count, 'location')} loaded.`;
}

function tree<N>(context: Context<N>, where: WhereDialog): Child<N>[] {
  const { h, c, s } = context, repositories = [...new Map(Object.values(where.branches).flatMap(branch => branch.rows).filter(row => row.kind === 'repository').map(row => [atKey(row.at), row])).values()];
  const wanted = where.filter.trim().toLowerCase(), key = where.view === 'repositories' ? 'repositories' : wanted ? 'names' : '', branch = where.branches[key];
  const flat = key !== '', source = flat ? (branch?.rows ?? []).filter(row => !isRoot(row.at) || row.kind === 'repository').filter(row => row.path.toLowerCase().includes(wanted)).map((row): Drawn => ({ row, depth: 0,
    name: isRoot(row.at) ? nameOf(where, row) : Object.keys(where.members).length > 1 ? `${nameOf(where, row)}: ${row.path}` : row.path })) : drawnRows(where);
  const rows = source.slice(0, where.shown), next = source[where.shown], ready = branch?.phase === 'ready', whole = ready && branch.continuation === null && branch.total?.kind === 'exact' && branch.status !== null && !isCut(branch.status);
  const nothing = wanted ? `No loaded location name contains "${where.filter.trim()}".${whole ? '' : ' Not every location is loaded, so one may still exist.'}`
    : where.view === 'repositories' ? whole ? 'No repository was detected here. Use All folders.' : 'No repository is listed so far. Use All folders.' : whole ? 'Nothing is indexed here yet.' : 'No location is listed so far.';
  const gaps = [...new Set((ready ? branch.status?.coverage_gaps ?? [] : []).map(gap => gapText(gap, branch!.status!, s.scopes.list)))];
  return [
    branch ? branchState(context, key, branch) : null,
    rows.length ? h('ul', { class: 'ev-places', 'aria-label': where.view === 'repositories' ? 'Repositories' : 'Locations', onKeyDown: arrowKeys('[data-place]') }, ...rows.map(row => placeRow(context, where, row, repositories, !flat)))
      : ready ? h('p', { class: 'ev-muted' }, nothing) : null,
    next ? button(context, `Show more of the ${source.length.toLocaleString('en-US')} loaded locations`, c.morePlaces, { kind: 'link', icon: 'plus', focus: 'more-places', fallback: `place:${atKey(next.row.at)}` }) : null,
    ready && branch.continuation !== null ? button(context, 'More locations', () => c.loadBranch(key), { kind: 'link', icon: 'plus', focus: `more:${key}` }) : null,
    ready ? h('p', { class: 'ev-muted ev-loaded' }, flat || !whole || !source.some(({ row }) => row.children && row.level !== 0) ? loadedText(branch) : 'Open a folder to load the locations below it.', next ? ` The first ${plural(rows.length, 'location')} are shown.` : '') : null,
    ...gaps.map(text => h('p', { class: 'ev-warn' }, text)),
  ];
}

/** Locations of the present search that AIRK cannot place. They stay here until the user decides, so an exclusion never gets lost. */
function unresolved<N>(context: Context<N>, where: WhereDialog): Child<N> {
  const { h, c } = context, { draft } = where;
  if (draft.unresolved.length === 0) return null;
  return h('div', { class: 'ev-unresolved', role: 'group', 'aria-labelledby': 'ev-unresolved-title' }, h('p', { class: 'ev-warn', id: 'ev-unresolved-title' }, icon(h, 'warning', 16), ' AIRK could not place these locations. Choose a folder for each one, or remove it.'),
    h('ul', { class: 'ev-list-plain' }, ...draft.unresolved.map(({ mode, at, folders }, index) => { const name = at.folder == null ? at.path : `${at.folder.replace(/^folder:idx_[0-9a-f]+$/, 'another folder').replace(/^folder:/, '')}: ${at.path}`;
      return h('li', { key: `unresolved:${index}` }, icon(h, 'folder', 20), h('div', null, h('span', { class: 'ev-mono' }, name), h('strong', null, MODES[mode])),
        folders.length ? h('select', { 'aria-label': `Folder that holds ${name}`, 'data-focus': `unresolved:${index}`, 'data-fallback': 'where-filter', value: '', onChange: (event: Event) => { const { value } = event.currentTarget as HTMLSelectElement; if (value) c.placeUnresolved(index, value); } },
          h('option', { value: '', selected: true }, 'Choose a folder'), ...folders.map(folder => h('option', { value: folder }, folder))) : null,
        button(context, null, () => c.removeUnresolved(index), { kind: 'bare', icon: 'close', label: `Remove ${name}`, focus: `drop:${index}`, fallback: 'where-filter' })); })));
}
/** Shortcuts for the file that is open in the editor. */
function activeFile<N>(context: Context<N>, where: WhereDialog): Child<N> {
  const { h, c } = context, { active } = where;
  if (active === null) return null;
  return h('div', { class: 'ev-active' }, h('span', { class: 'ev-muted' }, 'Open file: ', h('span', { class: 'ev-mono' }, fileName(active.at.path))),
    button(context, 'This folder', () => c.chooseActive('folder'), { kind: 'link', icon: 'folder', focus: 'active-folder' }), button(context, 'This repository', () => c.chooseActive('repository'), { kind: 'link', icon: 'branch', focus: 'active-repository' }),
    active.unsaved ? h('p', { class: 'ev-warn' }, 'This file has unsaved changes. AIRK searches the indexed copy, not the unsaved text.') : null);
}

function selected<N>(context: Context<N>, where: WhereDialog): N {
  const { h, c, s } = context, { draft } = where, words = whereWords(draft.base, {}, s.scopes.list);
  return h('section', { class: 'ev-card ev-selected', 'aria-labelledby': 'ev-selected-title' }, h('h2', { id: 'ev-selected-title' }, 'Selected locations'),
    h('p', { class: 'ev-muted' }, draft.entire ? `Entire selection: everything in ${words.name}${draft.choices.length ? ` · ${choiceSummary(draft.choices)}` : ''}` : draft.choices.length ? choiceSummary(draft.choices) : 'Nothing selected yet. Check a location or choose Entire selection.'),
    h('ul', { class: 'ev-list-plain' }, ...draft.choices.map(choice => {
      const shown = choice.path === '.' ? choice.folder : baseParts(draft.base)?.kind === 'folder' ? choice.path : `${choice.folder}: ${choice.path}`;
      return h('li', { key: atKey(choice.at), class: choice.mode === 'exclude' ? 'ev-warn' : '' }, icon(h, choice.mode === 'repository' ? 'branch' : 'folder', 20),
        h('div', null, h('span', { class: 'ev-mono' }, shown), h('strong', null, MODES[choice.mode])),
        button(context, null, () => c.removeChoice(atKey(choice.at)), { kind: 'bare', icon: 'close', label: `Remove ${shown}`, focus: `remove:${atKey(choice.at)}`, fallback: 'where-filter' }));
    })),
    unresolved(context, where),
    h('div', { class: 'ev-save' }, h('label', { class: 'ev-check' }, h('input', { type: 'checkbox', checked: where.save, onChange: (event: Event) => c.saveAs((event.currentTarget as HTMLInputElement).checked), 'data-focus': 'save-as' }), h('span', null, 'Save as group')),
      where.save ? h('label', { class: 'ev-field ev-stack' }, h('span', { class: 'ev-label' }, 'Group name'), h('input', { type: 'text', value: where.name, maxlength: 128, autocomplete: 'off', 'data-focus': 'group-name', onInput: (event: Event) => c.setGroupName((event.currentTarget as HTMLInputElement).value) })) : null,
      where.save ? h('p', { class: 'ev-muted' }, 'Only locations and exclusions are saved. You can edit this group in Admin.') : null));
}

export function whereView<N>(context: Context<N>, where: WhereDialog): N {
  const { h, c, s } = context, { list } = s.scopes, { draft } = where, ready = canApply(draft) && !where.saving;
  const question = s.tab === 'overview' ? null : s[s.tab].query, hasTree = draft.base !== null;
  return h('form', { class: 'ev-where', 'aria-labelledby': 'ev-where-title', onSubmit: (event: Event) => { event.preventDefault(); c.applyWhere(); }, onKeyDown: (event: KeyboardEvent) => { if (event.key === 'Escape') { event.preventDefault(); c.closeDialog(); } } },
    h('nav', { class: 'ev-crumbs', 'aria-label': 'Path' }, button(context, 'Workbench', c.closeDialog, { kind: 'link' }), h('span', null, ` / ${{ overview: 'Overview', find: 'Find', map: 'Map change' }[s.tab]}`), question ? h('span', { class: 'ev-crumb-question' }, ` / ${question}`) : null),
    h('header', { class: 'ev-where-head' }, h('h1', { id: 'ev-where-title', tabindex: -1 }, 'Where to search'), list ? baseSelect(context, where, list) : null, h('span', { class: 'ev-grow' }), button(context, 'Saved groups', () => c.navigate('groups'), { kind: 'link', icon: 'group' })),
    where.reason ? notice(context, `${where.reason.title}. ${where.reason.text}`) : null,
    where.restarted ? h('p', { class: 'ev-muted', role: 'status' }, 'The index changed while you were choosing, so the list was loaded again. Your choices are kept.') : null,
    list && !list.complete ? h('p', { class: 'ev-muted' }, 'This list shows the first folders and groups. Admin shows all of them.') : null,
    h('div', { class: 'ev-where-body' },
      h('section', { class: 'ev-card ev-tree', 'aria-label': 'Locations' },
        hasTree ? h('label', { class: 'ev-query ev-filter-box' }, icon(h, 'search'), h('span', { class: 'ev-sr' }, 'Filter the loaded locations by name or path'), h('input', { type: 'text', value: where.filter, placeholder: 'Filter the loaded locations', autocomplete: 'off', spellcheck: false, 'data-focus': 'where-filter',
          onInput: (event: Event) => c.whereFilter((event.currentTarget as HTMLInputElement).value), onKeyDown: (event: KeyboardEvent) => { if (event.key === 'Enter') event.preventDefault(); } })) : h('p', null, 'Choose an indexed folder or a saved group first.'),
        hasTree ? h('div', { class: 'ev-views' }, ...(['all', 'repositories'] as const).map(view => button(context, view === 'all' ? 'All folders' : 'Repositories', () => c.whereView(view), { kind: 'bare', pressed: where.view === view, class: 'ev-view' })), h('span', { class: 'ev-grow' }),
          button(context, 'Entire selection', () => c.entire(!draft.entire), { kind: 'link', pressed: draft.entire, icon: draft.entire ? 'check' : undefined, focus: 'entire' })) : null,
        draft.entire && hasTree ? h('p', { class: 'ev-muted' }, 'Everything here is searched. Check a location to search only there.') : null,
        hasTree ? activeFile(context, where) : null,
        ...(hasTree ? tree(context, where) : [])),
      selected(context, where)),
    h('footer', { class: 'ev-where-foot' }, h('p', { class: 'ev-muted' }, icon(h, 'branch', 16), ' “This repository” skips nested checkouts. Choose “Entire subtree” to include them.'),
      h('p', { class: 'ev-warn', role: 'alert' }, where.problem ?? ''), button(context, 'Cancel', c.closeDialog), button(context, where.saving ? 'Saving…' : where.save ? 'Save and apply' : 'Apply', null, { kind: 'primary', submit: true, disabled: !ready, focus: 'apply' })));
}
