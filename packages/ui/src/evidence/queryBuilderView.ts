// SPDX-License-Identifier: Apache-2.0
import { type Builder, type BuilderFields } from './queryBuilder';
import { SEARCH_EXPRESSION_KIND_VALUES as HIT_VALUES, SEARCH_EXPRESSION_MATCH_VALUES as MATCH_VALUES, SEARCH_EXPRESSION_TYPE_VALUES as CATEGORY_VALUES } from '../../../contracts-gen/search_expression';
import { button, type Child, type Context } from './view';
import { CATEGORIES, HITS, MATCHES } from './words';

type Actions = {
  change(patch: Partial<BuilderFields>): void;
  startOver(): void;
  editExpression(): void;
  apply(): void;
  copy(): void;
  close(): void;
};

export function builderContent<N>(context: Context<N>, builder: Builder, actions: Actions): { body: Child<N>[]; footer: Child<N>[] } {
  const { h } = context, { draft, phase, pending, preview, problem, copied } = builder;
  const errorId = 'ev-builder-error', disabled = phase !== 'editing', canUse = !disabled && !pending && preview !== null;
  const field = (name: string, keys: readonly string[]) => ({
    'data-focus': 'builder-' + name,
    'aria-invalid': problem?.field && keys.includes(problem.field) ? 'true' : undefined,
    'aria-describedby': problem?.field && keys.includes(problem.field) ? errorId : undefined,
  });
  const entry = (name: 'query' | 'languages' | 'only' | 'exclude', label: string, hint: string, keys: readonly string[]) => h('input', {
    ...field(name, keys), type: 'text', value: draft[name], placeholder: hint, autocomplete: 'off', autocapitalize: 'off', spellcheck: false,
    'aria-label': label, autofocus: name === 'query' && !disabled, onInput: (event: Event) => actions.change({ [name]: (event.currentTarget as HTMLInputElement).value }),
  });
  const picker = <T extends string>(name: string, label: string, value: T, options: readonly (readonly [T, string])[], keys: readonly string[], change: (value: T) => void) =>
    h('label', { class: 'ev-field ev-stack' }, h('span', { class: 'ev-label' }, label), h('select', {
      ...field(name, keys), value, onChange: (event: Event) => change((event.currentTarget as HTMLSelectElement).value as T),
    }, ...options.map(([key, text]) => h('option', { value: key, selected: key === value }, text))));
  const list = CATEGORY_VALUES;
  const preset = (categories: readonly BuilderFields['categories'][number][]) => () => actions.change({ categories: [...categories] });
  const same = (categories: readonly BuilderFields['categories'][number][]) => categories.length === draft.categories.length && categories.every(item => draft.categories.includes(item));
  const code = ['code', 'tests'] as const, noDocs = list.filter(item => item !== 'documents');
  const other = draft.mode === 'only' ? draft.exclude : draft.only;
  const speakError = (keys?: readonly string[]) => problem && (keys ? problem.field && keys.includes(problem.field) : !problem.field || phase === 'blocked')
    ? h('p', { id: errorId, class: 'ev-warn', role: 'alert' }, problem.message) : null;
  const readyActions = phase === 'blocked'
    ? [h('button', { type: 'button', class: 'ev-button', 'data-focus': 'builder-edit', onClick: (event: MouseEvent) => {
      const input = (event.currentTarget as HTMLElement).closest('.ev')?.querySelector<HTMLInputElement>('input[data-focus="query"]');
      actions.editExpression();
      input?.focus();
    } }, 'Edit expression'), button(context, 'Start over', actions.startOver, { focus: 'builder-reset' })] : [];
  return {
    body: [h('form', { id: 'ev-builder-form', onSubmit: (event: Event) => { event.preventDefault(); if (canUse) actions.apply(); } },
      h('fieldset', { disabled, class: 'ev-builder-fields' },
        h('label', { class: 'ev-field ev-stack' }, h('span', { class: 'ev-label' }, 'Words'), entry('query', 'Words', 'Words, a symbol or a requirement ID', ['query'])),
        !disabled ? speakError(['query']) : null,
        h('div', { class: 'ev-actions' },
          button(context, 'Code only', preset(code), { pressed: same(code) }), button(context, 'Hide documents', preset(noDocs), { pressed: same(noDocs) }),
          button(context, 'Clear filters', () => actions.change({ categories: [...list], languages: '', only: '', exclude: '', match: 'terms', kind: null }), { kind: 'link', focus: 'builder-clear' })),
        h('fieldset', { 'aria-describedby': field('type', ['type', 'exclude_type'])['aria-describedby'] }, h('legend', null, 'Categories'),
          h('div', { class: 'ev-checks' }, ...list.map(item => h('label', { class: 'ev-check' }, h('input', {
            type: 'checkbox', checked: draft.categories.includes(item), 'data-focus': 'builder-category-' + item,
            onChange: () => actions.change({ categories: draft.categories.includes(item) ? draft.categories.filter(value => value !== item) : [...draft.categories, item] }),
          }), h('span', null, CATEGORIES[item]))))),
        !disabled ? speakError(['type', 'exclude_type']) : null,
        h('label', { class: 'ev-field ev-stack' }, h('span', { class: 'ev-label' }, 'Languages'), entry('languages', 'Languages', 'All languages, for example rust, python', ['language'])),
        !disabled ? speakError(['language']) : null,
        h('div', { class: 'ev-types' },
          picker('mode', 'File types', draft.mode, [['exclude', 'Exclude'], ['only', 'Only']], [], mode => actions.change({ mode })),
          entry(draft.mode, draft.mode === 'only' ? 'Only these file types' : 'File types to exclude', '.md, .mdx', [draft.mode === 'only' ? 'ext' : 'exclude_ext'])),
        !disabled ? speakError(['ext', 'exclude_ext']) : null,
        other.trim() ? h('p', { class: 'ev-muted' }, (draft.mode === 'only' ? 'Also excluded: ' : 'Also only: ') + other.trim()) : null,
        h('div', { class: 'ev-types' },
          picker('match', 'Match', draft.match, MATCH_VALUES.map(item => [item, MATCHES[item]] as const), ['match'], match => actions.change({ match })),
          picker('kind', 'Look in', draft.kind ?? '', [['', 'Everything'], ...HIT_VALUES.map(item => [item, HITS[item]] as const)], ['kind'], kind => actions.change({ kind: kind || null }))),
        !disabled ? speakError(['match', 'kind']) : null),
      phase === 'opening' ? h('p', { role: 'status' }, 'Checking the expression…') : speakError(),
      h('p', { class: 'ev-muted' }, 'Applies to this search only. The locations stay the same.'),
      h('div', { class: 'ev-stack', 'aria-busy': String(pending) },
        h('div', { class: 'ev-label ev-expression-label', id: 'ev-builder-preview-label' }, 'Expression',
          preview ? h('span', { class: 'ev-muted' }, preview.bytes + ' of 512 bytes') : null),
        h('pre', { class: 'ev-copy-text ev-expression-preview', tabindex: 0, 'aria-labelledby': 'ev-builder-preview-label', 'data-focus': 'builder-preview' }, preview?.expr ?? ''),
        h('p', { class: 'ev-muted' }, 'Only the text above is copied. AIRK sends nothing.'),
        copied === null ? null : h('p', { class: copied ? 'ev-good' : 'ev-warn', role: 'status' }, copied ? 'Expression copied.' : 'The expression could not be copied. Select it and copy it yourself.')))],
    footer: [button(context, 'Copy', actions.copy, { icon: 'copy', disabled: !canUse, focus: 'builder-copy' }), h('span', { class: 'ev-grow' }),
      ...readyActions, button(context, 'Cancel', actions.close, { kind: 'link', focus: 'builder-cancel' }),
      h('button', { type: 'submit', form: 'ev-builder-form', disabled: !canUse, class: 'ev-button ev-primary', 'data-focus': 'builder-apply' }, 'Apply')],
  };
}
