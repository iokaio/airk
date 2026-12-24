// SPDX-License-Identifier: Apache-2.0
// Line icons as plain vector paths, 24 by 24. They take the text colour.
import type { ElementFactory } from './view';

const PATHS = {
  code: ['M8.5 7 4 12l4.5 5', 'M15.5 7 20 12l-4.5 5', 'M13.5 5l-3 14'],
  sheet: ['M4 5h16v14H4z', 'M4 9.5h16', 'M4 14.3h16', 'M9.5 5v14'],
  document: ['M6 3.5h8l4 4v13H6z', 'M14 3.5v4h4', 'M9 12h6', 'M9 15.5h6'],
  slide: ['M4 5h16v11H4z', 'M12 16v4', 'M8.5 20h7'],
  test: ['M9.5 4h5', 'M10.5 4v6L5 19.5h14L13.5 10V4', 'M8 15h8'],
  branch: ['M7 8.5v7', 'M17 8.5c0 4-4 3.5-8 5', 'M7 8.5a2.3 2.3 0 1 0 0-4.6 2.3 2.3 0 0 0 0 4.6', 'M17 8.5a2.3 2.3 0 1 0 0-4.6 2.3 2.3 0 0 0 0 4.6', 'M7 20.1a2.3 2.3 0 1 0 0-4.6 2.3 2.3 0 0 0 0 4.6'],
  config: ['M5 7h14', 'M5 12h14', 'M5 17h14', 'M9 5v4', 'M15 10v4', 'M11 15v4'],
  file: ['M6 3.5h8l4 4v13H6z', 'M14 3.5v4h4'],
  folder: ['M3.5 6h6l2 2.5h9V18.5h-17z'],
  group: ['M4.5 4.5h6v6h-6z', 'M13.5 4.5h6v6h-6z', 'M4.5 13.5h6v6h-6z', 'M13.5 13.5h6v6h-6z'],
  search: ['M10.5 17a6.5 6.5 0 1 0 0-13 6.5 6.5 0 0 0 0 13', 'M15.5 15.5 20.5 20.5'],
  close: ['M6 6l12 12', 'M18 6 6 18'],
  check: ['M5 12.5l4.5 4.5L19 7.5'],
  copy: ['M9 9h11v11H9z', 'M15 9V4H4v11h5'],
  refresh: ['M19 12a7 7 0 1 1-2-4.9', 'M19.5 4v4.5H15'],
  filter: ['M4 7h16', 'M7 12h10', 'M10 17h4'],
  warning: ['M12 4.5 21 19.5H3z', 'M12 10v4.5', 'M12 17v.1'],
  open: ['M10 5H5v14h14v-5', 'M14 4h6v6', 'M20 4l-9 9'],
  plus: ['M12 5v14', 'M5 12h14'],
  chevron: ['M7 10l5 5 5-5'],
  back: ['M19 12H5', 'M10.5 6.5 5 12l5.5 5.5'],
  arrow: ['M4 12h15', 'M14 7l5 5-5 5'],
  clock: ['M12 20.5a8.5 8.5 0 1 0 0-17 8.5 8.5 0 0 0 0 17', 'M12 7.5V12l3 2'],
  info: ['M12 20.5a8.5 8.5 0 1 0 0-17 8.5 8.5 0 0 0 0 17', 'M12 11v5', 'M12 8v.1'],
} as const;
export type IconName = keyof typeof PATHS;

/** Decorative: the text beside it, or the button's accessible name, says the same. */
export const icon = <N>(h: ElementFactory<N>, name: IconName, size = 18): N => h('svg', {
  class: `ev-icon ev-icon-${name}`, viewBox: '0 0 24 24', width: size, height: size, 'aria-hidden': 'true', focusable: 'false',
  fill: 'none', stroke: 'currentColor', 'stroke-width': 1.8, 'stroke-linecap': 'round', 'stroke-linejoin': 'round',
}, ...PATHS[name].map(d => h('path', { d })));
