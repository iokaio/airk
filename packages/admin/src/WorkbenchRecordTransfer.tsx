// SPDX-License-Identifier: Apache-2.0
import type { JSX } from 'preact';

export function WorkbenchRecordTransfer(): JSX.Element {
  return <section aria-label="Record transfer">
    <h2>Record transfer</h2>
    <p>Export and import records from the CLI (<code>airkctl records export</code> or <code>import</code>) or VS Code.</p>
  </section>;
}
