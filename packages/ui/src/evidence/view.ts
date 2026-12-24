// SPDX-License-Identifier: Apache-2.0
// packages/ui has no dependencies, so a host passes in Preact's `h` and `render`.
import type { Controller } from './controller';
import { icon, type IconName } from './icons';
import type { State } from './state';
import type { Problem } from './words';

export type Child<N> = N | string | number | null | undefined | false | Child<N>[];
export type ElementFactory<N> = (tag: string, attributes: Record<string, unknown> | null, ...children: Child<N>[]) => N;
export type Context<N> = { h: ElementFactory<N>; c: Controller; s: State };

type ButtonOptions = {
  icon?: IconName; label?: string; kind?: 'primary' | 'plain' | 'link' | 'bare'; disabled?: boolean; focus?: string; fallback?: string;
  pressed?: boolean; expanded?: boolean; popup?: string; auto?: boolean; class?: string; submit?: boolean;
};
/** `focus` names the control, so focus can return to it after a dialog or a preview closes. */
export function button<N>({ h }: Context<N>, text: Child<N>, click: (() => void) | null, options: ButtonOptions = {}): N {
  const { kind = 'plain' } = options;
  return h('button', {
    type: options.submit ? 'submit' : 'button', class: `ev-button ev-${kind}${options.class ? ` ${options.class}` : ''}`,
    ...(click ? { onClick: click } : {}), disabled: options.disabled === true, autofocus: options.auto === true,
    'aria-label': options.label, title: options.label, 'aria-pressed': options.pressed === undefined ? undefined : String(options.pressed),
    'aria-expanded': options.expanded === undefined ? undefined : String(options.expanded), 'aria-haspopup': options.popup,
    'data-focus': options.focus, 'data-fallback': options.fallback,
  }, options.icon ? icon(h, options.icon) : null, text === null ? null : h('span', null, text));
}

export function select<N, T extends string>(
  { h }: Context<N>, label: string, value: T, options: readonly (readonly [T, string])[], change: (value: T) => void,
  more: { focus?: string; hideLabel?: boolean; disabled?: boolean; class?: string } = {},
): N {
  return h('label', { class: `ev-field${more.class ? ` ${more.class}` : ''}` }, h('span', { class: more.hideLabel ? 'ev-sr' : 'ev-label' }, label),
    h('select', {
      value, disabled: more.disabled === true, 'data-focus': more.focus,
      onChange: (event: Event) => change((event.currentTarget as HTMLSelectElement).value as T),
    }, ...options.map(([key, text]) => h('option', { value: key, selected: key === value }, text))));
}

export const notice = <N>({ h }: Context<N>, text: Child<N>, ...more: Child<N>[]): N =>
  h('div', { class: 'ev-notice' }, icon(h, 'warning'), h('div', { class: 'ev-notice-text' }, text), ...more);

/** A whole-pane message: loading, nothing found, an error or lost access. */
export const message = <N>({ h }: Context<N>, name: IconName, title: string, text: Child<N>, ...actions: Child<N>[]): N =>
  h('div', { class: 'ev-message' }, icon(h, name, 30), h('h2', null, title), text ? h('p', null, text) : null,
    actions.some(Boolean) ? h('div', { class: 'ev-actions' }, ...actions) : null);

export function problemActions<N>(context: Context<N>, problem: Problem): Child<N>[] {
  const { c, s } = context, primary = { kind: 'primary' as const, focus: 'problem' };
  // A candidate can be an ID. Only one that the folder list can name becomes a button.
  const named = (problem.candidates ?? []).flatMap(candidate => {
    const group = candidate.startsWith('group:'), key = candidate.replace(/^(folder|group):/, '');
    const known = (group ? s.scopes.list?.groups : s.scopes.list?.folders)?.find(item => item.id === key || item.name === key);
    return known ? [{ candidate, name: known.name, group }] : [];
  });
  if (named.length) {
    return named.map(({ candidate, name, group }) => button(context, name, () => c.chooseCandidate(candidate, problem.qualify === true), {
      icon: group ? 'group' : 'folder', focus: `candidate:${candidate}`, fallback: 'where',
    }));
  }
  switch (problem.action) {
    case 'retry': return [button(context, 'Try again', c.retry, primary)];
    case 'reload': return [button(context, 'Load current results', c.reload, { ...primary, icon: 'refresh' })];
    case 'where': return [button(context, 'Choose locations', () => c.openWhere(), primary)];
    case 'refresh': return [button(context, 'Refresh index', c.requestRefresh, { ...primary, icon: 'refresh' })];
    case 'diagnostics': return [button(context, 'Diagnostics', () => c.navigate('diagnostics'), { ...primary, kind: 'plain' })];
    case 'groups': return [button(context, 'Review the group in Admin', () => c.navigate('groups'), primary)];
    default: return [];
  }
}
export function problemMessage<N>(context: Context<N>, problem: Problem): N {
  const icons: Record<Problem['kind'], IconName> = { revoked: 'warning', changed: 'refresh', where: 'folder', input: 'info', not_served: 'clock', failed: 'warning' };
  return message(context, icons[problem.kind], problem.title, problem.text, ...problemActions(context, problem));
}

/** Up and Down move between the marked controls of one list. */
export function arrowKeys(selector: string) {
  return (event: KeyboardEvent) => {
    const step = event.key === 'ArrowDown' ? 1 : event.key === 'ArrowUp' ? -1 : 0;
    const at = event.target instanceof Element ? event.target.closest(selector) : null;
    if (step === 0 || !at || event.altKey || event.ctrlKey || event.metaKey) return;
    const items = [...(event.currentTarget as Element).querySelectorAll<HTMLElement>(selector)];
    const next = items[items.indexOf(at as HTMLElement) + step];
    if (next) { event.preventDefault(); next.focus(); }
  };
}
