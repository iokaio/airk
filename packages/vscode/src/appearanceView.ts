// SPDX-License-Identifier: Apache-2.0
import { appearanceStyle, workbenchStyle } from './appearanceAssets';

export function appearanceStyles(nonce: string, includeWorkbench = false): string {
    return `<style nonce="${nonce}">${includeWorkbench ? workbenchStyle : ''}\n${appearanceStyle}</style>`;
}

/** Host pages include this immediately after <body> and use their existing VS Code API handle. */
export function appearanceHeader(nonce: string, title: 'AIRK Workbench' | 'AIRK Management' | 'AIRK Help'): string {
    return `<header class="wk-title-bar">
<div class="wk-brand"><i aria-hidden="true"></i><span>${title}</span></div>
<button type="button" class="airk-appearance-toggle" aria-pressed="true" title="Switch to the VS Code theme" disabled>
<span class="airk-toggle-track" aria-hidden="true"></span>Themed</button>
</header>
<script nonce="${nonce}">
function initializeAirkAppearance(api) {
    const toggle = document.querySelector('.airk-appearance-toggle');
    let mode = 'airk';
    let pending = false;
    window.addEventListener('message', ({data}) => {
        if (data?.type !== 'appearance.state' || (data.mode !== 'airk' && data.mode !== 'vscode')) return;
        mode = data.mode;
        document.body.dataset.airkAppearance = mode;
        toggle.setAttribute('aria-pressed', String(mode === 'airk'));
        toggle.title = mode === 'airk' ? 'Switch to the VS Code theme' : 'Use AIRK style';
        pending = false;
        toggle.removeAttribute('aria-busy');
        toggle.disabled = false;
    });
    toggle.addEventListener('click', () => {
        if (pending) return;
        pending = true;
        toggle.setAttribute('aria-busy', 'true');
        api.postMessage({type:'appearance.set',mode:mode === 'airk' ? 'vscode' : 'airk'});
    });
    api.postMessage({type:'appearance.ready'});
}
</script>`;
}
