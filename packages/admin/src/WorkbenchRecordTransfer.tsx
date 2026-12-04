// SPDX-License-Identifier: Apache-2.0
import type { JSX } from 'preact';

export function WorkbenchRecordTransfer(): JSX.Element {
  return <section aria-label="Record transfer">
    <h2>Record transfer</h2>
    <p>Export and import records using <code>airk records owner</code> in the client or Run Workbench Record Request in VS Code.</p>
    <p>Portable v2 bundles cover one index. Bulk export counts a note that cites several indexes as an outside-scope omission. To inspect that note, reopen it in its project on this workstation.</p>
  </section>;
}
