// SPDX-License-Identifier: Apache-2.0
// The editable controls of the query builder. Core owns expression syntax and validation.
import type { ExpressionError, ExpressionFields, ExpressionReply } from './expression';
import { SEARCH_EXPRESSION_TYPE_VALUES as CATEGORY_VALUES } from '../../../contracts-gen/search_expression';
import type { ResultCategory } from './wire';

type Success = Exclude<ExpressionReply, { error: unknown }>;
export type BuilderFields = {
  query: string;
  match: ExpressionFields['match'];
  kind: ExpressionFields['kind'];
  categories: ResultCategory[];
  languages: string;
  only: string;
  exclude: string;
  mode: 'only' | 'exclude';
};
export type Builder = {
  kind: 'builder';
  draft: BuilderFields;
  original: ExpressionFields;
  phase: 'opening' | 'blocked' | 'editing';
  pending: boolean;
  preview: Success | null;
  problem: ExpressionError | null;
  copied: boolean | null;
};
const split = (text: string) => text.split(/[\s,;]+/).filter(Boolean);
const present = (values: readonly string[] | undefined) => (values ?? []).join(', ');

export function emptyFields(): ExpressionFields {
  return { query: '', match: 'terms', kind: null, filters: {} };
}

export function draftOfFields({ query, match, kind, filters }: ExpressionFields): BuilderFields {
  const { categories, exclude_categories, languages, extensions, exclude_extensions } = filters;
  return {
    query, match, kind, categories: CATEGORY_VALUES.filter(item => (!categories?.length || categories.includes(item)) && !exclude_categories?.includes(item)),
    languages: present(languages), only: present(extensions), exclude: present(exclude_extensions),
    mode: extensions?.length && !exclude_extensions?.length ? 'only' : 'exclude',
  };
}

export function representable(fields: ExpressionFields): boolean {
  const { languages, extensions, exclude_extensions } = fields.filters;
  return [languages, extensions, exclude_extensions].every(values =>
    values?.every(value => split(value).length === 1 && split(value)[0] === value) ?? true);
}

export function editedFields(draft: BuilderFields, original: ExpressionFields): ExpressionFields | ExpressionError {
  if (!draft.categories.length) return { code: 'unrepresentable', field: 'type', message: 'Choose at least one category.' };
  const defaults = draftOfFields(original), filters = { ...original.filters };
  if (draft.categories.length !== defaults.categories.length || defaults.categories.some(item => !draft.categories.includes(item))) {
    delete filters.categories;
    delete filters.exclude_categories;
    const only = CATEGORY_VALUES.filter(item => draft.categories.includes(item)), excluded = CATEGORY_VALUES.filter(item => !draft.categories.includes(item));
    if (excluded.length && excluded.length <= only.length) filters.exclude_categories = excluded;
    else if (excluded.length) filters.categories = only;
  }
  for (const [control, field] of [['languages', 'languages'], ['only', 'extensions'], ['exclude', 'exclude_extensions']] as const) {
    if (draft[control] === defaults[control]) continue;
    const values = split(draft[control]);
    if (values.length) filters[field] = values;
    else delete filters[field];
  }
  return { query: draft.query, match: draft.match, kind: draft.kind, filters };
}

export function blockedBuilder(message: string): Builder {
  return { ...newBuilder(emptyFields(), 'blocked'), problem: { code: 'unrepresentable', message } };
}

export function newBuilder(original: ExpressionFields = emptyFields(), phase: Builder['phase'] = 'editing'): Builder {
  return { kind: 'builder', phase, draft: draftOfFields(original), original, preview: null, pending: false, problem: null, copied: null };
}
