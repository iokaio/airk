// SPDX-License-Identifier: Apache-2.0
import type { Operation } from '../adminUiContract';
import type { NativeObservation } from './contracts';

type AdminRead = (operation: Operation, input: unknown) => Promise<NativeObservation>;
const record = (value: unknown): Record<string, unknown> | undefined =>
    value !== null && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : undefined;

export async function readCatalogOverview(read: AdminRead): Promise<NativeObservation[]> {
    const health = await read('service.health', 'health');
    const indexes = await read('indexes.list', { projects: { after: null, revision: null, limit: 32 } });
    const catalog = await read('catalog.page', { catalog_page: { request: { kind: 'indexes', index_id: null, project_id: null,
        after: null, expected_catalog_revision: null, limit: 32, max_bytes: 48 * 1024 } } });
    const observations = [health, indexes, catalog];
    const projects = indexes.ok && record(record(record(indexes.output)?.result)?.page)?.projects;
    if (!Array.isArray(projects)) return observations;
    const bindings = projects.map(project => record(record(project)?.registration)?.binding)
        .filter((binding): binding is string => typeof binding === 'string' && /^[0-9a-f]{64}$/.test(binding));
    observations.push(await read('service.workers', { workers: { projects: bindings } }));
    for (const project of bindings) observations.push(await read('indexes.progress', { progress: { project } }));
    return observations;
}
