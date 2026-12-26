// SPDX-License-Identifier: Apache-2.0
// The page around the evidence: Where, the three tabs, the question, freshness,
// refresh, and the dialogs.
import { cliCommand, SHELLS } from './command';
import { expressionSpan } from './expression';
import { SUGGESTIONS_ID, suggestionId, suggestionView } from './expressionSuggestions';
import { builderContent } from './queryBuilderView';
import type { Shell, Tab } from './host';
import { displayPath } from '../displayPath';
import { icon } from './icons';
import { isRoot } from './locator';
import { overviewView } from './overviewView';
import { previewView } from './previewView';
import { resultsView } from './resultsView';
import { checkOf, checksOf, distinctChecks } from './rows';
import { baseScope, whereWords } from './selection';
import { CATEGORY_VALUES, filterCount, HIT_VALUES, MAP_FOCUS_VALUES, MATCH_VALUES, ORDER_VALUES, type Dialog, type FilterDraft } from './state';
import { button, message, problemMessage, select, type Child, type Context } from './view';
import type { Problem } from './words';
import type { HitKind, ReadStatus, RelationshipFocus, ResultCategory, SourceCheckState } from './wire';
import {
  CATEGORIES, exclusions, folderFreshnessText, folderName, freshnessWords, gapText, HITS, isCut, listingText, MAP_FOCUS, MATCHES, ORDERS, plural, refreshText, verifiedText,
} from './words';
import { whereView } from './whereView';

const TABS: readonly (readonly [Tab, string])[] = [['overview', 'Overview'], ['find', 'Find'], ['map', 'Map change']];

function whereButton<N>(context: Context<N>): N {
  const { h, c, s } = context, words = s.scopes.list ? whereWords(s.base, s.locations, s.scopes.list) : { name: s.base === null ? 'Choose where to search' : 'Your locations', detail: '', group: false };
  return h('button', { type: 'button', class: 'ev-where-button', 'data-focus': 'where', 'aria-haspopup': 'true', disabled: s.access !== 'open', onClick: () => c.openWhere() },
    h('span', { class: 'ev-where-label' }, 'Where'), icon(h, words.group ? 'group' : 'folder'), h('span', { class: 'ev-where-name' }, h('strong', null, words.name), words.detail ? h('span', null, ` · ${words.detail}`) : null), icon(h, 'chevron', 16));
}
function tabs<N>(context: Context<N>): N {
  const { h, c, s } = context;
  const move = (event: KeyboardEvent) => {
    const at = TABS.findIndex(([tab]) => tab === s.tab);
    const next = event.key === 'ArrowRight' ? at + 1 : event.key === 'ArrowLeft' ? at - 1 : event.key === 'Home' ? 0 : event.key === 'End' ? TABS.length - 1 : null;
    if (next === null) return;
    event.preventDefault();
    const [tab] = TABS[(next + TABS.length) % TABS.length]!, list = event.currentTarget as HTMLElement;
    c.selectTab(tab);
    list.querySelector<HTMLElement>(`[data-focus="tab:${tab}"]`)?.focus();
  };
  return h('div', { class: 'ev-tabs', role: 'tablist', 'aria-label': 'Workbench', onKeyDown: move }, ...TABS.map(([tab, label]) => h('button', { type: 'button', role: 'tab', id: `ev-tab-${tab}`,
    'aria-selected': String(s.tab === tab), 'aria-controls': 'ev-panel', tabindex: s.tab === tab ? 0 : -1, 'data-focus': `tab:${tab}`, onClick: () => c.selectTab(tab) }, label)));
}
function queryForm<N>(context: Context<N>): Child<N> {
  const { h, c, s } = context;
  if (s.tab === 'overview') return null;
  const tab = s.tab, expression = tab === 'find' && s.findMode === 'expression', label = tab === 'find' ? 'Search' : 'Map change';
  const query = expression ? s.expression.draft : s[tab].query;
  const hint = expression ? 'retry kind:text NOT type:tests' : tab === 'find' ? 'Words, a symbol or a requirement ID'
    : s.map.change ? 'Describe the change' : 'A symbol, a path and line, or a requirement ID';
  const offer = expression ? s.completion : null;
  const suggest = (input: HTMLInputElement) => { void c.suggestExpression(input.value, input.selectionStart); };
  const keys = (event: KeyboardEvent) => {
    const input = event.currentTarget as HTMLInputElement;
    if (event.isComposing) return;
    if (event.key === 'Escape') { if (offer) event.preventDefault(); c.dismissCompletion(); }
    else if (event.key === 'ArrowDown' && c.moveCompletion(1) || event.key === 'ArrowUp' && c.moveCompletion(-1)) event.preventDefault();
    else if (event.key === 'Tab' && !event.shiftKey && offer?.active != null) {
      const caret = c.takeCompletion(offer.active);
      if (caret !== null) { event.preventDefault(); input.setSelectionRange(caret, caret); suggest(input); }
    }
  };
  return h('form', { class: 'ev-ask', role: 'search', onSubmit: (event: Event) => { event.preventDefault(); c.submit(tab); } },
    h('div', { class: 'ev-query' }, icon(h, 'search'), h('input', { type: 'text', value: query, placeholder: hint, 'aria-label': tab === 'find' ? 'What to find' : 'What to map', maxlength: expression ? undefined : 512,
      'aria-invalid': expression && s.expression.error !== null ? 'true' : undefined,
      'aria-describedby': expression && s.expression.error !== null ? 'ev-expression-error' : undefined, autocomplete: 'off', autocapitalize: 'off', spellcheck: false,
      'data-focus': 'query', role: expression ? 'combobox' : undefined,
      'aria-autocomplete': expression ? 'list' : undefined, 'aria-expanded': expression ? String(offer !== null) : undefined,
      'aria-controls': offer ? SUGGESTIONS_ID : undefined, 'aria-activedescendant': offer?.active == null ? undefined : suggestionId(offer.active),
      onInput: (event: Event) => {
        const input = event.currentTarget as HTMLInputElement;
        c.setQuery(tab, input.value);
        if (expression) {
          if ((event as InputEvent).isComposing) c.dismissCompletion();
          else suggest(input);
        }
      },
      ...(expression ? {
        onKeyDown: keys, onBlur: c.dismissCompletion, onClick: (event: MouseEvent) => suggest(event.currentTarget as HTMLInputElement),
        onCompositionEnd: (event: CompositionEvent) => suggest(event.currentTarget as HTMLInputElement),
      } : {}),
    }),
    query ? button(context, null, () => c.setQuery(tab, ''), { kind: 'bare', icon: 'close', label: 'Clear the question', focus: 'clear', fallback: 'query' }) : null),
    h('button', { type: 'submit', class: 'ev-button ev-primary ev-submit', 'data-focus': 'submit' }, h('span', null, label), icon(h, 'arrow')));
}

