// SPDX-License-Identifier: Apache-2.0
// Written by scripts/build-views.cjs: the script and the style sheet of each view.
import type { ViewName } from './protocol';
export const views: Readonly<Record<ViewName, { readonly script: string; readonly style: string }>>;
