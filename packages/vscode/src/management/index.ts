// SPDX-License-Identifier: Apache-2.0
import * as vscode from 'vscode';
import type { Airkctl } from '../airkctl';
import type { AirkctlExplorerHost } from '../airkctl/features/explorerHost';
import { type CopilotRegistration, type ManagementScreen } from './contracts';
import { ManagementController, type ManagementSetupSource } from './panel';
import { registerImpactManagement, type ScreenEvidenceSink } from './impact/impact';
import { WorkbenchHelpPanel } from './helpPanel';

const COMMANDS: Readonly<Record<string, ManagementScreen | 'help'>> = {
    'airk.management2.open': 'overview',
    'airk.management2.indexes': 'indexes',
    'airk.management2.jobs': 'jobs',
    'airk.management2.service': 'service',
    'airk.management2.workspace': 'workspace',
    'airk.management2.agents': 'agents',
    'airk.management2.records': 'records',
    'airk.management2.scoring': 'scoring',
    'airk.management2.help': 'help',
};

/** Registers the distinct native management view and its real command entry points. */
export function registerManagementVscode(context: vscode.ExtensionContext, host: AirkctlExplorerHost, airkctl: Airkctl,
    openFeedback: () => Promise<void>, addScreenEvidence: ScreenEvidenceSink,
    copilot?: { registration(): Promise<CopilotRegistration>; manage(): Promise<void> },
    setup?: ManagementSetupSource) {
    const controller = new ManagementController(context, host, airkctl, openFeedback, copilot, setup);
    const help = new WorkbenchHelpPanel(context, airkctl);
    const registration = vscode.Disposable.from(
        help,
        controller,
        registerImpactManagement(host, airkctl, addScreenEvidence),
        vscode.commands.registerCommand('airk.management2.readScoringStatus', () => controller.readScoringStatus()),
        ...Object.entries(COMMANDS).map(([command, screen]) => vscode.commands.registerCommand(command, (guide?: unknown) => screen === 'help' ? help.open(guide) : controller.open(screen))),
    );
    return Object.assign(registration, {
        focusIndex: controller.openFocused.bind(controller),
        openIndexSetup: controller.openIndexSetup.bind(controller),
        openFolderDefault: controller.openFolderDefault.bind(controller),
    });
}