function correction<N>(context: Context<N>): Child<N> {
  const { h, c, s } = context, { draft, error, failure, pending } = s.expression;
  if (s.tab !== 'find' || s.findMode !== 'expression') return null;
  if (pending) return h('p', { class: 'ev-note', role: 'status' }, 'Checking the expression…');
  if (failure) return problemMessage(context, failure);
  if (!error) return null;
  const span = expressionSpan(draft, error);
  const focus = (event: MouseEvent, replace: boolean) => {
    const query = (event.currentTarget as HTMLElement).closest('.ev')?.querySelector<HTMLInputElement>('input[data-focus="query"]');
    if (replace) c.correctExpression();
    query?.focus();
    if (span) query?.setSelectionRange(replace ? span[0] + (error.replacement?.length ?? 0) : span[0], replace ? span[0] + (error.replacement?.length ?? 0) : span[1]);
  };
  return h('section', { class: 'ev-expression-error ev-message', role: 'alert' },
    icon(h, 'warning', 30), h('h2', { id: 'ev-expression-error' }, error.message),
    span ? h('pre', null, draft.slice(0, span[0]), h('mark', null, draft.slice(span[0], span[1])), draft.slice(span[1])) : null,
    h('p', null, 'Nothing was searched. Correct the expression and search again.'),
    h('div', { class: 'ev-actions' },
      span && error.replacement != null ? h('button', { type: 'button', class: 'ev-button ev-primary', onClick: (event: MouseEvent) => focus(event, true) },
        error.replacement ? 'Replace with ' + error.replacement : 'Remove selected text') : null,
      h('button', { type: 'button', class: 'ev-button ev-link', onClick: (event: MouseEvent) => focus(event, false) }, 'Edit expression')));
}

