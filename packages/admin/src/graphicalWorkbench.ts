// SPDX-License-Identifier: Apache-2.0
import { h, type ComponentChildren } from 'preact';
import { runReviewComponents } from '../../ui/src/workbench/runReview';
import { caseReviewComponents } from '../../ui/src/workbench/caseReview';
import { editorialComponents } from '../../ui/src/workbench/editorialReview';
import { roleSurfaceComponents } from '../../ui/src/workbench/roleSurface';
import { roleReviewComponents } from '../../ui/src/workbench/roleReview';
import { conversationComponents } from '../../ui/src/workbench/conversation';
import { workbenchComponents } from '../../ui/src/workbench/shell';
import { searchPageComponents } from '../../ui/src/workbench/searchPage';

const element = (tag: string, attributes: Record<string, unknown> | null, ...children: ComponentChildren[]) =>
  h(tag, attributes, ...children);
export const workbench = { ...caseReviewComponents<ComponentChildren>(element), ...workbenchComponents<ComponentChildren>(element), ...roleReviewComponents<ComponentChildren>(element), ...roleSurfaceComponents<ComponentChildren>(element), ...editorialComponents<ComponentChildren>(element), ...runReviewComponents<ComponentChildren>(element), ...searchPageComponents<ComponentChildren>(element), ...conversationComponents<ComponentChildren>(element) };
