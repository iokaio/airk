// SPDX-License-Identifier: Apache-2.0
import type { ReusableReadPlanInputs } from '../../../contracts-gen/workbench_reads';
import { fields } from './search';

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

export function executePrepared(plan: Record<string, unknown>): Record<string, unknown> {
  return {
    schema: 'airk.parse.request/1',
    mode: 'execute',
    expected_digest: plan.digest,
    plan: structuredClone(plan),
  };
}