/** One check for each distinct file that the answer cites, at either end. Null where the reply reported none. */
function sourceChecks<N>({ s }: Context<N>): (SourceCheckState | null)[] {
  if (s.tab !== 'overview') return distinctChecks(checksOf(s.panes[s.tab].rows));
  const { reply } = s.panes.overview;
  return distinctChecks((reply?.claims ?? []).flatMap(claim => [...claim.citations ?? [], ...claim.counterevidence ?? []]).map(({ at }) => ({ at, check: checkOf(reply!.verification, at) })));
}
function freshnessLine<N>(context: Context<N>): N {
  const { h, c, s } = context, pane = s.panes[s.tab], { refresh } = s, running = refresh !== null && (refresh.phase === 'running' || refresh.phase === 'cancelling');
  const words = pane.status ? freshnessWords(pane.status, s.now, s.away) : null, checks = sourceChecks(context);
  const parts = running && !s.away ? ['Refreshing', pane.status ? 'Showing earlier results' : ''] : [...words?.parts ?? (pane.status ? ['Freshness not reported'] : [])];
  if ((!running || s.away) && pane.status) {
    if (s.tab === 'overview') parts.push(plural(pane.status.members.length, 'folder'));
    if (checks.length) parts.push(verifiedText(checks));
  }
  // A bar needs every number. When the service does not know one, the bar only shows that work goes on.
  const known = (values: readonly (number | null)[]): number | null => values.length && values.every((item): item is number => item !== null) ? values.reduce((sum, item) => sum + item, 0) : null;
  const done = known(refresh?.progress.folders.map(folder => folder.processed) ?? []), total = known(refresh?.progress.folders.map(folder => folder.total) ?? []);
  return h('div', { class: `ev-freshness ev-fresh-${running && !s.away ? 'warn' : words?.tone ?? 'none'}` },
    parts.some(Boolean) ? h('p', null, h('span', { class: 'ev-state-dot', 'aria-hidden': 'true' }), h('span', null, parts.filter(Boolean).join(' · '))) : null,
    pane.status || running ? button(context, running ? 'View progress' : 'Details', c.openDetails, { kind: 'link', focus: 'details' }) : null,
    running ? h('progress', done === null || total === null || total === 0 ? { 'aria-label': 'Refresh progress' } : { 'aria-label': 'Refresh progress', max: total, value: Math.min(done, total) }) : null);
}
function citationsButton<N>(context: Context<N>): Child<N> {
  const { c, s } = context;
  if (s.tab === 'overview' || s.panes[s.tab].rows.length === 0) return null;
  const pane = s.panes[s.tab], chosen = pane.rows.filter(row => pane.checked.includes(row.key)).length;
  return button(context, chosen ? `Preview ${plural(chosen, 'citation')}` : 'Preview citations', c.openCitations, { kind: 'primary', icon: 'copy', focus: 'citations', disabled: chosen === 0 || pane.phase === 'loading' });
}
function controls<N>(context: Context<N>): N {
  const { h, c, s } = context, active = filterCount(s.filters);
  if (s.tab === 'overview') return h('div', { class: 'ev-controls' }, h('span', { class: 'ev-grow' }), freshnessLine(context), button(context, 'Copy briefing', c.openBriefing, { kind: 'primary', icon: 'copy', focus: 'briefing', disabled: s.base === null || s.panes.overview.reply === null }));
  return h('div', { class: 'ev-controls' },
    s.tab === 'map' ? select(context, 'Question type', s.map.change ? 'change' : 'target', [['target', 'Symbol or location'], ['change', 'Planned change']] as const, value => c.setChange(value === 'change'), { hideLabel: true, focus: 'question-type' }) : null,
    s.tab === 'find' ? select(context, 'Input', s.findMode, [['plain', 'Plain'], ['expression', 'Expression']] as const, c.setFindMode, { focus: 'find-mode' }) : null,
    select(context, 'Sort by', s[s.tab].order, ORDER_VALUES.map(order => [order, ORDERS[order]] as const), c.setOrder, { focus: 'sort' }),
    s.tab === 'find' && s.findMode === 'expression'
      ? button(context, 'Query builder', () => { void c.openBuilder(); }, { icon: 'filter', focus: 'builder', popup: 'dialog' }) :
      button(context, active ? `Filter (${active})` : 'Filter', c.openFilter, { icon: 'filter', focus: 'filter', popup: 'dialog' }),
    freshnessLine(context), s.layout === 'narrow' ? null : citationsButton(context));
}

