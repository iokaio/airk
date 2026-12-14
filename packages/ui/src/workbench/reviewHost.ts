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
export type SaveAttempt = {current?: {content: string; id: string}};
type SaveRequest = Extract<ProjectDispositionRequest['request'], {action: 'save'}>;

export interface ReviewHost<N, Project extends {id: string}> {
  h<K extends keyof HTMLElementTagNameMap>(tag: K, attributes: Attributes<K> | null, ...children: Child<N>[]): N;
  fragment(...children: Child<N>[]): N;
  component<P extends object>(view: (props: P) => N, props: P): N;
  hooks: Hooks;
  workbench: Pick<ReturnType<typeof workbenchComponents<N>>, 'Source'> & ReturnType<typeof caseReviewComponents<N>>
    & ReturnType<typeof editorialComponents<N>> & ReturnType<typeof runReviewComponents<N>>;
  composerIndexes(project: Project): readonly {id: string; name: string}[];
  projectSelection(project: Project, indexes: string[]): WindowScopeSelection;
  projectDisposition: ReviewOperation;
  openCitation?(index: string, note: string, citation: string): Promise<void>;
  onSessionChange(clear: () => void): () => void;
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
  { useLayoutEffect, useRef }: Hooks, attribute: string, editing: boolean, showEditor: () => void,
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
    const section = button.closest('.wk-review');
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

/** Retain the request identity only while the owning selection and exact save contents match. */
export function saveProjectReview<N, Project extends {id: string}>(
  host: ReviewHost<N, Project>, project: Project, index: string, request: SaveRequest, attempt: SaveAttempt,
) {
  const selection = host.projectSelection(project, host.composerIndexes(project).map(member => member.id));
  const content = JSON.stringify([index, selection, request]);
  if (attempt.current?.content !== content) attempt.current = {content, id: browserId()};
  return host.projectDisposition(project.id, {selection, id: attempt.current.id, index_id: index, request});
}
