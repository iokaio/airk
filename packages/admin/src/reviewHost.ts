// SPDX-License-Identifier: Apache-2.0
import { Fragment, h, type ComponentChildren, type JSX } from 'preact';
import { useLayoutEffect, useRef, useState } from 'preact/hooks';
import type { ProjectDispositionOutcome, ProjectDispositionRequest } from '../../contracts-gen/i3';
import { confirmedDisposition } from '../../ui/src/workbench/disposition';
import { reviewPresentation, type ReviewHost } from '../../ui/src/workbench/reviewHost';
import { callProject } from './api';
import { selectionCall } from './projectScope';
import { browserResult, composerIndexes, projectSelection } from './projectSpace';
import type { KnownSpace } from './recordBrowser';
import { recordScope } from './recordReads';
import { onSessionChange } from './session';
import { RECORD_SETTINGS } from './browserRoutes';

const writes = (action: string) => action === 'save' || action === 'accept_case';
export async function projectDisposition(project: string, request: ProjectDispositionRequest, call = callProject) {
  const { selection, reply } = await selectionCall(request.selection, selection =>
    call(project, 'workbench.record.disposition', { ...request, selection }), writes(request.request.action) ? 'write' : 'read');
  return confirmedDisposition(project, { ...request, selection }, browserResult(reply) as ProjectDispositionOutcome);
}

const unsettled = new Map<object, number>(), watchers = new Set<() => void>();
/** Tells how many saves of the open review forms still need Check Records, now and whenever that changes. */
export function watchUnsettledSaves(watch: (saves: number) => void): () => void {
  const tell = () => watch([...unsettled.values()].reduce((sum, saves) => sum + saves, 0));
  watchers.add(tell);
  tell();
  return () => { watchers.delete(tell); };
}
const reviewWork = (form: object, _pending: boolean, saves: number) => {
  if (saves) unsettled.set(form, saves);
  else unsettled.delete(form);
  for (const tell of [...watchers]) tell();
};

const element = (tag: string, attrs: Record<string, unknown> | null, ...children: ComponentChildren[]) => h(tag, attrs, ...children);
export const reviewHost: ReviewHost<JSX.Element, KnownSpace> = {
  h: element,
  fragment: (...children) => h(Fragment, null, ...children),
  component: (view, props) => h(view, props),
  hooks: {useLayoutEffect, useRef, useState},
  workbench: reviewPresentation<JSX.Element>(element),
  admission: recordScope, composerIndexes, projectSelection, projectDisposition, onSessionChange, reviewWork, verifyReviewWrites: true,
  recordSettingsHref: RECORD_SETTINGS,
};