function dialogBox<N>({ h, c }: Context<N>, name: string, title: string, body: Child<N>[], actions: Child<N>[]): N {
  return h('dialog', { key: name, class: `ev-dialog ev-dialog-${name}`, 'aria-labelledby': 'ev-dialog-title', 'data-dialog': '', onCancel: (event: Event) => { event.preventDefault(); c.closeDialog(); },
    onClick: (event: MouseEvent) => { if (event.target === event.currentTarget) c.closeDialog(); },
    onKeyDown: name !== 'builder' ? undefined : (event: KeyboardEvent) => {
      if (event.key !== 'Tab') return;
      const modal = event.currentTarget as HTMLDialogElement;
      const items = [...modal.querySelectorAll<HTMLElement>('button, input, select, [tabindex="0"]')]
        .filter(item => item.tabIndex >= 0 && !item.matches(':disabled') && item.getClientRects().length > 0);
      const first = items[0], last = items.at(-1);
      if (event.shiftKey ? event.target === first : event.target === last) {
        event.preventDefault();
        (event.shiftKey ? last : first)?.focus();
      }
    } },
  h('div', { class: 'ev-dialog-body' }, h('header', null, h('h2', { id: 'ev-dialog-title' }, title), h('button', { type: 'button', class: 'ev-button ev-bare', 'aria-label': 'Close', title: 'Close', onClick: c.closeDialog }, icon(h, 'close'))),
    ...(name === 'builder' ? body : [h('div', { class: 'ev-dialog-content' }, ...body)]), h('footer', null, ...actions)));
}
const copyState = <N>({ h }: Context<N>, copied: boolean | null, done: string): Child<N> => copied === null ? null
  : h('p', { class: `ev-copied ${copied ? 'ev-good' : 'ev-warn'}`, role: 'status' }, copied ? icon(h, 'check') : null, copied ? done : 'The text could not be copied. Select it and copy it yourself.');
const markdownText = <N>({ h }: Context<N>, label: string, text: string): N => h('div', { class: 'ev-stack' }, h('span', { class: 'ev-label', id: 'ev-copy-label' }, label),
  h('pre', { class: 'ev-copy-text', tabindex: 0, 'aria-labelledby': 'ev-copy-label' }, text));

