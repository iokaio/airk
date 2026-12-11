// SPDX-License-Identifier: Apache-2.0
import { h, render, type ComponentChild } from 'preact';
import { appearanceMode, appearanceTitleBar, bindAppearanceControl, type AppearanceMode } from '../../../ui/src/appearance';
import { presentationComponents } from '../../../ui/src/presentation';
import { presentResult } from '../../../ui/src/resultPresenter';
import { readPlanFacts } from '../../../ui/src/workbench/recipes';
import type { ResultState, ResultSummary, ResultTable } from '../management/impact/resultData';

declare function acquireVsCodeApi(): { postMessage(value: unknown): void };

const host = acquireVsCodeApi();
const ui = presentationComponents((tag, attributes, ...children: ComponentChild[]) => h(tag, attributes, ...children));
render(appearanceTitleBar(h, 'AIRK Management'), document.getElementById('result-title')!);
let selected: AppearanceMode = 'dark';
const appearance = new Set<(mode: AppearanceMode) => void>();
bindAppearanceControl(document.body, {
    read: () => selected,
    write: mode => host.postMessage({ type: 'appearance.set', mode }),
    subscribe: change => {
        appearance.add(change);
        return () => appearance.delete(change);
    },
});
host.postMessage({ type: 'appearance.ready' });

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
        {state.phase === 'loading' || state.phase === 'error' ? <h1>{state.title}</h1> : null}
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

window.addEventListener('message', ({ data }) => {
    if (data?.type === 'result.state') draw(data.state as ResultState);
    else if (data?.type === 'appearance.state') {
        selected = appearanceMode(data.mode);
        for (const listener of appearance) listener(selected);
    } else if (data?.type === 'result.copy.reply') {
        const reply = copyReply;
        copyReply = undefined;
        reply?.(data.ok === true);
    }
});
host.postMessage('result.ready');
