// SPDX-License-Identifier: Apache-2.0
import { render } from 'preact';
import { useLayoutEffect, useState } from 'preact/hooks';
import type manifestData from '../../../ui/generated/help-manifest.json';
import { BundledHelpView } from '../../../admin/src/bundledHelpView';
import { ServiceHelp, type HelpObservation, type HelpReader } from '../../../admin/src/serviceHelp';

declare function acquireVsCodeApi(): { postMessage(value: unknown): void };
declare function initializeAirkAppearance(api: { postMessage(value: unknown): void }): void;
const host = acquireVsCodeApi();
initializeAirkAppearance(host);
let next = 0;
const pending = new Map<number, (result: HelpObservation) => void>();
const read: HelpReader = args => new Promise(resolve => {
    const id = ++next;
    pending.set(id, resolve);
    host.postMessage({ type: 'read', id, arguments: args });
});
function Help() {
    const [manifest, setManifest] = useState<typeof manifestData | null>();
    useLayoutEffect(() => {
        window.addEventListener('message', event => {
            const message = event.data;
            if (message?.type === 'manifest') setManifest(message.manifest);
            else if (message?.type === 'manifest-unavailable') setManifest(null);
            else if (message?.type === 'reply') {
                const resolve = pending.get(message.id);
                pending.delete(message.id);
                resolve?.(message.result);
            }
        });
        host.postMessage('ready');
    }, []);
    return <><h1>Help</h1>
        <p>Use <strong>Themed</strong> at the right of the AIRK title bar to switch between AIRK style and VS Code colors across open AIRK views. High-contrast themes always use VS Code colors.</p>
        <ServiceHelp read={read} />
        {manifest ? <BundledHelpView manifest={manifest} /> : manifest === null
            ? <p role="alert">Bundled Help is unavailable in this installation.</p> : <p role="status">Opening bundled Help…</p>}</>;
}
render(<Help />, document.getElementById('help')!);
