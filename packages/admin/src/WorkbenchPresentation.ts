// SPDX-License-Identifier: Apache-2.0
import { h, type ComponentChildren } from 'preact';
import { presentationComponents } from '../../ui/src/presentation';

export const workbenchPresentation = presentationComponents<ComponentChildren>(
  (tag, attributes, ...children) => h(tag, attributes, ...children),
);
