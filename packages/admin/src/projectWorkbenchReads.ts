// SPDX-License-Identifier: Apache-2.0
import type { EditMode, PermissionReview, WindowScopeSelection } from '../../contracts-gen/i3';
import { array, fields, string } from '../../ui/src/workbench/search';
import { callProject } from './api';
import { browserResult } from './projectSpace';

type ProfileCapability = {
  id: string; version: string; destination: string; executable: string | null; modes: EditMode[];
  writeRootEnforced: boolean; statusLabel: string; vendorVersion?: string; permission?: PermissionReview;
};
const modes = ['ask_before_editing', 'read_only', 'automatic', 'full_access'] as const;
const id = (value: unknown): value is string => typeof value === 'string' && /^[0-9a-f]{32}$/.test(value) && /[1-9a-f]/.test(value);
const digest = (value: unknown): value is string => typeof value === 'string' && /^[0-9a-f]{64}$/.test(value);
const label = (value: unknown) => typeof value === 'string' && value.length <= 4096 && !/[\u0000-\u001f\u007f]/.test(value) ? value : '';
const matches = (actual: unknown, expected: string[]) => Array.isArray(actual) && actual.length === expected.length
  && actual.every((entry, index) => entry === expected[index]);
const invalid = () => Error('The service returned a different or invalid Workbench observation.');

function permissionReview(value: unknown, agent: string): PermissionReview {
  const row = fields(value), policy = fields(row.policy), request = fields(row.requested);
  const level = (v: unknown) => v === 'full_access' || v === 'automatic' || v === 'ask_before_editing';
  if (policy.agent !== agent || !label(policy.settings_revision) || typeof policy.full_access_acknowledged !== 'boolean'
      || (policy.saved_level != null && !level(policy.saved_level)) || !level(request.level)
      || !['factory', 'saved', 'draft'].includes(string(request.source)) || (row.effective != null && !level(row.effective))
      || typeof row.acknowledgement_required !== 'boolean' || !label(row.warning)) throw invalid();
  return value as PermissionReview;
}

function capability(value: unknown): ProfileCapability | undefined {
  const row = fields(value);
  const id = label(row.adapter_id), version = label(row.adapter_version), destination = label(row.destination);
  const allowed = row.available === true ? modes.filter(mode => array(row.edit_modes).includes(mode)) : [];
  if (typeof row.available !== 'boolean' || !id || !version || !destination || (row.available && !allowed.length)) return undefined;
  return { id, version, destination, executable: label(row.executable) || null, modes: allowed,
    writeRootEnforced: row.write_root_enforced === true, statusLabel: label(row.status_label),
    vendorVersion: label(row.vendor_version) || undefined, permission: row.permission == null ? undefined : permissionReview(row.permission, id) };
}

export async function projectScopeIdentity(project: string, selection: WindowScopeSelection): Promise<string> {
  const scope = fields(browserResult(await callProject(project, 'workbench.scope', selection)));
  const observed = fields(scope.selection);
  if (!digest(scope.identity) || observed.owner !== 'admin' || !digest(observed.scope_identity)
      || !matches(scope.project_ids, selection.project_ids) || !matches(scope.index_ids, selection.index_ids)
      || observed.catalog_revision !== selection.expected_catalog_revision) throw invalid();
  return observed.scope_identity;
}

export async function projectHelperCapabilities(project: string) {
  const result = await callProject(project, 'workbench.capabilities', {});
  if (result.kind === 'failed' && result.envelope.error.code === 'workbench_helper_unavailable') return null;
  const row = fields(browserResult(result));
  if (row.status !== 'capabilities' || !id(row.owner_generation) || !Array.isArray(row.clients)) throw invalid();
  const clients = row.clients.flatMap(item => {
    const client = capability(item);
    return client ? [client] : [];
  });
  if (new Set(clients.map(client => client.id)).size !== clients.length) throw invalid();
  return { generation: row.owner_generation, clients };
}
