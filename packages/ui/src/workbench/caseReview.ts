// SPDX-License-Identifier: Apache-2.0
import type { TrailQueryOutcome } from '../../../contracts-gen/workbench_reads';
import { recordId } from './disposition';
import type { CaseRefusal, CaseSelection, CaseWitness, SourceLocator } from '../../../contracts-gen/i3';

export const caseReason: Record<CaseRefusal, string> = {
  out_of_scope: 'The run or an input is outside this project scope.',
  stale: 'The case selection no longer matches the live grant or the witnessed publication.',
  custody_unavailable: 'The native producer could not verify the run.',
  no_witnessed_run: 'No witnessed run is available at this address.',
  build_mismatch: 'The tested executable differs from the selected build.',
  fixture_changed: 'The tested fixture differs from the selected fixture.',
  format_mismatch: 'The run checked a different format.',
  assertions_mismatch: 'The run checked different assertions.',
  output_not_from_run: 'The output could not be bound to this run.',
  assertion_failed: 'A required output assertion failed.',
};
export const validSha = (s:string) => /^[0-9a-f]{64}$/.test(s);
export type ReviewedInputs = { build:string; fixture:string; present:string; absent:string };
const encoder = new TextEncoder();
const validLiteral = (text: string) => !!text && encoder.encode(text).length <= 128 && !/\p{Cc}/u.test(text);

function missingExpectedInputs(inputs: ReviewedInputs): string[] {
  const missing: string[] = [];
  if (!validSha(inputs.build)) missing.push('Enter the full expected executable SHA-256.');
  if (!validSha(inputs.fixture)) missing.push('Enter the full expected fixture SHA-256.');
  if (!validLiteral(inputs.present)) missing.push('Enter expected present text of 1 to 128 UTF-8 bytes without control characters.');
  if (!validLiteral(inputs.absent)) missing.push('Enter expected absent text of 1 to 128 UTF-8 bytes without control characters.');
  else if (validLiteral(inputs.present) && inputs.present === inputs.absent) missing.push('Enter different text for the present and absent checks.');
  return missing;
}

export function missingCaseCheckInputs(inputs: ReviewedInputs, available: boolean, hasFixture: boolean): string[] {
  const missing = missingExpectedInputs(inputs);
  if (!available) missing.unshift('Choose a witnessed run with an available receipt.');
  if (!hasFixture) missing.unshift('Choose the indexed fixture.');
  return missing;
}

export function missingCaseAcceptInputs(checked: boolean, hasFixture: boolean, author: string, note: string): string[] {
  const missing: string[] = [];
  if (!checked) missing.push('Check this case.');
  if (!hasFixture) missing.push('Choose the indexed fixture.');
  if (!author.trim()) missing.push('Enter who is recording the decision.');
  if (!note.trim()) missing.push('Enter a coverage note.');
  return missing;
}

export type WitnessedRun = { id: string; fixture: string; format: string; observedAt: number };
export type CaseTrailBinding = { project: string; index: string; session: string };
export const witnessedFormat = (format: string) => format === 'manuscript_docx' ? 'Word document (DOCX)' : format;

export function witnessedRunPage(outcome: TrailQueryOutcome, binding: CaseTrailBinding) {
  if ('reason' in outcome) throw Error('Could not read the witnessed runs. Start the list again.');
  if (outcome.index_id !== binding.index || (outcome.session_id !== binding.session &&
      !(outcome.session_id === null && outcome.status === 'no_session'))) {
    throw Error('The service returned activity for another folder or session.');
  }
  if (outcome.status !== 'found' && outcome.status !== 'empty' && outcome.status !== 'no_session') {
    throw Error(outcome.status === 'recording_off'
      ? 'Activity recording is off for this folder.' : 'Witnessed runs are unavailable for this session.');
  }
  const byId = new Map<string, WitnessedRun>();
  for (const { row } of outcome.events) {
    const event = row.event;
    if (event.kind !== 'case_witness' || event.project_id !== binding.project ||
        row.index_id !== binding.index || row.session_id !== binding.session ||
        row.status !== 'observed' || row.witness.kind !== 'workbench_host' ||
        row.witness.observation_id !== row.id || !recordId(row.id)) continue;
    byId.set(row.id, {
      id: row.id, fixture: event.fixture.source_relative_path, format: witnessedFormat(event.format),
      observedAt: row.observed_at_ms,
    });
  }
  return { runs: [...byId.values()], next: outcome.next_cursor,
    incomplete: !!(outcome.gaps.length || outcome.unavailable?.length) };
}

export async function reviewedCase(project:string, witness:CaseWitness, locator:SourceLocator, inputs:ReviewedInputs):Promise<CaseSelection> {
  const missing = missingExpectedInputs(inputs);
  if (missing.length) throw Error(missing.join(' '));
  const literals = [inputs.present, inputs.absent];
  const assertions = await Promise.all(literals.map(async (text,i)=>{
    const digest = new Uint8Array(await crypto.subtle.digest('SHA-256',encoder.encode(text)));
    return {expect:i===0?'present' as const:'absent' as const,
      literal_sha256:Array.from(digest, value=>value.toString(16).padStart(2,'0')).join('')};
  }));
  return {project_id:project, build:{...witness.build,artifact_sha256:inputs.build},
    fixture:{...locator,publication:witness.fixture.publication,content_sha256:inputs.fixture},format:'manuscript_docx',assertions};
}

type Element<N> = (tag:string, props:Record<string,unknown>|null, ...children:(N|string|null)[])=>N;
export function caseReviewComponents<N>(h:Element<N>) {
  const badge = (text:string,kind='') => h('span',{class:'wk-badge '+kind},text);
  function Observations(witness:CaseWitness, qualified?:{selection:CaseSelection;inputs:ReviewedInputs}) {
    return h('div',{class:'wk-case-observations'},
      h('div',{class:'wk-case-output'},h('div',null,h('strong',null,'Output inspected'),
        h('code',{title:witness.output.locator},witness.output.locator)),badge('Typed receipt','wk-review-status')),
      ...witness.assertions.map(check=>{
        const matching = qualified?.selection.assertions.find(row=>row.expect===check.expect && row.literal_sha256===check.literal_sha256);
        const literal = matching && qualified ? qualified.inputs[check.expect] : undefined;
        const passed = check.outcome==='passed';
        return h('div',{class:'wk-case-result'+(passed?'':' wk-case-failed'),key:check.check_id},
          h('div',null,h('code',{title:check.literal_sha256},literal ?? 'Literal SHA-256 · '+check.literal_sha256.slice(0,12)+'…'),
            h('small',null,check.expect==='present'?'Expected present':'Expected absent')),
          badge(passed ? (check.expect==='present'?'Found':'Absent') : 'Failed',passed?'wk-review-status':'wk-case-error'));
      }));
  }
  return {Observations};
}
