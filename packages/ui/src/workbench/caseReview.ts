// SPDX-License-Identifier: Apache-2.0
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
export async function reviewedCase(project:string, witness:CaseWitness, locator:SourceLocator, inputs:ReviewedInputs):Promise<CaseSelection> {
  if (!validSha(inputs.build) || !validSha(inputs.fixture)) throw Error('Enter both full SHA-256 values.');
  const encoder = new TextEncoder();
  const literals = [inputs.present, inputs.absent];
  if (inputs.present === inputs.absent || literals.some(text=>!text || encoder.encode(text).length>128 || /\p{Cc}/u.test(text))) {
    throw Error('Enter two distinct literals of 1 to 128 UTF-8 bytes without control characters.');
  }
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
