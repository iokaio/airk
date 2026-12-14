// SPDX-License-Identifier: Apache-2.0
import { useEffect, useRef, useState } from 'preact/hooks';
import type { BrowserFeedbackRequest, BrowserFeedbackResult, WorkbenchFeedbackKind } from '../../contracts-gen/i3';
import { callProject } from './api';
import { browserResult } from './projectSpace';
import { isIncarnation } from './operations';
import { helperCommand } from '../../ui/src/workbench/composeDraft';
import { CopyButton } from './agents';

type Form = Extract<BrowserFeedbackResult, { status: 'form' }>;
type Preview = Extract<BrowserFeedbackResult, { status: 'prepared' }>;
type Receipt = Extract<BrowserFeedbackResult, { status: 'finished' }>;

const messages: Record<string, string> = {
  feedback_redacted: 'Edit the fields listed below and preview again.',
  feedback_field_invalid: 'Check required fields, text size and unsupported characters.',
  feedback_review_stale: 'This review expired or was replaced. Open the form again.',
  feedback_review_busy: 'Another confirmation is in progress in the helper console.',
  feedback_interactive_required: 'Reopen the local Workbench for this project and confirm the issue in its terminal.',
  feedback_outcome_unknown: 'AIRK could not confirm that the issue was posted. Check the tracker before trying again.',
  feedback_request_unconfirmed: 'AIRK could not confirm that the request reached the helper. Check the status before trying again.',
  feedback_cancelled: 'You cancelled submission in the helper console.',
  gh_signed_out: 'Sign in to GitHub CLI in your terminal before preparing another review.',
  gh_missing: 'GitHub CLI was unavailable in the project helper.',
  posted: 'The public issue was posted.',
  workbench_helper_unavailable: 'Open the local Workbench for this project to review and post an issue.',
};

