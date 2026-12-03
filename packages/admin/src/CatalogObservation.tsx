// SPDX-License-Identifier: Apache-2.0
import { useRef, useState } from 'preact/hooks';
import { useCall, JsonBlock, type CallState } from './render';
import { completeEvidenceMarkdown } from './evidenceExports';
import type { Operation } from './operations';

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

export function useCatalogCall() {
  const [state, run] = useCall();
  return [state, ...useObservedInput(run)] as const;
}

export function CatalogObservation({ state, input, label }: { state: CallState; input: unknown; label: string }) {
  const [error, setError] = useState('');
  if (state.phase !== 'done' || input === undefined) return null;
  const record = { operation: state.operation, observation: label, input, output: state.result };
  const name = 'airk-' + state.operation;
  const markdown = () => completeEvidenceMarkdown({ operation: state.operation, observation: label, output: state.result }, input);
  const copy = async () => {
    try { await navigator.clipboard.writeText(markdown()); setError(''); }
    catch { setError('Clipboard access failed. Use Download Markdown to save the observation.'); }
  };
  const save = () => {
    const url = URL.createObjectURL(new Blob([markdown()], { type: 'text/markdown' }));
    const anchor = document.createElement('a');
    anchor.href = url; anchor.download = name + '.md'; anchor.click();
    window.setTimeout(() => URL.revokeObjectURL(url), 0);
  };
  return <details>
    <summary>{label} with original request and response</summary>
    <JsonBlock name={name + '.json'} value={record} />
    <button type="button" onClick={() => void copy()}>Copy Markdown</button>
    <button type="button" onClick={save}>Download Markdown</button>
    {error && <p role="alert">{error}</p>}
  </details>;
}
