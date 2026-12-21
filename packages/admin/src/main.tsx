// SPDX-License-Identifier: Apache-2.0
import { render } from 'preact';
import { applyAppearance, browserAppearance } from '../../ui/src/appearance';
import { ADD_FOLDER, openingIn } from './address';
import { App } from './app';
import { LIST, type View } from './manage/AdminPage';

// This runs in the head, before the first paint.
const appearance = browserAppearance(window);
applyAppearance(document.documentElement, appearance.read());
// The address loses the name of a CLI opening before anything else can read, store or copy it.
const { pathname, hash } = location, opening = openingIn(hash), state = history.state as { view?: View } | null;
const view: View = hash === ADD_FOLDER ? { name: 'add' } : state?.view ?? LIST;
if (hash !== '') history.replaceState({ ...state, view }, '', pathname);

function start(): void {
  const root = document.getElementById('app')!;
  root.replaceChildren();
  render(<App appearance={appearance} first={{ path: pathname, view }} opening={opening} />, root);
}
if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', start, { once: true }); else start();
