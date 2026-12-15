// SPDX-License-Identifier: Apache-2.0
import { Fragment, h, type ComponentChildren, type JSX } from 'preact';
import { useLayoutEffect, useRef, useState } from 'preact/hooks';
import type { ProjectDispositionOutcome, ProjectDispositionRequest } from '../../contracts-gen/i3';
import { confirmedDisposition } from '../../ui/src/workbench/disposition';
import { reviewPresentation, type ReviewHost } from '../../ui/src/workbench/reviewHost';
import { callProject } from './api';
import { browserResult, composerIndexes, projectSelection } from './projectSpace';
import type { KnownSpace } from './recordBrowser';
import { recordScope } from './recordReads';
import { onSessionChange } from './session';
import { RECORD_SETTINGS } from './browserRoutes';

export async function projectDisposition(project: string, request: ProjectDispositionRequest, call = callProject) {
  const reply = browserResult(await call(project, 'workbench.record.disposition', request)) as ProjectDispositionOutcome;
  return confirmedDisposition(project, request, reply);
}

const element = (tag: string, attrs: Record<string, unknown> | null, ...children: ComponentChildren[]) => h(tag, attrs, ...children);
export const reviewHost: ReviewHost<JSX.Element, KnownSpace> = {
  h: element,
  fragment: (...children) => h(Fragment, null, ...children),
  component: (view, props) => h(view, props),
  hooks: {useLayoutEffect, useRef, useState},
  workbench: reviewPresentation<JSX.Element>(element),
  admission: recordScope, composerIndexes, projectSelection, projectDisposition, onSessionChange, verifyReviewWrites: true,
  recordSettingsHref: RECORD_SETTINGS,
};
