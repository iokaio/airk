// SPDX-License-Identifier: Apache-2.0

export type AppearanceMode = 'dark' | 'light';
export type AppearanceTitle = 'AIRK Workbench' | 'AIRK Management' | 'AIRK Help';
export type AppearancePreference = {
  read(): AppearanceMode;
  write(mode: AppearanceMode): void;
  subscribe(change: (mode: AppearanceMode) => void): () => void;
};

export const appearanceMode = (value: unknown): AppearanceMode => value === 'light' ? 'light' : 'dark';

type View<N> = (tag: string, attributes: Record<string, unknown> | null, ...children: (N | string | null)[]) => N;

export function appearanceTitleBar<N>(h: View<N>, title: AppearanceTitle): N {
  const choice = (label: string, mode: AppearanceMode) => h('label', null,
    h('input', { type: 'radio', name: 'airk-appearance', value: mode, checked: mode === 'dark' }),
    h('span', null, label));
  return h('header', { class: 'wk-title-bar' },
    h('div', { class: 'wk-brand' }, h('i', { 'aria-hidden': 'true' }), h('span', null, title)),
    h('fieldset', { class: 'airk-appearance-toggle', 'aria-label': 'Appearance' },
      choice('Light', 'light'), choice('Dark', 'dark'),
      h('span', { class: 'airk-high-contrast-label', hidden: true }, 'High contrast from VS Code')));
}

/** Controls update from the preference owner and retain the saved choice during high contrast. */
export function bindAppearanceControl(root: HTMLElement, preference: AppearancePreference): () => void {
  const control = root.querySelector<HTMLFieldSetElement>('.airk-appearance-toggle');
  if (!control) return () => {};
  const choices = control.querySelectorAll<HTMLInputElement>('input[type="radio"]');
  const contrastLabel = control.querySelector<HTMLElement>('.airk-high-contrast-label');
  let mode = preference.read();
  function refresh() {
    root.dataset.airkAppearance = mode;
    for (const choice of choices) choice.checked = choice.value === mode;
    const contrast = root.classList.contains('vscode-high-contrast') || root.classList.contains('vscode-high-contrast-light');
    control!.disabled = contrast;
    control!.setAttribute('aria-label', contrast ? 'High contrast from VS Code' : 'Appearance');
    if (contrastLabel) contrastLabel.hidden = !contrast;
  }
  function change(event: Event) {
    const input = event.target;
    if (control!.disabled || !(input instanceof HTMLInputElement) || !input.checked) return;
    preference.write(appearanceMode(input.value));
    mode = preference.read();
    refresh();
  }
  const unsubscribe = preference.subscribe(next => { mode = next; refresh(); });
  const theme = new MutationObserver(refresh);
  theme.observe(root, { attributes: true, attributeFilter: ['class'] });
  control.addEventListener('change', change);
  refresh();
  return () => {
    theme.disconnect();
    unsubscribe();
    control.removeEventListener('change', change);
  };
}

export function browserAppearancePreference(host: Window): AppearancePreference {
  const key = 'airk.appearance';
  return {
    read() {
      try { return appearanceMode(host.localStorage.getItem(key)); }
      catch { return 'dark'; }
    },
    write(mode) {
      try { host.localStorage.setItem(key, mode); }
      catch { /* Keep the default when storage is unavailable. */ }
    },
    subscribe(change) {
      const observe = (event: StorageEvent) => {
        if (event.key !== key && event.key !== null) return;
        try {
          if (event.storageArea === host.localStorage) change(appearanceMode(event.newValue));
        } catch { change('dark'); }
      };
      host.addEventListener('storage', observe);
      return () => host.removeEventListener('storage', observe);
    },
  };
}
