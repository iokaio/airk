// SPDX-License-Identifier: Apache-2.0

export type AppearanceMode = 'dark' | 'light';
export type AppearanceTitle = 'AIRK Workbench' | 'AIRK Management' | 'AIRK Help';
export type AppearancePreference = {
  read(): AppearanceMode;
  write(mode: AppearanceMode): void;
  pending?(): boolean;
  subscribe(change: (mode: AppearanceMode) => void): () => void;
};

export const appearanceMode = (value: unknown): AppearanceMode => value === 'light' ? 'light' : 'dark';

type View<N> = (tag: string, attributes: Record<string, unknown> | null, ...children: (N | string | null)[]) => N;

export function appearanceTitleBar<N>(h: View<N>, title: AppearanceTitle, selected: AppearanceMode = 'dark', end: N | null = null): N {
  return h('header', { class: 'wk-title-bar' },
    h('div', { class: 'wk-brand' }, h('i', { 'aria-hidden': 'true' }), h('span', null, title)),
    h('div', { class: 'airk-appearance' },
      h('button', { class: 'airk-appearance-toggle', type: 'button', role: 'switch',
        'aria-label': 'Dark appearance', 'aria-checked': String(selected === 'dark') },
        h('span', { class: 'airk-appearance-track', 'aria-hidden': 'true' }), 'Dark'),
      h('span', { id: 'airk-high-contrast-note', class: 'airk-high-contrast-label', hidden: true }, 'High contrast from VS Code'), end));
}

const controlSelector = '.airk-appearance-toggle';

/** Keep the document and replacement title bars aligned with the preference owner. */
export function bindAppearanceControl(root: HTMLElement, preference: AppearancePreference): () => void {
  let mode = preference.read();
  function refresh() {
    root.dataset.airkAppearance = mode;
    const control = root.querySelector<HTMLButtonElement>(controlSelector);
    if (!control) return;
    control.setAttribute('aria-checked', String(mode === 'dark'));
    const contrast = root.classList.contains('vscode-high-contrast') || root.classList.contains('vscode-high-contrast-light');
    const pending = preference.pending?.() === true;
    control.disabled = contrast || pending;
    if (pending) control.setAttribute('aria-busy', 'true');
    else control.removeAttribute('aria-busy');
    const contrastLabel = control.parentElement?.querySelector<HTMLElement>('.airk-high-contrast-label');
    if (contrastLabel) contrastLabel.hidden = !contrast;
    if (contrast) control.setAttribute('aria-describedby', 'airk-high-contrast-note');
    else control.removeAttribute('aria-describedby');
  }
  function click(event: Event) {
    const control = event.target instanceof Element ? event.target.closest<HTMLButtonElement>(controlSelector) : null;
    if (!control || control.disabled) return;
    preference.write(mode === 'dark' ? 'light' : 'dark');
    mode = preference.read();
    refresh();
  }
  const unsubscribe = preference.subscribe(next => { mode = next; refresh(); });
  const theme = new MutationObserver(changes => {
    const changed = changes.some(change => change.target === root && change.attributeName === 'class' ||
      Array.from(change.addedNodes).some(node => node instanceof Element && (node.matches(controlSelector) || node.querySelector(controlSelector))));
    if (changed) refresh();
  });
  theme.observe(root, { attributes: true, attributeFilter: ['class'], childList: true, subtree: true });
  root.addEventListener('click', click);
  refresh();
  return () => {
    theme.disconnect();
    unsubscribe();
    root.removeEventListener('click', click);
  };
}

export function browserAppearancePreference(host: Window): AppearancePreference {
  const key = 'airk.appearance';
  let mode: AppearanceMode = 'dark';
  let storage: Storage | undefined;
  try {
    const local = host.localStorage;
    mode = appearanceMode(local.getItem(key));
    storage = local;
  } catch { /* The tab owns the preference in memory when storage is unavailable. */ }
  return {
    read: () => mode,
    write(next) {
      mode = next;
      try { storage?.setItem(key, mode); }
      catch { storage = undefined; }
    },
    subscribe(change) {
      const observe = (event: StorageEvent) => {
        if (!storage || event.storageArea !== storage || event.key !== key && event.key !== null) return;
        mode = appearanceMode(event.newValue);
        change(mode);
      };
      host.addEventListener('storage', observe);
      return () => host.removeEventListener('storage', observe);
    },
  };
}

export function initializeEditorAppearance(api: { postMessage(message: unknown): void }): void {
  let mode = appearanceMode(document.body.dataset.airkAppearance);
  let pending = true;
  bindAppearanceControl(document.body, {
    read: () => mode,
    pending: () => pending,
    write(next) {
      pending = true;
      api.postMessage({ type: 'appearance.set', mode: next });
    },
    subscribe(change) {
      const observe = ({ data }: MessageEvent) => {
        if (data?.type !== 'appearance.state' || (data.mode !== 'dark' && data.mode !== 'light')) return;
        pending = false;
        mode = data.mode;
        change(mode);
      };
      window.addEventListener('message', observe);
      return () => window.removeEventListener('message', observe);
    },
  });
  api.postMessage({ type: 'appearance.ready' });
}
