// SPDX-License-Identifier: Apache-2.0
import { useState } from 'preact/hooks';
import type { WorkbenchAgentFailure } from '../../contracts-gen/i3';

/** Decision 81 recovery. Renders the structured steps and display-only command
 * from the native failure; without steps, the recovery text alone. The command
 * belongs to the first step and is copied exactly; Workbench never runs it. */
export function AgentRecovery({ failure }: { failure: WorkbenchAgentFailure }) {
  const [notice, setNotice] = useState('');
  const steps = failure.steps ?? [];
  if (!steps.length) return <p>{failure.recovery}</p>;
  const command = failure.command;
  const copy = async () => {
    if (command == null) return;
    try {
      if (!navigator.clipboard?.writeText) throw new Error('Clipboard access is unavailable. Select and copy the command.');
      await navigator.clipboard.writeText(command);
      setNotice('Copied the command.');
    } catch (error) {
      setNotice(error instanceof Error ? error.message : String(error));
    }
  };
  return <div class="wb-agent-recovery">
    <ol aria-label="Steps">
      {steps.map((step, index) => <li key={index}>
        <span>{step}</span>
        {index === 0 && command != null ? <div class="wb-agent-command">
          <code>{command}</code>
          <button type="button" class="small" onClick={() => void copy()}>Copy</button>
        </div> : null}
      </li>)}
    </ol>
    {notice ? <p role="status">{notice}</p> : null}
  </div>;
}