function filterDialog<N>(context: Context<N>, draft: FilterDraft): N {
  const { h, c, s } = context, all = CATEGORY_VALUES, set = c.setFilterDraft;
  const pick = (categories: readonly ResultCategory[]) => () => set({ categories: [...categories] }), same = (categories: readonly ResultCategory[]) => categories.length === draft.categories.length && categories.every(item => draft.categories.includes(item));
  const code: ResultCategory[] = ['code', 'tests'], hide = all.filter(item => item !== 'documents'), other = draft.mode === 'only' ? draft.exclude : draft.only;
  return dialogBox(context, 'filter', 'Filter results', [h('form', { id: 'ev-filter-form', onSubmit: (event: Event) => { event.preventDefault(); c.applyFilter(); } },
    h('div', { class: 'ev-actions' }, button(context, 'Code only', pick(code), { pressed: same(code) }), button(context, 'Hide documents', pick(hide), { pressed: same(hide) }), button(context, 'Clear filters', () => set({ categories: [...all], languages: '', only: '', exclude: '', match: 'terms', kind: null, focus: null }), { kind: 'link' })),
    h('fieldset', null, h('legend', null, 'Categories'), h('div', { class: 'ev-checks' }, ...all.map((item, index) => h('label', { class: 'ev-check' }, h('input', { type: 'checkbox', checked: draft.categories.includes(item), autofocus: index === 0,
      onChange: () => set({ categories: draft.categories.includes(item) ? draft.categories.filter(other => other !== item) : [...draft.categories, item] }) }), h('span', null, CATEGORIES[item]))))),
    h('label', { class: 'ev-field ev-stack' }, h('span', { class: 'ev-label' }, 'Languages'), h('input', { type: 'text', value: draft.languages, placeholder: 'All languages, for example rust, python', autocomplete: 'off', spellcheck: false, onInput: (event: Event) => set({ languages: (event.currentTarget as HTMLInputElement).value }) })),
    h('div', { class: 'ev-types' }, select(context, 'File types', draft.mode, [['exclude', 'Exclude'], ['only', 'Only']] as const, mode => set({ mode }), { class: 'ev-stack' }),
      h('input', { type: 'text', value: draft[draft.mode], 'aria-label': draft.mode === 'only' ? 'Only these file types' : 'File types to exclude', placeholder: '.md, .mdx', autocomplete: 'off', spellcheck: false, onInput: (event: Event) => set({ [draft.mode]: (event.currentTarget as HTMLInputElement).value }) })),
    other.trim() ? h('p', { class: 'ev-muted' }, `${draft.mode === 'only' ? 'Also excluded' : 'Also only'}: ${other.trim()}`) : null,
    s.tab === 'find' ? h('div', { class: 'ev-types' }, select(context, 'Match', draft.match, MATCH_VALUES.map(item => [item, MATCHES[item]] as const), match => set({ match }), { class: 'ev-stack' }),
      select<N, HitKind | ''>(context, 'Look in', draft.kind ?? '', [['', 'Everything'], ...HIT_VALUES.map(item => [item, HITS[item]] as const)], kind => set({ kind: kind || null }), { class: 'ev-stack' }))
      : select<N, RelationshipFocus | ''>(context, 'Show', draft.focus ?? '', [['', 'The whole change map'], ...MAP_FOCUS_VALUES.map(item => [item, MAP_FOCUS[item]] as const)], focus => set({ focus: focus || null }), { class: 'ev-stack' }),
    h('p', { class: 'ev-muted' }, 'Applies to this search only. The locations stay the same.'), draft.problem ? h('p', { class: 'ev-warn', role: 'alert' }, draft.problem) : null)],
  [button(context, 'Cancel', c.closeDialog, { kind: 'link' }), h('button', { type: 'submit', form: 'ev-filter-form', class: 'ev-button ev-primary' }, h('span', null, 'Apply filters'))]);
}

/** Everything the reply says about scope, coverage, revisions and freshness, in words. */
function detailsDialog<N>(context: Context<N>, status: ReadStatus | null): N {
  const { h, c, s } = context, rows: Child<N>[] = [], { refresh } = s, pane = s.panes[s.tab];
  const fact = (name: string, ...text: Child<N>[]) => { rows.push(h('dt', null, name), h('dd', null, ...text)); };
  if (status) {
    for (const member of status.members) {
      const fresh = (status.folders ?? []).find(folder => folder.index_id === member.index_id);
      fact(member.name, h('p', null, fresh ? folderFreshnessText(fresh, s.now) : 'Freshness not reported'), h('p', { class: 'ev-mono ev-muted ev-break' }, `Revision ${member.revision}`));
    }
    const { include } = status.selection, excluded = exclusions(status, pane.sent?.locations, s.scopes.list);
    fact('Searched', include.length === 0 ? h('p', null, 'Nothing') : null, ...include.map(arm => h('p', null, `${folderName(status, arm.at.index_id)}: ${isRoot(arm.at) ? 'whole folder' : arm.at.path}${arm.mode === 'repository' ? ' (this repository)' : ''}`)));
    if (excluded.length) fact('Excluded', ...excluded.map(({ folder, path }) => h('p', null, `${folder}: ${path || 'whole folder'}`)));
    fact('Coverage', h('p', null, isCut(status) ? 'Part of the selected locations was not examined.' : 'Every selected location was examined.'), ...(status.coverage_gaps ?? []).map(gap => h('p', null, gapText(gap, status, s.scopes.list))));
    if ('rows' in pane) fact('Results', h('p', null, `${listingText({ rows: pane.rows.length, total: pane.total, more: pane.continuation !== null, cut: isCut(status), stale: pane.problem?.kind === 'changed' })}.`));
    else if (pane.continuation !== null) fact('Results', h('p', null, 'More facts are available.'));
    if (sourceChecks(context).every(check => check === null)) fact('Sources', h('p', null, 'This answer reports no source checks. A preview checks its own file.'));
  }
  const names = (id: string) => s.scopes.list?.folders.find(folder => folder.id === id)?.name ?? 'A folder';
  const canCancel = refresh?.phase === 'running' && refresh.progress.folders.some(folder =>
    folder.job_id !== null
    && (folder.state === 'queued' || folder.state === 'running')
    && folder.canStop !== false
    && folder.work !== 'applying_exclusion',
  );
  return dialogBox(context, 'details', refresh ? 'Refresh progress' : 'About this answer', [
    refresh ? h('ul', { class: 'ev-list-plain' }, ...refresh.progress.folders.map(folder => h('li', null, h('strong', null, names(folder.id)), h('span', null, refreshText(folder))))) : null,
    refresh?.message ? h('p', { class: 'ev-warn' }, refresh.message) : null, s.away ? h('p', { class: 'ev-warn' }, 'AIRK does not answer now. This is from its last check.') : null, rows.length ? h('dl', { class: 'ev-facts' }, ...rows) : null],
  [button(context, 'Diagnostics', () => c.navigate('diagnostics'), { kind: 'link' }), canCancel ? button(context, 'Cancel refresh', c.cancelRefresh) : null, button(context, 'Close', c.closeDialog, { kind: 'primary', auto: true })]);
}

