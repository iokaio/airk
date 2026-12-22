// SPDX-License-Identifier: Apache-2.0
import type { ComponentChildren, JSX } from 'preact';
import type { View } from './manage/AdminPage';
import { pageHost } from './pageHost';

/** Moves inside the shell. The address names the page only. */
export type Go = (path: string, view?: View) => void;

/** In a browser a real address, so that a new tab works too. In an editor always a call of `go`. */
export function Link({ to, go, current, look, children }: { to: string; go: Go; current?: boolean; look?: string; children: ComponentChildren }): JSX.Element {
  const editor = pageHost().kind === 'editor';
  return <a href={editor ? '#' : to} class={look} aria-current={current ? 'page' : undefined} onClick={event => {
    if (event.defaultPrevented || !editor && (event.button !== 0 || event.ctrlKey || event.metaKey || event.shiftKey || event.altKey)) return;
    event.preventDefault();
    go(to);
  }}>{children}</a>;
}
