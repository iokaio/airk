// SPDX-License-Identifier: Apache-2.0
// Line icons as plain vector paths, 24 by 24. They take the text colour, so a
// high contrast theme draws them too.
import type { JSX } from 'preact';

const PATHS = {
  folder: ['M3.5 6h6l2 2.5h9V18.5h-17z'],
  group: ['M4.5 4.5h6v6h-6z', 'M13.5 4.5h6v6h-6z', 'M4.5 13.5h6v6h-6z', 'M13.5 13.5h6v6h-6z'],
  search: ['M10.5 17a6.5 6.5 0 1 0 0-13 6.5 6.5 0 0 0 0 13', 'M15.5 15.5 20.5 20.5'],
  refresh: ['M19 12a7 7 0 1 1-2-4.9', 'M19.5 4v4.5H15'],
  branch: ['M7 8.5v7', 'M17 8.5c0 4-4 3.5-8 5', 'M7 8.5a2.3 2.3 0 1 0 0-4.6 2.3 2.3 0 0 0 0 4.6', 'M17 8.5a2.3 2.3 0 1 0 0-4.6 2.3 2.3 0 0 0 0 4.6', 'M7 20.1a2.3 2.3 0 1 0 0-4.6 2.3 2.3 0 0 0 0 4.6'],
  sheet: ['M4 5h16v14H4z', 'M4 9.5h16', 'M4 14.3h16', 'M9.5 5v14'],
  document: ['M6 3.5h8.5L19 8v12.5H6z', 'M14 3.5V8.5h5', 'M9 12.5h7', 'M9 16h7'],
  code: ['M8.5 7 4 12l4.5 5', 'M15.5 7 20 12l-4.5 5', 'M13.5 5l-3 14'],
  service: ['M4 5h16v6H4z', 'M4 13h16v6H4z', 'M7.5 8h.1', 'M7.5 16h.1'],
  person: ['M12 11.5a3.5 3.5 0 1 0 0-7 3.5 3.5 0 0 0 0 7', 'M5 20c.4-4 3.2-6 7-6s6.6 2 7 6'],
  box: ['M12 3.5 20 7.5v9L12 20.5 4 16.5v-9z', 'M4.2 7.6 12 11.5l7.8-3.9', 'M12 11.5v9'],
  book: ['M12 6.5C10 5 7 4.8 4 5v13c3-.2 6 0 8 1.5 2-1.5 5-1.7 8-1.5V5c-3-.2-6 0-8 1.5z', 'M12 6.5v13'],
  warning: ['M12 4.5 21 19.5H3z', 'M12 10v4.5', 'M12 17v.1'],
  copy: ['M9 9h11v11H9z', 'M15 9V4H4v11h5'],
  check: ['M5 12.5l4.5 4.5L19 7.5'],
  plus: ['M12 5v14', 'M5 12h14'],
  close: ['M6 6l12 12', 'M18 6 6 18'],
  chevron: ['M7 10l5 5 5-5'],
  next: ['M10 7l5 5-5 5'],
  back: ['M19 12H5', 'M10.5 6.5 5 12l5.5 5.5'],
  arrow: ['M4 12h15', 'M14 7l5 5-5 5'],
  panel: ['M4 5h16v14H4z', 'M14.5 5v14'],
  sun: ['M12 16a4 4 0 1 0 0-8 4 4 0 0 0 0 8', 'M12 2.5v2.5', 'M12 19v2.5', 'M2.5 12H5', 'M19 12h2.5', 'M5.3 5.3 7 7', 'M17 17l1.7 1.7', 'M18.7 5.3 17 7', 'M7 17l-1.7 1.7'],
} as const;
export type IconName = keyof typeof PATHS;

/** Decorative: the words beside it, or the control's own name, say the same. */
export function Icon({ name, size = 18 }: { name: IconName; size?: number }): JSX.Element {
  return <svg class="icon" viewBox="0 0 24 24" width={size} height={size} aria-hidden="true" focusable="false"
    fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
    {PATHS[name].map(d => <path key={d} d={d} />)}
  </svg>;
}
export function Logo(): JSX.Element {
  return <svg class="logo" viewBox="0 0 24 24" width="24" height="24" aria-hidden="true" focusable="false"><path fill="currentColor" d="M12 1.5 24 23h-6.5L12 13.5 6.5 23H0z" /></svg>;
}
