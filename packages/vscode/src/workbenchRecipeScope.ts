// SPDX-License-Identifier: Apache-2.0
// A single-index recipe read checks the transport's owning scope observation
// and exact record selectors before a consumer retains the reply.
export const RECIPE_RESPONSE_BYTES = 4 * 1024 * 1024;

type RecipeFields = Record<string, unknown>;
const fields = (value: unknown): RecipeFields =>
    value !== null && typeof value === 'object' && !Array.isArray(value) ? value as RecipeFields : {};
const digest = (value: unknown) => typeof value === 'string' && /^[0-9a-f]{64}$/.test(value);
const ident = (value: unknown, prefix: string): value is string =>
    typeof value === 'string' && value.startsWith(prefix) && /^[0-9a-f]{32}$/.test(value.slice(prefix.length));

export interface RecipeSelection {
    namespace: string;
    revision: number;
    identity: string;
    index: string;
    project: string;
}

export interface RecipeReadScope extends RecipeSelection {
    owner: 'admin' | 'window';
    roots: readonly string[];
}

export function captureRecipeWindow(value: unknown, selectedIndex?: string): RecipeSelection | undefined {
    const captured = fields(value), grant = fields(captured.window_scope_selection);
    const indexes = grant.index_ids, projects = grant.project_ids;
    const index = selectedIndex ?? (Array.isArray(indexes) && indexes.length === 1 ? indexes[0] : undefined);
    if (!digest(captured.scope_identity) || !ident(grant.namespace, '')
        || typeof grant.expected_catalog_revision !== 'number' || !Number.isSafeInteger(grant.expected_catalog_revision)
        || !Array.isArray(indexes) || !ident(index, 'idx_') || !indexes.includes(index)
        || !Array.isArray(projects) || projects.length !== 1 || !ident(projects[0], 'prj_')) return undefined;
    return { namespace: grant.namespace, revision: grant.expected_catalog_revision, identity: String(captured.scope_identity),
        index, project: projects[0] };
}

export function recipeMembershipRoots(value: unknown, scope: RecipeSelection, wholeOnly = false): string[] {
    const response = fields(value), page = fields(response.page);
    if (response.status !== 'catalog_page' || page.namespace !== scope.namespace || page.revision !== scope.revision
        || page.continuation !== null || !Array.isArray(page.items) || page.items.length !== 1) return [];
    const item = fields(page.items[0]), row = fields(item.value);
    if (item.kind !== 'membership' || row.index_id !== scope.index || row.project_id !== scope.project || !Array.isArray(row.rules)) return [];
    const rules = row.rules.map(fields);
    // A read refuses a project with another kind of rule, or with one that needs a review, as a whole.
    if (rules.some(rule => rule.mode !== 'subtree' || rule.review !== undefined)) return [];
    const roots = rules.map(rule => fields(rule.at)).filter(at => !wholeOnly || at.path === '').map(at => at.source_root_id);
    return roots.every(root => ident(root, 'src_')) ? [...new Set(roots)] as string[] : [];
}

function observationMatches(value: unknown, scope: RecipeReadScope): boolean {
    const observed = fields(value), selection = fields(observed.selection);
    if (observed.schema !== 1 || observed.qualifier !== 'selected_subset' || !digest(observed.fingerprint)
        || selection.owner !== scope.owner || selection.scope_identity !== scope.identity
        || selection.catalog_revision !== scope.revision || !Array.isArray(observed.members) || observed.members.length !== 1) return false;
    const member = fields(observed.members[0]), roots = member.source_root_ids;
    return member.index_id === scope.index && Array.isArray(member.memberships) && member.memberships.length === 1
        && fields(member.memberships[0]).project_id === scope.project && Array.isArray(roots) && roots.length > 0
        && roots.every(root => ident(root, 'src_') && scope.roots.includes(root)) && new Set(roots).size === roots.length;
}

export function recipeReadMatchesScope(value: unknown, scope: RecipeReadScope, tool: string, args: RecipeFields): boolean {
    const body = fields(value), page = fields(body.result);
    if (!scope.roots.length) return false;
    if (tool === 'read_work') {
        if (args.view === 'list') return body.schema === 'airk.workbench.read-work-list/1'
            && page.project_id === scope.project && page.index_id === scope.index;
        const requested = fields(args.ref), observed = fields(page.ref);
        return body.schema === 'airk.workbench.read-work/1' && page.view === 'detail'
            && typeof requested.id === 'string' && observed.id === requested.id && observed.class === requested.class;
    }
    if (!observationMatches(body.scope_observation, scope)) return false;
    if (tool === 'airk_parse' && Array.isArray(body.steps)) {
        return body.steps.every(step => {
            const result = fields(fields(step).result);
            const native = Object.hasOwn(result, 'structuredContent') ? fields(result.structuredContent) : result;
            return !Object.hasOwn(native, 'scope_observation') || observationMatches(native.scope_observation, scope);
        });
    }
    return true;
}

export function serializeRecipeResponse(value: unknown, indentation?: number): string {
    const text = JSON.stringify(value, null, indentation);
    if (typeof text !== 'string' || new TextEncoder().encode(text).length > RECIPE_RESPONSE_BYTES) {
        throw Error('The recipe response exceeded its serialized byte limit.');
    }
    return text;
}
