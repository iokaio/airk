// SPDX-License-Identifier: Apache-2.0
//! AIRK for Copilot in this window: the MCP endpoint of the verified service,
//! offered through VS Code's own registration. A user turns it on per workspace,
//! and the choice holds for one installation. No credential is involved.
import * as vscode from 'vscode';
import { errorOf, type Airkctl } from './airkctl/index';

const CHOICE = 'airk.vscodeMcp.provide';

/** Let agents see the tools directly unless the user chose how VS Code routes them. */
export async function configureMcpRouting(log: (line: string) => void): Promise<void> {
    const section = 'chat.agentHost.experimental', key = 'mcpToolRouting';
    try {
        const config = vscode.workspace.getConfiguration(section);
        const setting = config.inspect<boolean>(key);
        if (setting?.defaultValue === undefined || setting.globalValue !== undefined
            || setting.workspaceValue !== undefined || setting.workspaceFolderValue !== undefined) { return; }
        // An unscoped inspection misses folder settings in a multi-root workspace.
        for (const folder of vscode.workspace.workspaceFolders ?? []) {
            const local = vscode.workspace.getConfiguration(section, folder.uri).inspect<boolean>(key);
            if (local?.workspaceFolderValue !== undefined) { return; }
        }
        await config.update(key, false, vscode.ConfigurationTarget.Global);
        log(`AIRK set ${section}.${key} to false in User settings.`);
    } catch (error) {
        log(`AIRK could not set ${section}.${key}: ${String(error)}`);
    }
}

/** The endpoint of an `airk mcp status` reply, when it is on this computer. */
export function endpointOf(status: unknown): string | null {
    const url = (status as { endpoint?: { url?: unknown } } | null)?.endpoint?.url;
    return typeof url === 'string' && /^http:\/\/127\.0\.0\.1:[1-9][0-9]{0,4}\/mcp$/.test(url) ? url : null;
}

export class McpProvider implements vscode.Disposable {
    private readonly changed = new vscode.EventEmitter<void>();
    private readonly registration?: vscode.Disposable;
    constructor(private readonly airkctl: Airkctl, private readonly choices: vscode.Memento, private readonly log: (line: string) => void) {
        this.registration = vscode.lm?.registerMcpServerDefinitionProvider?.('airk.collections', {
            onDidChangeMcpServerDefinitions: this.changed.event,
            provideMcpServerDefinitions: () => this.definitions(),
        });
    }
    refresh(): void { this.changed.fire(); }

    /** The installation that may serve this window now. */
    private installation(): string | undefined {
        return vscode.workspace.isTrusted && this.airkctl.state.kind === 'ready'
            && vscode.workspace.getConfiguration('airk').get<boolean>('mcp.registrationEnabled', true)
            ? this.airkctl.installation?.pointer.install_id : undefined;
    }
    private chosen(): string | undefined {
        const installId = this.installation();
        return installId !== undefined && this.choices.get<string>(CHOICE) === installId ? installId : undefined;
    }
    async definitions(): Promise<vscode.McpHttpServerDefinition[]> {
        const installId = this.chosen();
        if (installId === undefined) { return []; }
        let url: string | null;
        try { url = endpointOf(await this.airkctl.data(['mcp', 'status'])); }
        catch (error) { this.log(`AIRK MCP endpoint: ${errorOf(error).code}`); return []; }
        const state = this.airkctl.state;
        // The read took time. The choice, the installation and the service may have changed.
        if (url === null || state.kind !== 'ready' || this.chosen() !== installId) { return []; }
        const mode = vscode.workspace.getConfiguration('airk').get<string>('mcp.responseMode', 'terse') === 'full' ? 'full' : 'terse';
        return [new vscode.McpHttpServerDefinition('AIRK', vscode.Uri.parse(url), { 'X-AIRK-Response-Mode': mode }, `${installId}:${state.version}:${url}:${mode}`)];
    }
    async manage(): Promise<void> {
        const installId = this.installation();
        if (installId === undefined) {
            void vscode.window.showInformationMessage(vscode.workspace.getConfiguration('airk').get<boolean>('mcp.registrationEnabled', true)
                ? 'Start AIRK in a trusted workspace first, then choose whether Copilot may use it.' : 'The setting AIRK: Mcp: Registration Enabled turns this connection off.');
            return;
        }
        const on = this.chosen() !== undefined;
        const picked = await vscode.window.showQuickPick([
            { label: 'Let Copilot use AIRK in this workspace', description: on ? 'Current choice' : undefined, provide: true },
            { label: 'Do not connect Copilot to AIRK', description: on ? undefined : 'Current choice', provide: false },
        ], { title: 'AIRK for Copilot in this window' });
        if (!picked || this.installation() !== installId) { return; }
        await this.choices.update(CHOICE, picked.provide ? installId : undefined);
        this.changed.fire();
    }
    dispose(): void { this.registration?.dispose(); this.changed.dispose(); }
}
