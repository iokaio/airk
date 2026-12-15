// SPDX-License-Identifier: Apache-2.0
import type { ProjectDispositionOutcome, ProjectDispositionRequest, WindowScopeSelection } from '../../../contracts-gen/i3';
import { caseReviewComponents } from './caseReview';
import { browserId } from './composeDraft';
import { editorialComponents } from './editorialReview';
import { runReviewComponents } from './runReview';
import { workbenchComponents } from './shell';

type Child<N> = N | string | number | boolean | null | undefined | Child<N>[];
type FieldEvent<K extends keyof HTMLElementTagNameMap> = Event & { currentTarget: HTMLElementTagNameMap[K] };
type Attributes<K extends keyof HTMLElementTagNameMap> = Record<string, unknown> & {
  onInput?(event: FieldEvent<K>): void;
  onChange?(event: FieldEvent<K>): void;
  onSubmit?(event: FieldEvent<K>): void;
};
type Setter<T> = (value: T | ((previous: T) => T)) => void;

interface Hooks {
  useState<T>(initial: T | (() => T)): [T, Setter<T>];
  useState<T>(): [T | undefined, Setter<T | undefined>];
  useRef<T>(initial: T): {current: T};
  useRef<T>(): {current: T | undefined};
  useLayoutEffect(effect: () => void | (() => void), dependencies: readonly unknown[]): void;
}

export type ReviewOperation = (project: string, request: ProjectDispositionRequest) => Promise<ProjectDispositionOutcome>;
type SaveRequest = Extract<ProjectDispositionRequest['request'], { action: 'save' | 'accept_case' }>;
export type SaveAttempt = { current?: {
  content: string; id: string; reading?: boolean; sending?: boolean;
  recovery?: { project: string; index: string; caseReview: boolean };
} };
export const unconfirmedReview = 'AIRK could not confirm the save. Check Records before saving again.';

export interface ReviewHost<N, Project extends {id: string}> {
  h<K extends keyof HTMLElementTagNameMap>(tag: K, attributes: Attributes<K> | null, ...children: Child<N>[]): N;
  fragment(...children: Child<N>[]): N;
  component<P extends object>(view: (props: P) => N, props: P): N;
  hooks: Hooks;
  workbench: Pick<ReturnType<typeof workbenchComponents<N>>, 'Source'> & ReturnType<typeof caseReviewComponents<N>>
    & ReturnType<typeof editorialComponents<N>> & ReturnType<typeof runReviewComponents<N>>;
  admission?(project: Project): string;
  composerIndexes(project: Project): readonly {id: string; name: string}[];
  projectSelection(project: Project, indexes: string[]): WindowScopeSelection;
  projectDisposition: ReviewOperation;
  verifyReviewWrites?: boolean;
  reviewWork?(form: object, pending: boolean): void;
  recordSettingsHref?: string;
  openRecordSettings?(): void;
  openCitation?(index: string, note: string, citation: string): Promise<void>;
  onSessionChange(clear: () => void): () => void;
}

/** Show the settings link only when the service explicitly refused because recording is off. */
export type ReviewFeedback = string | { recordingOff: string };
export function renderReviewFeedback<N, Project extends {id: string}>(
  { h, recordSettingsHref, openRecordSettings }: Pick<ReviewHost<N, Project>, 'h' | 'recordSettingsHref' | 'openRecordSettings'>,
  message: ReviewFeedback, attrs: Record<string, unknown> = {},
): N | undefined {
  if (!message) return;
  if (typeof message === 'string') return h('p', { role: 'status', ...attrs }, message);
  return h('p', { role: 'status', ...attrs }, message.recordingOff, recordSettingsHref
    ? [' ', h('a', { href: recordSettingsHref, target: '_blank', rel: 'noopener' }, 'Record settings')]
    : openRecordSettings ? [' ', h('button', { type: 'button', class: 'wk-link', onClick: openRecordSettings }, 'Record settings')] : null);
}

export function reviewPresentation<N>(element: (tag: string, attrs: Record<string, unknown> | null, ...children: (N | string | null)[]) => N) {
  return {
    Source: workbenchComponents<N>(element).Source,
    ...caseReviewComponents<N>(element),
    ...editorialComponents<N>(element),
    ...runReviewComponents<N>(element),
  };
}

export type MissingReviewInput = { field: string; message: string };
type FocusReviewInput = (button: HTMLButtonElement, field: string) => void;

