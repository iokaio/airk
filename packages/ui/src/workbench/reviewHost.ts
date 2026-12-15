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
/** The last save into one folder of a project. While it is `open`, nobody knows whether the record exists. */
interface SaveMarker {
  readonly project: string; readonly index: string; readonly content: string; readonly id: string; readonly caseReview: boolean;
  open?: boolean; reading?: boolean; sending?: boolean;
}
/** One marker for each folder that this form saved into, so that a save into another folder leaves the others alone. */
export type SaveAttempt = { current?: readonly SaveMarker[]; changed?(): void };
/** The saves that still wait for an answer or for a check of Records, also in folders that the project does not have now. */
export const unsettledSaves = (attempt: SaveAttempt): number => attempt.current?.filter(marker => marker.open).length ?? 0;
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
  reviewWork?(form: object, pending: boolean, unsettled: number): void;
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
export function useReviewWork<N, Project extends { id: string }>(host: ReviewHost<N, Project>, attempt: SaveAttempt, drafted: boolean) {
  const key = host.hooks.useRef<object>({}), saves = unsettledSaves(attempt), pending = drafted || saves > 0;
  host.hooks.useLayoutEffect(() => {
    host.reviewWork?.(key.current, pending, saves);
    return () => host.reviewWork?.(key.current, false, 0);
  }, [pending, saves]);
}

/** Retire the displayed results when admission changes. An unsettled write keeps its original address. */
export function useReviewAdmission<N, Project extends { id: string }>(
  host: ReviewHost<N, Project>, project: Project, attempt: SaveAttempt, clear: () => void,
) {
  const scope = host.admission?.(project) ?? project.id;
  const previous = host.hooks.useRef(scope);
  const [, refresh] = host.hooks.useState(0);
  host.hooks.useLayoutEffect(() => {
    attempt.changed = () => refresh(version => version + 1);
    return () => { attempt.changed = undefined; };
  }, [attempt]);
  host.hooks.useLayoutEffect(() => {
    if (previous.current === scope) return;
    previous.current = scope;
    attempt.current = attempt.current?.filter(marker => marker.open);
    clear();
  }, [scope]);
}

/**
 * What the save button does for the chosen folder. Its own unsettled save is checked first. One in another folder of the
 * project that can be read comes before a new save. One in a folder that left waits for it, and stops no other folder.
 */
export function reviewSaveAction<N, Project extends { id: string }>(
  host: ReviewHost<N, Project>, project: Project, index: string, attempt: SaveAttempt,
): { check: boolean; disabled: boolean; notice: string; marker?: SaveMarker } {
  const open = attempt.current?.filter(marker => marker.open) ?? [];
  if (!open.length) return { check: false, disabled: false, notice: '' };
  const members = host.composerIndexes(project);
  const here = open.filter(marker => marker.project === project.id);
  const available = here.filter(marker => members.some(member => member.id === marker.index));
  const own = available.find(marker => marker.index === index) ?? available[0];
  if (own) return { check: true, disabled: !!(own.sending || own.reading), marker: own,
    notice: own.sending ? 'Waiting for the save reply.' : unconfirmedReview };
  const replacement = here.length === open.length && members.some(member => member.id === index);
  return { check: !replacement, disabled: !replacement,
    notice: 'The folder where the save went is not in this project now. Check Records works when it returns.' };
}

/** Retain the request identity only while the owning selection and exact save contents match. */
export function saveProjectReview<N, Project extends {id: string}>(
  host: ReviewHost<N, Project>, project: Project, index: string, request: SaveRequest, attempt: SaveAttempt,
) {
  const indexes = request.action === 'accept_case' ? [index] : host.composerIndexes(project).map(member => member.id);
  const selection = host.projectSelection(project, indexes);
  const content = JSON.stringify([index, selection, request]);
  if (host.verifyReviewWrites) {
    const action = reviewSaveAction(host, project, index, attempt);
    if (action.check || action.disabled) throw Error(action.notice);
  }
  const others = attempt.current?.filter(other => other.project !== project.id || other.index !== index) ?? [];
  const marker = attempt.current?.find(other => !others.includes(other) && other.content === content)
    ?? { project: project.id, index, content, id: browserId(), caseReview: request.action === 'accept_case' };
  attempt.current = [...others, marker];
  const send = () => host.projectDisposition(project.id, { selection, id: marker.id, index_id: index, request });
  if (!host.verifyReviewWrites) return send();
  marker.open = marker.sending = true;
  return Promise.resolve().then(send).then(result => {
    if (['saved', 'case_accepted', 'recording_off', 'case_unavailable', 'missing', 'expired'].includes(result.status)) marker.open = false;
    if (marker.open) throw Error(unconfirmedReview);
    return result;
  }, (error: unknown) => {
    if (error instanceof Error && 'noSave' in error && error.noSave === true) {
      marker.open = false;
      throw error;
    }
    throw Error(unconfirmedReview);
  }).finally(() => {
    marker.sending = false;
    if (attempt.current?.includes(marker)) attempt.changed?.();
  });
}

/** Check only the original address. A recovery press never dispatches a second write. `index` is where it went. */
export async function checkReviewSave<N, Project extends { id: string }>(
  host: ReviewHost<N, Project>, project: Project, chosen: string, attempt: SaveAttempt,
) {
  const { marker, check, notice } = reviewSaveAction(host, project, chosen, attempt);
  if (!marker) {
    if (check) throw Error(notice);
    return;
  }
  if (marker.reading) return;
  if (marker.sending) throw Error('The save is still waiting for its reply. Check Records when it finishes.');
  const { id, index, caseReview } = marker;
  marker.reading = true;
  try {
    const selection = host.projectSelection(project, caseReview ? [index] : host.composerIndexes(project).map(member => member.id));
    const result = await host.projectDisposition(project.id, { selection, id, index_id: index,
      request: { action: caseReview ? 'reopen_case' : 'reopen' } });
    if (!['found', 'case_found', 'missing', 'expired'].includes(result.status)) throw Error(unconfirmedReview);
    marker.open = false;
    return { index, result };
  } finally {
    marker.reading = false;
    if (attempt.current?.includes(marker)) attempt.changed?.();
  }
}
