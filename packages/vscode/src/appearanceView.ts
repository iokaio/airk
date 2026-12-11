// SPDX-License-Identifier: Apache-2.0
import { appearanceScript, appearanceStyle, appearanceTitles, workbenchStyle } from './appearanceAssets';

export function appearanceStyles(nonce: string, includeWorkbench = false): string {
    return `<style nonce="${nonce}">${includeWorkbench ? workbenchStyle : ''}\n${appearanceStyle}</style>`;
}

/** Host pages include this immediately after <body> and use their existing VS Code API handle. */
export function appearanceHeader(nonce: string, title: keyof typeof appearanceTitles): string {
    return `${appearanceTitles[title]}
<script nonce="${nonce}">${appearanceScript}
const initializeAirkAppearance = AirkAppearance.initializeEditorAppearance;
</script>`;
}