export function useReviewInputFocus(
  { useLayoutEffect, useRef }: Hooks, attribute: string, editing: boolean, showEditor: () => void, scope = '.wk-review',
): FocusReviewInput {
  const pending = useRef<{ section: Element; field: string }>();
  function focus(section: Element, field: string) {
    section.querySelector<HTMLElement>(`[${attribute}="${CSS.escape(field)}"]:not(:disabled)`)?.focus();
  }

  useLayoutEffect(() => {
    if (!editing || !pending.current) return;
    const { section, field } = pending.current;
    pending.current = undefined;
    focus(section, field);
  }, [editing]);

  return (button, field) => {
    const section = button.closest(scope);
    if (!section) return;
    if (editing) focus(section, field);
    else {
      pending.current = { section, field };
      showEditor();
    }
  };
}

export function reviewMissingInputs<N, Project extends { id: string }>(
  h: ReviewHost<N, Project>['h'], missing: readonly MissingReviewInput[], focus: FocusReviewInput, busy: boolean,
): N | undefined {
  if (missing.length) return h('ul', { 'aria-label': 'Required inputs' },
    missing.map(({ field, message }) => h('li', { key: message },
      h('button', {
        type: 'button', class: 'wk-link', disabled: busy,
        onClick: (event: FieldEvent<'button'>) => focus(event.currentTarget, field),
      }, message))));
}

/** Report work to the host even while the form is hidden on another page. */
export function useReviewWork<N, Project extends { id: string }>(host: ReviewHost<N, Project>, pending: boolean) {
  const key = host.hooks.useRef<object>({});
  host.hooks.useLayoutEffect(() => {
    host.reviewWork?.(key.current, pending);
    return () => host.reviewWork?.(key.current, false);
  }, [pending]);
}

/** Drop owner results and in-flight replies, while leaving fields typed by the reader alone. */
export function useReviewAdmission<N, Project extends { id: string }>(
  host: ReviewHost<N, Project>, project: Project, attempt: SaveAttempt, clear: (unconfirmed: boolean) => void,
) {
  const scope = host.admission?.(project) ?? project.id;
  const previous = host.hooks.useRef(scope);
  host.hooks.useLayoutEffect(() => {
    if (previous.current === scope) return;
    previous.current = scope;
    const unconfirmed = !!attempt.current?.recovery;
    attempt.current = undefined;
    clear(unconfirmed);
  }, [scope]);
}

export const reviewFoldersChanged = 'The folders changed. Check Records in the original folders before saving again.';

/** Retain the request identity only while the owning selection and exact save contents match. */
export function saveProjectReview<N, Project extends {id: string}>(
  host: ReviewHost<N, Project>, project: Project, index: string, request: SaveRequest, attempt: SaveAttempt,
) {
  const indexes = request.action === 'accept_case' ? [index] : host.composerIndexes(project).map(member => member.id);
  const selection = host.projectSelection(project, indexes);
  const content = JSON.stringify([index, selection, request]);
  if (host.verifyReviewWrites && attempt.current?.recovery) throw Error(unconfirmedReview);
  if (attempt.current?.content !== content) attempt.current = { content, id: browserId() };
  const marker = attempt.current;
  const send = () => host.projectDisposition(project.id, { selection, id: marker.id, index_id: index, request });
  if (!host.verifyReviewWrites) return send();
  marker.recovery = { project: project.id, index, caseReview: request.action === 'accept_case' };
  marker.sending = true;
  return Promise.resolve().then(send).then(result => {
    if (['saved', 'case_accepted', 'recording_off', 'case_unavailable', 'missing', 'expired'].includes(result.status)) {
      marker.recovery = undefined;
    }
    if (marker.recovery) throw Error(unconfirmedReview);
    return result;
  }, (error: unknown) => {
    if (error instanceof Error && 'noSave' in error && error.noSave === true) {
      marker.recovery = undefined;
      throw error;
    }
    throw Error(unconfirmedReview);
  }).finally(() => { marker.sending = false; });
}

/** Check only the original address. A recovery press never dispatches a second write. */
export async function checkReviewSave<N, Project extends { id: string }>(
  host: ReviewHost<N, Project>, project: Project, attempt: SaveAttempt,
) {
  const marker = attempt.current, recovery = marker?.recovery;
  if (!marker || !recovery || marker.reading) return;
  if (marker.sending) throw Error('The save is still waiting for its reply. Check Records when it finishes.');
  if (recovery.project !== project.id || !host.composerIndexes(project).some(member => member.id === recovery.index)) {
    throw Error('The original save location is unavailable. Return to that project to check Records.');
  }
  marker.reading = true;
  try {
    const selection = host.projectSelection(project, recovery.caseReview ? [recovery.index] : host.composerIndexes(project).map(member => member.id));
    const result = await host.projectDisposition(project.id, { selection, id: marker.id, index_id: recovery.index,
      request: { action: recovery.caseReview ? 'reopen_case' : 'reopen' } });
    if (!['found', 'case_found', 'missing', 'expired'].includes(result.status)) throw Error(unconfirmedReview);
    marker.recovery = undefined;
    return result;
  } finally {
    marker.reading = false;
  }
}
