// SPDX-License-Identifier: Apache-2.0

/** What a browser user chose. `system` follows the computer. */
export const APPEARANCES = ['system', 'light', 'dark'] as const;
export type Appearance = (typeof APPEARANCES)[number];
export type BrowserAppearance = {
  read(): Appearance;
  write(next: Appearance): void;
  /** A choice made in another tab of this browser. */
  subscribe(change: (next: Appearance) => void): () => void;
};
const appearanceOf = (value: unknown): Appearance => value === 'light' || value === 'dark' ? value : 'system';

/** The choice belongs to this browser. VS Code keeps its own. */
export function browserAppearance(host: Pick<Window, 'localStorage' | 'addEventListener' | 'removeEventListener'>): BrowserAppearance {
  const key = 'airk.appearance';
  let choice: Appearance = 'system', storage: Storage | undefined;
  try {
    const local = host.localStorage;
    choice = appearanceOf(local.getItem(key));
    storage = local;
  } catch { /* The tab keeps the choice in memory when storage is unavailable. */ }
  return {
    read: () => choice,
    write(next) {
      choice = next;
      try { if (next === 'system') storage?.removeItem(key); else storage?.setItem(key, next); }
      catch { storage = undefined; }
    },
    subscribe(change) {
      const observe = (event: StorageEvent) => {
        if (!storage || event.storageArea !== storage || event.key !== key && event.key !== null) return;
        choice = appearanceOf(event.newValue);
        change(choice);
      };
      host.addEventListener('storage', observe);
      return () => host.removeEventListener('storage', observe);
    },
  };
}

/** The style sheets follow the system unless the root element names a theme. */
export function applyAppearance(root: HTMLElement, choice: Appearance): void {
  if (choice === 'system') delete root.dataset.theme;
  else root.dataset.theme = choice;
}
