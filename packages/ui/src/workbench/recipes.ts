// SPDX-License-Identifier: Apache-2.0
import type { ReusableReadPlanInputs } from '../../../contracts-gen/workbench_reads';
import { array, fields, string } from './search';

/** The transfer response preserves positions and reasons for withheld citations without their locations. */
export function withheldCitationOrdinals(omission: unknown): number[] {
  return array(fields(omission).citations).flatMap(value => {
    const citation = fields(value), ordinal = citation.ordinal;
    return citation.reason === 'outside_scope' && typeof ordinal === 'number'
      && Number.isSafeInteger(ordinal) && ordinal >= 0 ? [ordinal + 1] : [];
  });
}

export const GUIDE_RECIPES = [
  { id: 'airk.core/bug', title: 'Investigate a bug', needsTerms: true },
  { id: 'airk.core/api', title: 'Trace an API contract', needsTerms: true },
  { id: 'airk.core/explain', title: 'Explain a component', needsTerms: false },
] as const;

export function prepareGuide(id: string, query: string, symbol: string, path: string): Record<string, unknown> {
  const recipe = GUIDE_RECIPES.find(candidate => candidate.id === id);
  if (!recipe) throw Error('Choose a workflow guide.');
  return {
    schema: 'airk.parse.request/1',
    mode: 'prepare',
    recipe: { id, parameters: recipe.needsTerms ? { query, symbol } : {} },
    path_prefix: path,
    output: { view: 'raw', max_bytes: 262144 },
  };
}

export function prepareReusable(inputs: ReusableReadPlanInputs): Record<string, unknown> {
  return { schema: 'airk.parse.request/1', mode: 'prepare', plan: { schema: 'airk.parse.plan/1', ...inputs } };
}

export function preparedPlan(response: unknown): Record<string, unknown> {
  const body = fields(response);
  const plan = fields(body.plan);
  if (body.schema !== 'airk.workbench.result/1' || body.status !== 'prepared' || body.executed !== false
      || plan.schema !== 'airk.parse.plan/1' || typeof plan.digest !== 'string'
      || !/^[0-9a-f]{64}$/.test(plan.digest)) {
    throw Error('The native service did not return a runnable plan. Review its complete response.');
  }
  return plan;
}

export function portablePlanInputs(plan: Record<string, unknown>): ReusableReadPlanInputs {
  const { tier, path_prefix, steps, budgets, output, verification_scope,
    verification, verification_max_sources, verification_max_bytes, verification_deadline_ms } = plan;
  return { tier, path_prefix, steps, budgets, output, verification_scope,
    verification, verification_max_sources, verification_max_bytes, verification_deadline_ms } as ReusableReadPlanInputs;
}

const stepLabels: Readonly<Record<string, string>> = {
  search: 'Search for matching passages', symbols: 'Find symbols', references: 'Find references',
  read_file: 'Read indexed lines', outline: 'Show the file outline', list_files: 'Find indexed files',
  file_info: 'Check the original file', imports: 'List imported modules', code_facts: 'Find code facts',
  document_facts: 'Find document facts', context: 'Read around a line', relationships: 'Find related symbols',
  status: 'Check index status', diagnostics: 'Check indexing problems', capabilities: 'Check supported actions',
  query_scope: 'Check searched folders', help: 'Read a guide',
};

export function readPlanFacts(plan: Record<string, unknown>) {
  const inputs = portablePlanInputs(plan);
  const steps = array(inputs.steps).map(fields).map(step => {
    const label = stepLabels[string(step.tool)] ?? 'Read evidence';
    const args = fields(step.args);
    const term = [args.query, args.name, args.symbol, args.path].find(value => typeof value === 'string' && value);
    return typeof term === 'string' ? label + ' · ' + term : label;
  });
  const budgets = fields(inputs.budgets), output = fields(inputs.output);
  return { steps, folder: string(inputs.path_prefix), calls: typeof budgets.calls === 'number' ? budgets.calls : undefined,
    seconds: typeof budgets.seconds === 'number' ? budgets.seconds : undefined,
    output: typeof output.max_bytes === 'number' ? output.max_bytes : undefined };
}

/** What each planned step did. A step that reads several places has a report for each of them. */
export function guideStepOutcomes<T extends { id?: unknown; status?: unknown }>(plan: Record<string, unknown>, reports: readonly T[]) {
  return array(plan.steps).map(fields).map(step => {
    const own = reports.filter(report => report.id === step.id);
    const done = own.filter(report => report.status === 'complete').length;
    const complete = done > 0 && done === own.length;
    const said = complete ? 'Completed'
      : done ? `Completed ${done} of ${own.length} reads`
      : own.some(report => report.status === 'failed') ? 'Could not complete' : 'Did not run';
    return { reports: own, complete, said };
  });
}

export function executePrepared(plan: Record<string, unknown>): Record<string, unknown> {
  return {
    schema: 'airk.parse.request/1',
    mode: 'execute',
    expected_digest: plan.digest,
    plan: structuredClone(plan),
  };
}
