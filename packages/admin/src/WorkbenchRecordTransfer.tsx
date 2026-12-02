// SPDX-License-Identifier: Apache-2.0
import type { JSX } from 'preact';
import { useEffect, useRef, useState } from 'preact/hooks';
import { fields, string } from '../../ui/src/workbench/search';
import type { browserWorkbenchSearch } from './workbenchSearch';

const classes = [
  ['brief', 'Briefs'], ['decision', 'Decisions'], ['selected_evidence', 'Selected evidence'],
  ['change_report', 'Change reports'], ['review_note', 'Review notes'],
] as const;

export function WorkbenchRecordTransfer(props: { port: ReturnType<typeof browserWorkbenchSearch> }): JSX.Element {
  const [indexes, setIndexes] = useState<Awaited<ReturnType<typeof props.port.recordIndexes>>>([]);
  const [index, setIndex] = useState('');
  const [recordClass, setRecordClass] = useState<string>('brief');
  const [rows, setRows] = useState<Awaited<ReturnType<typeof props.port.recordPreview>>>();
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState('');
  const serial = useRef(0);
  useEffect(() => () => { serial.current++; }, []);

  const attempt = async (action: (check: () => void) => Promise<void>) => {
    const token = ++serial.current;
    const check = () => { if (token !== serial.current) throw Error('The record request was superseded.'); };
    setProblem('');
    setBusy(true);
    try { await action(check); }
    catch (error) { if (token === serial.current) setProblem(error instanceof Error ? error.message : 'Record request failed.'); }
    finally { if (token === serial.current) setBusy(false); }
  };
  const change = () => { setRows(undefined); setProblem(''); };

  return <section aria-label="Saved record export">
    <h2>Export saved records</h2>
    {!indexes.length ? <button type="button" disabled={busy} onClick={() => void attempt(async check => {
      const options = await props.port.recordIndexes(check);
      check();
      setIndexes(options);
      setIndex(options[0]?.id ?? '');
      if (!options.length) setProblem('No readable indexes are available.');
    })}>Choose an index</button> : <form onSubmit={event => {
      event.preventDefault();
      if (!index || busy) return;
      setRows(undefined);
      void attempt(async check => {
        const preview = await props.port.recordPreview(index, recordClass, check);
        check();
        setRows(preview);
      });
    }}>
      <label>Index <select disabled={busy} value={index} onChange={event => { change(); setIndex(event.currentTarget.value); }}>
        {indexes.map(item => <option key={item.id} value={item.id}>{item.name}</option>)}
      </select></label>
      <label>Class <select disabled={busy} value={recordClass} onChange={event => { change(); setRecordClass(event.currentTarget.value); }}>
        {classes.map(([key, label]) => <option key={key} value={key}>{label}</option>)}
      </select></label>
      <button type="submit" disabled={busy}>Preview titles</button>
    </form>}
    {busy ? <p role="status">Reading saved records…</p> : null}
    {problem ? <p role="alert" class="error">{problem}</p> : null}
    {rows ? rows.items.length ? <ul>
      {rows.items.map(item => <li key={item.id}>
        <strong>{item.title}</strong>{item.status ? <span> · {item.status}</span> : null}
        {item.owner ? <span> · {item.owner}</span> : null}
        {item.citations.length ? <details><summary>Citations</summary><ul>{item.citations.map((value, ordinal) => {
          const citation = fields(value), location = fields(citation.locator);
          return <li key={ordinal}>{string(citation.class).replaceAll('_', ' ')} <code>{string(citation.id)}</code>
            {location.source_relative_path ? <> · <code>{string(location.source_relative_path)}</code></> : null}
            {location.publication ? <> · <code>{string(location.publication)}</code></> : null}</li>;
        })}</ul></details> : null}
        {item.source ? <p><code>{string(fields(item.source).source_relative_path)}</code></p> : null}
        <button type="button" class="secondary" disabled={busy} onClick={() => void attempt(async check => {
          const bundle = await props.port.recordExport(rows, item, check);
          check();
          const url = URL.createObjectURL(new Blob([bundle], { type: 'application/json' }));
          try {
            const link = document.createElement('a');
            link.href = url;
            link.download = `airk-${item.id}.workbench.json`;
            link.click();
          } finally { setTimeout(() => URL.revokeObjectURL(url), 0); }
        })}>Download this record</button>
      </li>)}
    </ul> : <p>No retained records in this class.</p> : null}
  </section>;
}
