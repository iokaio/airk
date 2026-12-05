// SPDX-License-Identifier: Apache-2.0
/** A page belongs to the host's current read scope and catalog revision. */
export interface ProjectTreeNode {
  id: string;
  kind: 'project' | 'index' | 'root' | 'file';
  label: string;
  status?: string;
  watchLabel?: string;
  readiness?: string;
  coverage?: string;
  search?: {state: string; reasons: readonly string[]};
  path?: string;
  children?: ProjectTreeNode[];
  more?: boolean;
  partial?: boolean;
  problem?: string;
  loading?: boolean;
}
