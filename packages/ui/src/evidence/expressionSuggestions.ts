// SPDX-License-Identifier: Apache-2.0
// Completion edits the current input token. A native parse decides whether it is in an expression.
import type { Child, Context } from './view';
import {
  SEARCH_EXPRESSION_KEYS as KEYS, SEARCH_EXPRESSION_MATCH_VALUES, SEARCH_EXPRESSION_KIND_VALUES, SEARCH_EXPRESSION_TYPE_VALUES,
} from '../../../contracts-gen/search_expression';
type Key = (typeof KEYS)[number];
const DESCRIPTIONS: Record<Key, string> = {
  match: 'How to match', kind: 'Look in', language: 'Indexed language', type: 'Category', ext: 'File extension',
};
const VALUES: Record<Key, readonly string[]> = {
  match: SEARCH_EXPRESSION_MATCH_VALUES, kind: SEARCH_EXPRESSION_KIND_VALUES, type: SEARCH_EXPRESSION_TYPE_VALUES, language: ['rust', 'python'], ext: ['.rs', '.md', '.xlsx'],
};
const HINTS: Record<string, string> = {
  terms: 'These words', phrase: 'This phrase', exact: 'Exact text', definition: 'Where a name is defined',
  reference: 'Where a name is used', file: 'File names and paths', text: 'Passages in files',
};
export const completionFields = KEYS.map(key => ({ word: key + ':', label: DESCRIPTIONS[key] }));
export type CompletionOption = { word: string; label: string };
export type Completion = {
  key: Key | null;
  choices: CompletionOption[];
  start: number;
  end: number;
  check: string;
  active: number | null;
};

export function completionAt(text: string, caret: number): Completion | null {
  const start = text.lastIndexOf(' ', caret - 1) + 1, following = text.indexOf(' ', caret);
  if (start === 0 || start > caret) return null;
  const end = following < 0 ? text.length : following, prefix = text.slice(start, caret);
  const key = KEYS.find(key => prefix.startsWith(key + ':')) ?? null;
  if (key !== null) {
    const value = prefix.slice(key.length + 1);
    const choices = VALUES[key].filter(word => word.startsWith(value)).map(word => ({ word, label: HINTS[word] ?? '' }));
    if (choices.length === 0 || choices.length === 1 && choices[0]?.word === value && caret === end) return null;
    const before = text.slice(0, start), example = choices[0]!.word;
    // A complete candidate lets Core check context even after NOT. The probe omits the editable fragment.
    return { key, choices, start: start + key.length + 1, end, check: before + key + ':' + example, active: null };
  }
  const choices = completionFields.filter(item => item.word.startsWith(prefix));
  return choices.length ? { key, choices, start, end, check: text.slice(0, start).trimEnd(), active: null } : null;
}

export const SUGGESTIONS_ID = 'ev-expression-suggestions';
export const suggestionId = (index: number) => SUGGESTIONS_ID + '-' + index;

export function suggestionView<N>({ h }: Context<N>, offer: Completion, select: (index: number, event: MouseEvent) => void): Child<N> {
  const list = h('div', {
    role: 'listbox', id: SUGGESTIONS_ID, 'aria-label': offer.key ? 'Values for ' + offer.key : 'Expression fields',
  }, ...offer.choices.map(({ word, label }, index) =>
    h('div', { id: suggestionId(index), role: 'option', 'aria-selected': String(index === offer.active), class: 'ev-suggestion',
      onPointerDown: (event: PointerEvent) => event.preventDefault(), onClick: (event: MouseEvent) => select(index, event) }, h('code', null, word), label ? h('span', null, label) : null)));
  return h('div', { class: 'ev-suggestions ev-card', 'data-values': offer.key ? '' : undefined },
    offer.key ? h('div', null, h('h3', null, 'Fields'),
      ...completionFields.map(item => h('p', { class: item.word === offer.key + ':' ? 'ev-current-suggestion-field' : undefined },
        h('code', null, item.word), h('span', null, item.label)))) : null,
    h('div', null, h('h3', null, offer.key ? 'Values for ' + offer.key + ':' : 'Fields'), list),
    h('p', { class: 'ev-muted ev-suggestion-keys' },
      h('span', null, h('kbd', null, '↑'), ' ', h('kbd', null, '↓'), ' Choose'),
      h('span', null, h('kbd', null, 'Tab'), ' Insert'),
      h('span', null, h('kbd', null, 'Esc'), ' Dismiss')));
}
