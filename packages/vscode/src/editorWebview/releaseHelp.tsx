// SPDX-License-Identifier: Apache-2.0
import { render } from 'preact';
import { useLayoutEffect, useState } from 'preact/hooks';
import type manifestData from '../../../ui/generated/help-manifest.json';
import type { HelpAction } from '../../../ui/src/helpRoute';
import { ServiceHelp, type HelpNavigationProps, type HelpObservation, type HelpReader } from '../../../admin/src/serviceHelp';

declare function acquireVsCodeApi(): { postMessage(value: unknown): void; getState?(): unknown; setState?(value: unknown): void };
declare function initializeAirkAppearance(api: { postMessage(value: unknown): void }): void;
declare const AIRK_HELP_STYLE: string;

const style = document.createElement('style');
style.nonce = (document.currentScript as HTMLScriptElement | null)?.nonce ?? '';
style.textContent = AIRK_HELP_STYLE;
document.head.append(style);

const host = acquireVsCodeApi();
initializeAirkAppearance(host);
let next = 0;
const pending = new Map<number, (result: HelpObservation) => void>();
const read: HelpReader = args => new Promise(resolve => {
    const id = ++next;
    pending.set(id, resolve);
    host.postMessage({ type: 'read', id, arguments: args });
});

function destination(action: HelpAction) {
    return { open: () => host.postMessage({ type: 'navigate', action }) };
}

const destinations: HelpNavigationProps['destinations'] = {
    indexes: destination('indexes'), workbench: destination('workbench'), agents: destination('agents'),
    jobs: destination('jobs'), service: destination('service'), workspace: destination('workspace'),
    records: destination('records'), management: destination('management'), trust: destination('trust'),
    report: destination('report'), search: destination('search'),
    'review-architecture': destination('review-architecture'), 'review-change': destination('review-change'),
    'review-case': destination('review-case'), 'review-wording': destination('review-wording'),
};

function Help() {
    const [bundle, setBundle] = useState<{ manifest: typeof manifestData | null; nativeAvailable: boolean }>();
    const [page, setPage] = useState(0);
    const [location, setLocation] = useState(() => typeof host.getState?.() === 'string' ? host.getState!() as string : '');
    function navigate(params: URLSearchParams) {
        const address = params.toString();
        host.setState?.(address);
        setLocation(address);
    }
    useLayoutEffect(() => {
        const receive = (event: MessageEvent): void => {
            const message = event.data;
            if (message?.type === 'manifest' || message?.type === 'manifest-unavailable') {
                setBundle({ manifest: message.manifest ?? null, nativeAvailable: message.nativeAvailable === true });
            } else if (message?.type === 'home' || message?.type === 'guide') {
                navigate(message.type === 'guide' && typeof message.guide === 'string'
                    ? new URLSearchParams({ guide: message.guide, library: 'installed' }) : new URLSearchParams());
                setPage(current => current + 1);
            }
            else if (message?.type === 'reply') {
                const resolve = pending.get(message.id);
                pending.delete(message.id);
                resolve?.(message.result);
            }
        };
        window.addEventListener('message', receive);
        host.postMessage('ready');
        return () => window.removeEventListener('message', receive);
    }, []);
    return <ServiceHelp key={bundle ? page : 'opening'} read={bundle?.nativeAvailable ? read : undefined}
        manifest={bundle?.manifest} destinations={destinations} workbenchRoles
        params={new URLSearchParams(location)} seq={page} onNavigate={navigate} />;
}

render(<Help />, document.getElementById('help')!);
