// SPDX-License-Identifier: Apache-2.0

export type NameKind = 'index' | 'set' | 'project' | 'job' | 'session';
export type NameEntry = { kind: NameKind; id: string; name?: string; folder?: string; at?: number };
export type DisplayName = { label: string; folder?: string; at?: number; unavailable: boolean };
export type NameResolver = { resolve(kind: NameKind, id: string): DisplayName };

const kinds: Record<NameKind, string> = {
  index: 'index',
  set: 'index set',
  project: 'project',
  job: 'job',
  session: 'session',
};

function displayName(value: string | undefined, identity: string): string | undefined {
  const name = value?.trim();
  if (!name || name === identity) return undefined;
  const prefixed = /^(?:idx|prj|src|set|job|ses|ctx|grt|deny)_[a-z0-9_-]+$/i.test(name);
  const uuid = /^[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$/i.test(name);
  const hexIdentity = /^[a-f0-9]{7,}$/i.test(name) &&
    (name.length >= 16 || (/[0-9]/.test(name) && /[a-f]/i.test(name)));
  return prefixed || uuid || hexIdentity ? undefined : name;
}

/** Resolve only against the scoped entries the caller actually observed. */
export function createNameResolver(entries: Iterable<NameEntry>): NameResolver {
  const byKind = new Map<NameKind, Map<string, DisplayName>>();
  for (const { kind, id, name, folder, at } of entries) {
    const label = displayName(name, id) ?? displayName(folder, id);
    const names = byKind.get(kind) ?? new Map<string, DisplayName>();
    names.set(id, {
      label: label ?? `Unavailable ${kinds[kind]} (refresh)`,
      folder: displayName(folder, id),
      at: at !== undefined && Number.isFinite(at) ? at : undefined,
      unavailable: label === undefined,
    });
    byKind.set(kind, names);
  }
  return {
    resolve: (kind, id) => byKind.get(kind)?.get(id) ?? {
      label: `Unavailable ${kinds[kind]} (refresh)`,
      unavailable: true,
    },
  };
}