export function BrowserFeedback({ project }: { project: string }) {
  const [form, setForm] = useState<Form>();
  const [kind, setKind] = useState<WorkbenchFeedbackKind>();
  const [title, setTitle] = useState('');
  const [values, setValues] = useState<string[]>([]);
  const [diagnostics, setDiagnostics] = useState(false);
  const [preview, setPreview] = useState<Preview>();
  const [receipt, setReceipt] = useState<Receipt>();
  const [copyMessage, setCopyMessage] = useState('');
  const [submitted, setSubmitted] = useState(false);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState('');
  const sequence = useRef(0), inFlight = useRef(false), sent = useRef(false);
  useEffect(() => () => { sequence.current++; }, [project]);
  const report = form?.report_types.find(item => item.kind === kind);

  function clearReview() {
    sequence.current++;
    setPreview(undefined);
    setReceipt(undefined);
    setCopyMessage('');
    sent.current = false;
    setSubmitted(false);
    setProblem('');
    inFlight.current = false;
    setBusy(false);
  }

  async function run(request: BrowserFeedbackRequest) {
    if (inFlight.current || (request.action === 'request_review' && sent.current)) return;
    if (request.action === 'request_review') {
      sent.current = true;
      setSubmitted(true);
    }
    const token = ++sequence.current;
    inFlight.current = true;
    setBusy(true);
    setProblem('');
    try {
      const response = await callProject(project, 'workbench.feedback', request);
      if (sequence.current !== token) return;
      if (request.action === 'request_review' && response.kind === 'failed'
          && ['feedback_interactive_required', 'feedback_redacted', 'feedback_review_busy', 'feedback_review_stale']
            .includes(response.envelope.error.code)) {
        setSubmitted(false);
        setPreview(undefined);
      }
      const reply = browserResult(response) as BrowserFeedbackResult;
      if (reply?.status === 'form' && request.action === 'form' && isIncarnation(reply.owner_generation)
          && Array.isArray(reply.report_types) && reply.report_types.length) {
        setForm(reply);
        const initial = reply.report_types[0];
        setKind(initial.kind);
        setValues(initial.fields.map(() => ''));
      } else if (reply?.status === 'prepared' && request.action === 'prepare'
          && reply.owner_generation === request.owner_generation && isIncarnation(reply.review_id)
          && typeof reply.title === 'string' && typeof reply.body === 'string' && !!reply.notice
          && /^https:\/\/github\.com\/[\w.-]+\/[\w.-]+$/.test(reply.destination) && Array.isArray(reply.redactions)) {
        setPreview(reply);
      } else if ((request.action === 'request_review' || request.action === 'status')
          && (reply?.status === 'pending' || reply?.status === 'finished') && reply.review_id === request.review_id) {
        if (reply.status === 'finished') setReceipt(reply);
      } else throw Error('Unexpected feedback response.');
    } catch (error) {
      if (sequence.current === token) {
        setProblem(request.action === 'request_review' && sent.current &&
          !(error instanceof Error && messages[error.message]) ? 'feedback_request_unconfirmed' : error instanceof Error ? error.message : 'Feedback is unavailable.');
      }
    } finally {
      if (sequence.current === token) { inFlight.current = false; setBusy(false); }
    }
  }

  function open() {
    if (inFlight.current) return;
    clearReview();
    setForm(undefined); setTitle(''); setDiagnostics(false);
    void run({ action: 'form' });
  }
  const valid = report && !!title.trim() && report.fields.every((field, i) => !field.required || !!values[i]?.trim());
  return <section class="panel" aria-labelledby="feedback-heading">
    <h2 id="feedback-heading">Feedback and issue reporting</h2>
    {!form ? <>
      <p>The project’s Workbench helper prepares the issue and asks for confirmation in its terminal before posting it.</p>
      <div class="row"><code>{helperCommand(project)}</code><CopyButton text={helperCommand(project)} label="Copy command" /></div>
      <button type="button" disabled={busy} onClick={open}>Open feedback form</button>
    </> : <>
      <p>Use fictional examples. Leave out private paths, prompts, source text and secrets.</p>
      <fieldset disabled={submitted}>
        <label>Report type <select value={kind} onChange={e => {
          clearReview();
          const next = form.report_types.find(item => item.kind === e.currentTarget.value)!;
          setKind(next.kind); setValues(next.fields.map(() => ''));
        }}>{form.report_types.map(item => <option key={item.kind} value={item.kind}>{item.title}</option>)}</select></label>
        <label>Issue title <input required maxLength={form.title_limit} value={title}
          onInput={e => { clearReview(); setTitle(e.currentTarget.value); }} /></label>
        {report?.fields.map((field, i) => <label key={field.label}>{field.label}{field.required ? '' : ' (optional)'}
          <textarea required={field.required} maxLength={form.field_limit} value={values[i] ?? ''}
            onInput={e => { clearReview(); const next = [...values]; next[i] = e.currentTarget.value; setValues(next); }} />
        </label>)}
        <label><input type="checkbox" checked={diagnostics} onChange={e => {
          clearReview(); setDiagnostics(e.currentTarget.checked);
        }} /> Include AIRK version, build identity, OS, architecture and client</label>
        <button type="button" disabled={!valid || busy} onClick={() => {
          if (!kind || inFlight.current) return;
          clearReview();
          void run({ action: 'prepare', owner_generation: form.owner_generation, kind, title, fields: values, include_diagnostics: diagnostics });
        }}>Preview issue</button>
      </fieldset>
      {preview ? <section aria-label="Final public issue">
        <p><strong>{preview.notice}</strong></p>
        <p>Destination <code>{preview.destination}</code></p>
        <h3>Exact title</h3><pre>{preview.title}</pre>
        <h3>Exact issue body</h3><pre>{preview.body}</pre>
        {preview.redactions.length > 0 ? <div role="alert"><p>Edit the flagged fields and preview again before submitting.</p>
          <ul>{preview.redactions.map(item => <li>{item.field} ({item.rule})</li>)}</ul></div> : null}
        <button type="button" disabled={busy || submitted || preview.redactions.length > 0}
          onClick={() => void run({ action: 'request_review', owner_generation: preview.owner_generation, review_id: preview.review_id })}>Request issue confirmation</button>
        {submitted && !receipt ? <><p>Check the project helper console. It shows the exact issue and asks for confirmation before posting.</p>
          <button type="button" disabled={busy} onClick={() => void run({ action: 'status', owner_generation: preview.owner_generation, review_id: preview.review_id })}>Check status</button></> : null}
        {receipt?.handoff && (receipt.outcome === 'gh_missing' || receipt.outcome === 'gh_signed_out') ? <div>
          <p>Opening a prefilled issue sends the reviewed text to GitHub and may save it in browser history.</p>
          {receipt.handoff.prefilled_url?.startsWith(preview.destination + '/issues/new?') ?
            <a href={receipt.handoff.prefilled_url} target="_blank" rel="noreferrer">Open on GitHub</a> : null}
          <button type="button" onClick={async () => {
            try {
              await navigator.clipboard.writeText(preview.title + '\n\n' + preview.body);
              setCopyMessage('Copied the reviewed title and body.');
            } catch { setCopyMessage('Copy the exact title and body shown above.'); }
          }}>Copy issue text</button>
          {receipt.handoff.tracker_url === preview.destination + '/issues/new' ?
            <a href={receipt.handoff.tracker_url} target="_blank" rel="noreferrer">Open blank tracker form</a> : null}
          {copyMessage ? <p role="status">{copyMessage}</p> : null}
        </div> : null}
        {receipt ? <p role="status">{messages[receipt.outcome] ?? 'Check the issue tracker to confirm the submission outcome.'} {receipt.issue_url?.startsWith(preview.destination + '/issues/') ?
          <a href={receipt.issue_url} target="_blank" rel="noreferrer">View issue</a> : null}</p> : null}
      </section> : null}
      {(receipt || problem && !submitted) && !busy ? <button type="button" onClick={open}>Open a new feedback form</button> : null}
    </>}
    {busy ? <p role="status">{submitted ? 'Checking issue submission…' : form ? 'Preparing your issue…' : 'Opening the feedback form…'}</p> : null}
    {problem ? <p role="alert">{messages[problem] ?? 'AIRK could not complete this feedback step. Keep your draft and try again.'}</p> : null}
  </section>;
}