function dialogView<N>(context: Context<N>, dialog: Dialog): Child<N> {
  const { h, c, s } = context;
  /** The text on screen is what is copied. After that the dialog says so and offers Done. */
  const copying = (text: string, back: string, label: string, done: string, copied: boolean | null): Child<N>[] => copied
    ? [copyState(context, copied, done), button(context, 'Done', c.closeDialog, { kind: 'primary', focus: 'copy' })]
    : [copyState(context, copied, done), button(context, back, c.closeDialog, { kind: 'link' }), button(context, label, () => { void c.copyDialog(text); }, { kind: 'primary', icon: 'copy', auto: true, focus: 'copy' })];
  const promise = h('p', { class: 'ev-muted' }, 'Only the text above is copied. AIRK sends nothing.');
  switch (dialog.kind) {
    case 'filter': return filterDialog(context, dialog.draft);
    case 'builder': {
      const { body, footer } = builderContent(context, dialog, {
        change: c.changeBuilder, startOver: c.startBuilderOver, editExpression: c.editBuilderExpression,
        apply: c.applyBuilder, copy: () => { void c.copyBuilder(); }, close: c.closeDialog,
      });
      return dialogBox(context, 'builder', 'Query builder', body, footer);
    }
    case 'details': { const { status } = s.panes[s.tab]; return status || s.refresh ? detailsDialog(context, status) : null; }
    case 'citations': return dialogBox(context, 'copy', 'Preview citations', [h('p', { class: 'ev-muted' }, dialog.facts.join(' · ')), markdownText(context, 'Markdown', dialog.text), promise],
      copying(dialog.text, 'Back to results', 'Copy Markdown', `Copied ${plural(dialog.count, 'citation')} to the clipboard`, dialog.copied));
    case 'briefing':
      if (dialog.phase === 'ready') return dialogBox(context, 'copy', 'Preview briefing', [markdownText(context, 'Markdown', dialog.text), promise], copying(dialog.text, 'Back to overview', 'Copy Markdown', 'Copied the briefing to the clipboard', dialog.copied));
      return dialogBox(context, 'copy', 'Preview briefing', [dialog.phase === 'loading' ? message(context, 'clock', 'Reading the briefing…', '') : dialog.problem ? message(context, 'warning', dialog.problem.title, dialog.problem.text) : null],
        [button(context, 'Back to overview', c.closeDialog, { kind: 'link', auto: true }), dialog.phase === 'failed' && dialog.problem?.action !== 'diagnostics' ? button(context, 'Try again', c.openBriefing) : null]);
    case 'command': {
      const { shell } = s.preferences, { sent } = s.panes[s.tab], command = sent && cliCommand(sent, shell);
      if (command === null) return null;
      return dialogBox(context, 'command', 'CLI command', [
        h('div', { class: 'ev-views' }, ...(Object.keys(SHELLS) as Shell[]).map(value => button(context, SHELLS[value], () => c.setShell(value), { kind: 'bare', class: 'ev-view', pressed: shell === value, focus: `shell:${value}` }))),
        'reason' in command ? h('p', { class: 'ev-warn' }, `${command.reason} There is no command to copy.`) : markdownText(context, `The same request in ${SHELLS[shell]}`, command.text)],
      'text' in command ? copying(command.text, 'Close', 'Copy command', 'Copied the command to the clipboard', dialog.copied) : [button(context, 'Close', c.closeDialog, { kind: 'primary', auto: true })]);
    }
    case 'refresh': return dialogBox(context, 'refresh', 'Review refresh', [h('p', null, `Your search covers only part of ${dialog.folders.length === 1 ? 'this indexed folder' : 'these indexed folders'}. A refresh updates the whole folder.`),
      h('ul', { class: 'ev-list-plain' }, ...dialog.folders.map(folder => h('li', null, icon(h, 'folder'), h('div', null, h('strong', null, folder.name), ...folder.roots.map(root => h('div', { class: 'ev-mono ev-muted ev-break' }, displayPath(root.path))))))),
      dialog.complete ? null : h('p', { class: 'ev-warn' }, 'AIRK could not read every rule of this group, so it may hold more folders than this list.'), h('p', { class: 'ev-muted' }, 'Your selected locations stay the same.')],
    [button(context, 'Cancel', c.closeDialog, { kind: 'link' }), button(context, dialog.folders.length === 1 ? 'Refresh the whole folder' : 'Refresh the whole folders', () => c.refresh(dialog.folders.map(folder => folder.id)), { kind: 'primary', icon: 'refresh', auto: true })]);
    default: return null;
  }
}

