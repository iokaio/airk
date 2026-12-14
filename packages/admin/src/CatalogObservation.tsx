// SPDX-License-Identifier: Apache-2.0
import { h, type JSX } from 'preact';
import { useRef, useState } from 'preact/hooks';
import { presentationComponents } from '../../ui/src/presentation';
import { useCall, type CallState } from './render';
import { completeEvidenceMarkdown } from './evidenceExports';
import type { Operation } from './operations';

const ui = presentationComponents<JSX.Element>(h);

// The form can be edited while the response is in flight. Export the request
// submitted to useCall, which displays only its most recent response.
export function useObservedInput(run: ReturnType<typeof useCall>[1]) {
  const input = useRef<unknown>(undefined);
  function observe(operation: Operation, body: unknown) {
    input.current = body;
    return run(operation, body);
  }
  return [observe, input.current] as const;
}

export function useCatalogCall(invoke?: Parameters<typeof useCall>[0]) {
  const [state, run] = useCall(invoke);
  return [state, ...useObservedInput(run)] as const;
}

export function CatalogObservation({ state, input, label, extraActions }: {
  state: CallState;
  input: unknown;
  label: string;
  extraActions?: JSX.Element;
}) {
  const [notice, setNotice] = useState<{ observation: CallState; failed: boolean }>();
  const current = useRef(state);
  current.current = state;
  if (state.phase !== 'done' || input === undefined) return null;
  const record = { operation: state.operation, observation: label, observedAt: state.at, input, output: state.result };
  const name = 'airk-' + state.operation;
  const markdown = () => completeEvidenceMarkdown({ operation: state.operation, observation: label, output: state.result }, input);
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(markdown());
      if (current.current === state) setNotice({ observation: state, failed: false });
    } catch {
      if (current.current === state) setNotice({ observation: state, failed: true });
    }
  };
  const save = () => {
    const url = URL.createObjectURL(new Blob([markdown()], { type: 'text/markdown' }));
    const anchor = document.createElement('a');
    anchor.href = url;
    anchor.download = name + '.md';
    anchor.rel = 'noopener noreferrer';
    anchor.click();
    window.setTimeout(() => URL.revokeObjectURL(url), 0);
  };
  const details = {
    filename: name + '.json',
    value: record,
    extraActions: <>
      <button type="button" onClick={() => void copy()}>Copy Markdown</button>
      <button type="button" onClick={save}>Export Markdown</button>
      {extraActions}
      {notice?.observation === state && (notice.failed ?
        <p role="alert">Could not copy the observation. Choose Export Markdown to save it.</p>
        : <p role="status">Copied the observation.</p>)}
    </>,
  };
  return ui.TechnicalDetails(details);
}
