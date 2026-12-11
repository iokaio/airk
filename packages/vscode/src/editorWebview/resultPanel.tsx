// SPDX-License-Identifier: Apache-2.0
import { h, render, type ComponentChild } from 'preact';
import { presentationComponents } from '../../../ui/src/presentation';
import { presentResult } from '../../../ui/src/resultPresenter';
import { readPlanFacts } from '../../../ui/src/workbench/recipes';
import { WORKBENCH_NAVIGATION } from '../../../ui/src/workbench/shell';
import { resultManagementDestinations, resultWorkbenchDestinations, type ResultState, type ResultSummary, type ResultTable } from '../management/impact/resultData';

declare function acquireVsCodeApi(): { postMessage(value: unknown): void };
declare function initializeAirkAppearance(api: { postMessage(value: unknown): void }): void;

const host = acquireVsCodeApi();
const ui = presentationComponents((tag, attributes, ...children: ComponentChild[]) => h(tag, attributes, ...children));
initializeAirkAppearance(host);
const navigation = document.getElementById('result-navigation')!;
if (navigation.dataset.surface === 'workbench') {
    const allowed = new Set<string>([...resultWorkbenchDestinations, ...Object.keys(resultManagementDestinations)]);
    render(<>{WORKBENCH_NAVIGATION.map(([group, items]) => {
        const routes = items.filter(item => allowed.has(item));
        return routes.length ? <section key={group}>
            <span class="wk-eyebrow">{group}</span>
            {routes.map(item => <button key={item} type="button" data-destination={item}
                aria-current={item === navigation.dataset.page ? 'page' : undefined}>{item === 'Workbench Help' ? 'Help' : item}</button>)}
        </section> : null;
    })}</>, navigation);
}
document.addEventListener('click', event => {
    const item = event.target instanceof HTMLElement ? event.target.closest<HTMLButtonElement>('button[data-destination]') : undefined;
    if (item?.dataset.destination) host.postMessage({ type: 'result.navigate', destination: item.dataset.destination });
});

let copyReply: ((ok: boolean) => void) | undefined;
function copy(): Promise<void> {
    return new Promise((resolve, reject) => {
        copyReply?.(false);
        const deadline = window.setTimeout(() => {
            copyReply = undefined;
            reject(Error('Copy timed out.'));
        }, 5000);
        copyReply = ok => {
            window.clearTimeout(deadline);
            if (ok) resolve();
            else reject(Error('Copy failed.'));
        };
        host.postMessage('result.copy');
    });
}

function draw(state: ResultState): void {
    const view = presentResult<ResultSummary>(
        state.phase === 'success' ? { phase: 'success', value: state.summary }
            : state.phase === 'error' ? { phase: 'error', diagnostic: { ...state.diagnostic, retry_after_ms: state.diagnostic.retry_after_ms ?? undefined },
                context: { action: state.title.toLowerCase(), dispatch: state.dispatch } }
                : { phase: state.phase },
        {
            title: state.title,
            pending: state.pending,
            empty: state.phase === 'empty' ? state.status : undefined,
            success: summary => ({ title: state.title, status: summary.status, facts: summary.facts }),
        },
    );
    const tables: ResultTable[] = state.phase === 'success' ? [...(state.summary.tables ?? [])] : [];
    if (state.phase === 'success' && state.summary.workflow) {
        const { plan, results } = state.summary.workflow;
        const facts = readPlanFacts(plan);
        const statuses: Readonly<Record<string, string>> = {
            completed: 'Completed', ok: 'Completed', failed: 'Could not finish', refused: 'Could not finish', skipped: 'Skipped',
        };
        tables.push({
            label: 'Workflow steps', columns: ['Step', 'Read', ...(results ? ['Outcome'] : [])],
            rows: facts.steps.map((step, index) => [
                index + 1, step, ...(results ? [statuses[results[index]] ?? 'Outcome unavailable'] : []),
            ]),
        });
    }
    const technical = 'technical' in state ? state.technical : undefined;
    const root = document.getElementById('result')!;
    root.querySelector('details')?.removeAttribute('open');
    render(<>
        {state.phase === 'loading' || state.phase === 'error' ? <h2>{state.title}</h2> : null}
        {ui.Outcome(view)}
        {tables.map(table => ui.CompactTable({
            label: table.label,
            rows: table.rows.map((cells, position) => ({ cells, position })),
            key: row => String(row.position),
            columns: table.columns.map((label, index) => ({ label, cell: row => String(row.cells[index] ?? '') })),
        }))}
        {technical ? ui.TechnicalDetails({ ...technical, copy, export: () => host.postMessage('result.export') }) : null}
    </>, root);
}

function object(value: unknown): value is Record<string, unknown> {
    return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function scalar(value: unknown): value is string | number {
    return typeof value === 'string' || (typeof value === 'number' && Number.isFinite(value));
}

function strings(value: unknown): value is string[] {
    return Array.isArray(value) && value.every(item => typeof item === 'string');
}

function resultState(value: unknown): value is ResultState {
    if (!object(value) || typeof value.title !== 'string' || typeof value.pending !== 'string') return false;
    const { phase, technical } = value;
    if (technical !== undefined && (!object(technical) || !Object.hasOwn(technical, 'value')
        || typeof technical.filename !== 'string')) return false;
    if (phase === 'loading') return technical === undefined;
    if (phase === 'empty') return typeof value.status === 'string';
    if (phase === 'error') {
        const { diagnostic, dispatch } = value;
        return (dispatch === 'read' || dispatch === 'not-sent' || dispatch === 'unknown') && object(diagnostic)
            && (diagnostic.code === undefined || typeof diagnostic.code === 'string')
            && (diagnostic.class === undefined || typeof diagnostic.class === 'string')
            && (diagnostic.retryable === undefined || typeof diagnostic.retryable === 'boolean')
            && (diagnostic.retry_after_ms == null || (typeof diagnostic.retry_after_ms === 'number' && Number.isFinite(diagnostic.retry_after_ms)));
    }
    if (phase !== 'success' || !object(value.summary) || typeof value.summary.status !== 'string') return false;
    const { facts, tables, workflow } = value.summary;
    return (facts === undefined || (Array.isArray(facts) && facts.every(
        fact => object(fact) && typeof fact.label === 'string' && scalar(fact.value),
    ))) && (tables === undefined || (Array.isArray(tables) && tables.every(
        table => object(table) && typeof table.label === 'string' && strings(table.columns)
            && Array.isArray(table.rows) && table.rows.every(row => Array.isArray(row) && row.every(scalar)),
    ))) && (workflow === undefined || (object(workflow) && object(workflow.plan)
        && (workflow.results === undefined || strings(workflow.results))));
}

window.addEventListener('message', ({ data }) => {
    if (data?.type === 'result.state' && resultState(data.state)) draw(data.state);
    else if (data?.type === 'result.copy.reply') {
        const reply = copyReply;
        copyReply = undefined;
        reply?.(data.ok === true);
    }
});
host.postMessage('result.ready');