function body<N>(context: Context<N>): Child<N>[] {
  const { h, c, s } = context, { list, phase, problem } = s.scopes, pane = s.panes[s.tab];
  const whole = (...children: Child<N>[]) => [h('div', { class: 'ev-whole', id: 'ev-panel', role: 'tabpanel', 'aria-labelledby': `ev-tab-${s.tab}` }, ...children)];
  if (s.tab === 'find' && s.findMode === 'expression' && (s.expression.pending || s.expression.error || s.expression.failure)) return whole(correction(context));
  if (list === null) return whole(phase === 'failed' && problem ? problemMessage(context, problem) : message(context, 'clock', 'Opening Workbench…', ''));
  if (list.folders.length === 0) return whole(message(context, 'folder', 'Add your first folder', s.tab !== 'overview' && s[s.tab].query ? 'AIRK searches only folders that you approve. Your question is kept.' : 'AIRK searches only folders that you approve.', button(context, 'Add folder', () => c.navigate('add-folder'), { kind: 'primary', icon: 'plus' })));
  if (s.base === null) {
    // A group can have the name of a folder. Then the words tell them apart, as they do in Where to search.
    const both = (name: string, others: readonly { name: string }[]) => others.some(other => other.name.toLowerCase() === name.toLowerCase());
    return whole(message(context, 'folder', pane.problem?.title ?? 'Choose where to search', s.tab !== 'overview' && s[s.tab].asked ? 'Your question is kept and runs when you choose.' : 'Start with one folder or a saved group.',
      ...list.groups.slice(0, 6).map(group => button(context, both(group.name, list.folders) ? `${group.name} · Saved group` : group.name, () => c.setBase(`group:${group.name}`), { icon: 'group' })),
      ...list.folders.slice(0, 12).map(folder => button(context, both(folder.name, list.groups) ? `${folder.name} · Indexed folder` : folder.name, () => c.setBase(`folder:${folder.name}`), { icon: 'folder' })),
      list.groups.length > 6 || list.folders.length > 12 || !list.complete ? button(context, 'All folders and groups', () => c.openWhere(), { kind: 'link' }) : null));
  }
  // The second column exists only while it holds a source. A search without one has the whole width.
  const { preview } = pane, showing = s.layout === 'wide' ? 'both' : preview ? s.showing : 'list';
  return [h('div', { class: `ev-main${preview ? ' ev-split' : ''}`, id: 'ev-panel', role: 'tabpanel', 'aria-labelledby': `ev-tab-${s.tab}`, 'data-showing': showing },
    s.tab === 'overview' ? overviewView(context) : resultsView(context), preview ? previewView(context, preview) : null)];
}

