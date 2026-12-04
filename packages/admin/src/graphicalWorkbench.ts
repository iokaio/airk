// SPDX-License-Identifier: Apache-2.0
import { h, type ComponentChildren } from 'preact';
import { editorialComponents } from '../../ui/src/workbench/editorialReview';
import { roleReviewComponents } from '../../ui/src/workbench/roleReview';
import { workbenchComponents } from '../../ui/src/workbench/shell';

const element = (tag: string, attributes: Record<string, unknown> | null, ...children: ComponentChildren[]) =>
  h(tag, attributes, ...children);
export const workbench = { ...workbenchComponents<ComponentChildren>(element), ...roleReviewComponents<ComponentChildren>(element), ...editorialComponents<ComponentChildren>(element) };
