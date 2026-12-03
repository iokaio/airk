// SPDX-License-Identifier: Apache-2.0
import { useLayoutEffect, useMemo, useRef, useState } from 'preact/hooks';
import {
  checkEvidenceCitations, continuationOf, EVIDENCE_READS, evidenceRequest,
  type EvidenceOperation, type EvidenceRequest,
} from '../../vscode/src/workbench/evidenceReads';
import type { browserWorkbenchSearch, NativePacket } from './workbenchSearch';
import { WorkbenchExportControls } from './WorkbenchExportControls';
import { currentSession } from './session';
import type { WorkbenchExportPage } from '../../contracts-gen/i3';

export function evidenceExportPages(packets: readonly NativePacket[]): WorkbenchExportPage[] {
  return packets.flatMap(packet => {
    const reply = packet.response;
    return reply.kind === 'ok' ? [{ request: packet.request, response: reply.envelope.result }]
      : reply.kind === 'failed' ? [{ request: packet.request, response: reply.envelope }] : [];
  });
}

type Port = ReturnType<typeof browserWorkbenchSearch>;
type Capture = Awaited<ReturnType<Port['captureEvidence']>>;

export function WorkbenchEvidenceScreen({ port, project }: { port: Port; project: string }) {
  const [tool, setTool] = useState<EvidenceOperation>('airk_search');
  const [args, setArgs] = useState(JSON.stringify(EVIDENCE_READS.airk_search[1], null, 2));
  const [citations, setCitations] = useState('');
  const [capture, setCapture] = useState<Capture>();
  const [index, setIndex] = useState('');
  const [observations, setObservations] = useState<NativePacket[]>([]);
  const [batch, setBatch] = useState<Awaited<ReturnType<typeof checkEvidenceCitations>>>();
  const [next, setNext] = useState<EvidenceRequest>();
  const [busy, setBusy] = useState(false);
  const exportPages = useMemo(() => evidenceExportPages(observations), [observations]);
  const [error, setError] = useState('');
  const epoch = useRef(0);
  const bookmark = useRef({ port, project });
  const liveCapture = useRef<Capture>();

  function clearScope() {
    epoch.current++;
    liveCapture.current = undefined;
    setCapture(undefined);
    setNext(undefined);
    setObservations([]);
    setBatch(undefined);
    setError('');
    setBusy(false);
  }

  useLayoutEffect(() => {
    const changedBookmark = bookmark.current.port !== port || bookmark.current.project !== project;
    bookmark.current = { port, project };
    clearScope();
    if (changedBookmark && index) {
      setIndex('');
      return;
    }
    const ticket = epoch.current;
    const session = currentSession();
    const isCurrent = () => ticket === epoch.current && session === currentSession();
    const check = () => {
      if (!isCurrent()) throw Error('The project evidence view has changed.');
    };
    void port.captureEvidence(check).then(value => {
      if (isCurrent()) {
        liveCapture.current = value;
        setCapture(value);
      }
    }, cause => {
      if (isCurrent()) setError(cause instanceof Error ? cause.message : String(cause));
    });
    return () => { epoch.current++; liveCapture.current = undefined; };
  }, [port, project, index]);

  async function run(action: 'read' | 'continue' | 'check') {
    if (busy || !capture || capture !== liveCapture.current) return;
    const ticket = ++epoch.current;
    const session = currentSession();
    const isCurrent = () => ticket === epoch.current && session === currentSession();
    const current = () => {
      if (!isCurrent()) throw Error('The project evidence view has changed.');
    };
    const continuation = next;
    const retain = (observation: NativePacket) => {
      current();
      setObservations(prior => [...prior, observation]);
    };
    setBusy(true);
    setError('');
    setNext(undefined);
    if (action !== 'continue') {
      setBatch(undefined);
      setObservations([]);
    }
    try {

      const select = (input: EvidenceRequest): EvidenceRequest => index
        ? { ...input, arguments: { ...input.arguments, index_ids: [index] } } : input;
      if (action === 'check') {
        const report = await checkEvidenceCitations(citations, input => capture.read(select(input), current, retain));
        current();
        setBatch(report);
        return;
      }
      const input = action === 'continue' ? continuation : evidenceRequest(tool, JSON.parse(args));
      if (!input) throw Error('Choose an evidence operation and enter its native arguments as a JSON object.');
      const requested = action === 'continue' ? input : select(input);
      const result = await capture.read(requested, current, retain);
      current();
      const cursor = continuationOf(result.payload);
      if (cursor) setNext({ ...requested, arguments: { ...requested.arguments, cursor } });
    } catch (cause) {
      if (isCurrent()) setError(cause instanceof Error ? cause.message : String(cause));
    } finally {
      if (isCurrent()) setBusy(false);
    }
  }

  return <section aria-label="Project evidence">
    <h2>Evidence</h2>
    <label>Originating index
      <select value={index} disabled={!capture} onChange={event => {
        const selected = event.currentTarget.value;
        if (selected !== index) {
          clearScope();
          setIndex(selected);
        }
      }}>
        <option value="">All project indexes</option>
        {capture?.indexes.map(item => <option key={item.id} value={item.id}>{item.name}</option>)}
      </select>
    </label>
    <form onSubmit={event => { event.preventDefault(); void run('read'); }}>
      <label>Read operation
        <select value={tool} onChange={event => {
          const chosen = event.currentTarget.value as EvidenceOperation;
          setTool(chosen);
          setArgs(JSON.stringify(EVIDENCE_READS[chosen][1], null, 2));
        }}>
          {Object.entries(EVIDENCE_READS).map(([value, [label]]) => <option value={value} key={value}>{label}</option>)}
        </select>
      </label>
      <label>Native arguments <textarea rows={8} value={args} onInput={event => setArgs(event.currentTarget.value)} /></label>
      {tool === 'airk_references' && <p>Exact-case textual matches include comments and strings.</p>}
      {tool === 'airk_relationships' && <p>Use incoming or outgoing for the native direction.</p>}
      <button disabled={busy || !capture} type="submit">Read project evidence</button>
    </form>
    <form onSubmit={event => { event.preventDefault(); void run('check'); }}>
      <label>Report text or reviewed citation JSON
        <textarea rows={4} maxLength={65536} value={citations} onInput={event => setCitations(event.currentTarget.value)} />
      </label>
      <button disabled={busy || !capture} type="submit">Check citations</button>
    </form>
    {busy && <p role="status">Reading evidence…</p>}
    {error && <p role="alert">{error}</p>}
    {batch?.limited && <p>Some citations exceeded the batch limit. Their statuses are included with the observations.</p>}
    {batch && <ul>{batch.checks.map(check => <li key={check.citation.text}>
      <code>{check.citation.text}</code> · {check.members.map(member => member.index_id + ': ' + member.state).join(', ') || check.status}
    </li>)}</ul>}
    {observations.map((value, position) => <details key={position}>
      <summary>Native read {position + 1} · complete request and result</summary>
      <pre>{JSON.stringify(value, null, 2)}</pre>
    </details>)}
    {next && <button type="button" disabled={busy} onClick={() => void run('continue')}>Load next native page</button>}
    {exportPages.length > 0 && <WorkbenchExportControls project={project} kind="evidence" pages={exportPages} />}
  </section>;
}
