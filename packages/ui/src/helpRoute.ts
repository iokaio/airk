// SPDX-License-Identifier: Apache-2.0
// These bookmarks are inert until the Help reader resolves a guide.
export type HelpLocation = { query: string; guide: string | null; installed?: boolean };
const id = (value: string | null): string | null =>
  value !== null && /^(?:engine\.)?[a-z][a-z0-9-]{0,63}$/.test(value) ? value.replace(/^engine\./, '') : null;

export function parseHelpLocation(params: URLSearchParams | undefined): HelpLocation {
  const query = (params?.get('q') ?? '').slice(0, 500);
  const guide = id(params?.get('guide') ?? null);
  return params?.get('library') === 'installed' ? { query, guide, installed: true } : { query, guide };
}

export function formatHelpLocation(location: HelpLocation): URLSearchParams {
  const params = new URLSearchParams();
  if (location.query) params.set('q', location.query.slice(0, 500));
  const guide = id(location.guide);
  if (guide) params.set('guide', guide);
  if (location.installed) params.set('library', 'installed');
  return params;
}

export const WORKBENCH_ROLE_GUIDES = [
  ['workbench-architect', 'Architect', 'review-architecture'],
  ['workbench-developer', 'Developer', 'review-change'],
  ['workbench-qa', 'QA', 'review-case'],
  ['workbench-writer', 'Writer', 'review-wording'],
] as const;

export type RoleReviewAction = typeof WORKBENCH_ROLE_GUIDES[number][2];
export type HelpAction = RoleReviewAction | 'search' | 'indexes' | 'workbench' | 'agents' | 'jobs' | 'service' | 'workspace'
  | 'records' | 'trust' | 'management' | 'report';

export const HELP_STARTING_TASKS = [
  ['index-folder', 'Create your first index', 'Make a folder searchable.'],
  ['workbench-search', 'Find a passage', 'Search files and check a source.'],
  ['connect-agent', 'Connect an agent', 'Choose which files it can read.'],
] as const;

export const HELP_TOPICS = [
  ['index-folder', 'Indexes and sources'],
  ['workbench-search', 'Search and evidence'],
  ['connect-agent', 'Agent connections'],
  ['index-progress', 'Jobs and recovery'],
  ['workbench-record-settings', 'Saved records and access'],
] as const;

export const HELP_PROBLEMS = [
  ['index-rebuild', 'An index needs rebuilding'],
  ['service-check', 'AIRK cannot connect to the service'],
  ['index-progress', 'An indexing job stopped'],
  ['workbench-search', 'A folder is missing from search'],
  ['scope-which-index', 'My agent cannot read a folder'],
] as const;

export const GUIDE_RELATIONS: Readonly<Record<string, readonly string[]>> = {
  'index-folder': ['workbench-search', 'index-rebuild', 'index-progress'],
  'workbench-search': ['index-folder', 'scope-which-index', 'index-progress'],
  'connect-agent': ['scope-which-index', 'workbench-workspace-trust', 'connect-repair'],
  'index-rebuild': ['index-folder', 'index-progress', 'service-check'],
  'index-progress': ['index-folder', 'index-rebuild', 'service-check'],
  'service-check': ['install-airk', 'service-start-stop', 'service-logs'],
  'scope-which-index': ['scope-default', 'connect-agent', 'workbench-search'],
  'workbench-workspace-trust': ['workbench-connect-editor', 'workbench-open-help'],
};

export const GUIDE_ACTIONS: Readonly<Record<string, readonly [HelpAction, string]>> = {
  'index-folder': ['indexes', 'Open Indexes'],
  'index-rebuild': ['indexes', 'Open Indexes'],
  'workbench-search': ['workbench', 'Open Workbench'],
  'workbench-architect': ['review-architecture', 'Open review'],
  'workbench-developer': ['review-change', 'Open review'],
  'workbench-qa': ['review-case', 'Open review'],
  'workbench-writer': ['review-wording', 'Open review'],
  'connect-agent': ['agents', 'Open Agents'],
  'index-progress': ['jobs', 'Open Jobs and logs'],
  'service-check': ['service', 'Open Service and recovery'],
  'scope-which-index': ['workspace', 'Open Projects'],
  'workbench-record-settings': ['records', 'Open Record settings'],
  'workbench-workspace-trust': ['trust', 'Review workspace trust'],
};

export function isHelpGuide(key: string): boolean {
  return !['tools', 'commands', 'topics'].includes(key);
}