/** Lies over the page while access is checked. What is below stays as it is, and nobody can see or reach it. */
function cover<N>(context: Context<N>, check: Problem | null): N {
  return context.h('div', { class: 'ev-cover', key: 'cover' }, check ? message(context, 'warning', check.title, check.text, button(context, 'Try again', context.c.retry, { kind: 'primary', focus: 'check' }))
    : message(context, 'clock', 'Checking access…', 'AIRK checks the folders and their revisions before it shows evidence again.', button(context, 'Cancel', context.c.cancel, { focus: 'cancel' })));
}

export function frame<N>(context: Context<N>): N {
  const { h, c, s } = context, { dialog, refresh } = s, picking = dialog?.kind === 'where', { group } = baseScope(s.base, s.scopes.list);
  const running = refresh?.phase === 'running' || refresh?.phase === 'cancelling', covered = s.access === 'checking', ready = s.base !== null && s.scopes.list !== null;
  const hasStoppable = running && refresh!.progress.folders.some(folder =>
    folder.job_id !== null
    && (folder.state === 'queued' || folder.state === 'running')
    && folder.canStop !== false
    && folder.work !== 'applying_exclusion',
  );
  const page = picking ? [whereView(context, dialog)] : [
    h('header', { class: 'ev-head' }, h('h1', null, 'Workbench'), whereButton(context), h('span', { class: 'ev-grow' }),
      button(context, 'Copy CLI command', c.openCommand, { kind: 'link', icon: 'copy', focus: 'command', class: 'ev-command', popup: 'dialog', disabled: s.panes[s.tab].sent === null }),
      running ? (hasStoppable ? button(context, 'Cancel refresh', c.cancelRefresh, { kind: 'link', icon: 'close', focus: 'refresh', class: 'ev-refresh', disabled: refresh?.phase === 'cancelling' }) : null)
        : button(context, ready && c.partial() ? 'Review refresh' : 'Refresh', c.requestRefresh, { kind: 'link', icon: 'refresh', focus: 'refresh', class: 'ev-refresh', disabled: !ready })),
    h('div', { class: `ev-ask-row${s.tab === 'overview' ? ' ev-ask-overview' : ''}` }, tabs(context), queryForm(context), controls(context),
      s.tab === 'find' && s.completion ? suggestionView(context, s.completion, (index, event) => {
        const input = (event.currentTarget as HTMLElement).closest('.ev')?.querySelector<HTMLInputElement>('input[data-focus="query"]');
        const caret = c.takeCompletion(index);
        if (input && caret !== null) { input.focus(); input.setSelectionRange(caret, caret); void c.suggestExpression(input.value, caret); }
      }) : null),
    ...[s.note, s.returned[s.tab]].map(text => text && h('p', { class: 'ev-note' }, icon(h, 'info', 16), h('span', null, text))),
    group?.needs_review ? h('div', { class: 'ev-notice' }, icon(h, 'warning'), h('div', { class: 'ev-notice-text' }, 'A folder in this group changed. Review the group in Admin.'), button(context, 'Review group', () => c.navigate('groups'), { kind: 'link' })) : null,
    refresh && !running && refresh.message ? h('div', { class: 'ev-notice', role: 'alert' }, icon(h, 'warning'), h('div', { class: 'ev-notice-text' }, refresh.message), button(context, null, c.dismissRefresh, { kind: 'bare', icon: 'close', label: 'Close this message', fallback: 'refresh' })) : null,
    ...body(context),
    s.layout === 'narrow' && s.showing === 'list' ? citationsButton(context) : null,
    h('footer', { class: 'ev-foot' }, h('span', { class: 'ev-grow' }), button(context, 'Help', () => c.openHelp('searching'), { kind: 'link', focus: 'help' }), h('span', { class: 'ev-muted' }, 'Nothing sent')),
  ];
  return h('div', { class: 'ev', 'data-layout': s.layout }, h('div', { class: 'ev-sr', role: 'status', 'aria-live': 'polite' }, s.announcement), covered ? cover(context, s.check) : null,
    h('div', { class: 'ev-page', key: 'page', inert: covered }, ...page, dialog && !picking ? dialogView(context, dialog) : null));
}
