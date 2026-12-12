// SPDX-License-Identifier: Apache-2.0
import { appearanceScript, appearanceStyle, appearanceTitles, workbenchStyle, type AppearanceMode } from './appearanceAssets';
export type { AppearanceMode } from './appearanceAssets';

export function appearanceStyles(nonce: string, includeWorkbench = false): string {
    return `<style nonce="${nonce}">${includeWorkbench ? workbenchStyle : ''}\n${appearanceStyle}</style>`;
}

/** Inline the saved mode before the renderer receives its first host message. */
export function appearanceAttribute(mode: AppearanceMode): string {
    return `data-airk-appearance="${mode}"`;
}

/** Host pages include this immediately after <body> and use their existing VS Code API handle. */
export function appearanceHeader(nonce: string, title: keyof typeof appearanceTitles, mode: AppearanceMode = 'dark'): string {
    return `${appearanceTitles[title][mode]}
<script nonce="${nonce}">${appearanceScript}
const initializeAirkAppearance = AirkAppearance.initializeEditorAppearance;
</script>`;
}
