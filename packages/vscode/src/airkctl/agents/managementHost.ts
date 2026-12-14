// SPDX-License-Identifier: Apache-2.0
import * as vscode from 'vscode';
import type { Airkctl } from '..';
import type { AgentManagementMessage, ManagementReadiness, NativeObservation } from '../../management/contracts';
import type { ErrorLine } from '../../generated/i2';
import { SessionError } from '../session';
import { agentActionErrors, agentEntries, connectArgv, listArgv, removeArgv, repairArgv, requireEntryRemoval } from './index';
import { runAgentCommand, settingsApplyInput } from './management';

type Observation = (operation: string, input: unknown, output: unknown, status: number | null, ok: boolean,
    error?: string, nativeError?: ErrorLine) => NativeObservation;

type ActivityRemovalTarget = { sessionLabel: string; folderLabel: string };

/** The agent screen's trusted native command and reviewed-selection owner. */
export class AgentManagementHost {
    private trailGeneration = 0;
    private trailPreview?: { index: string; session: string; review: string; count: number; target: ActivityRemovalTarget };

    constructor(private readonly airkctl: Airkctl, private readonly folders: () => string[],
        private readonly readiness: () => ManagementReadiness, private readonly observation: Observation) {}

    list(folders: readonly string[]): Promise<NativeObservation> {
        return this.agentCommand('agents.list', listArgv(folders, false));
    }

    applySettings(body: unknown): Promise<NativeObservation> {
        return this.agentCommand('agents.settings_apply', ['settings', 'apply'], settingsApplyInput(body));
    }

    private async agentCommand(operation: string, argv: readonly string[], stdin?: string, reviewedList?: NativeObservation): Promise<NativeObservation> {
        const input = { argv: [...argv, '--output', 'json'], ...(stdin === undefined ? {} : { stdin }),
            ...(reviewedList === undefined ? {} : { reviewedList: reviewedList.input }) };
        const history = reviewedList === undefined ? {} : { reviewedList: reviewedList.output };
        let result: unknown;
        try {
            result = await runAgentCommand(this.airkctl, argv, stdin);
            const output = reviewedList === undefined ? result : { ...history, result };
            const errors = operation === 'agents.repair' || operation === 'agents.remove' ? agentActionErrors(result) : [];
            return this.observation(operation, input, output, null, errors.length === 0, errors.join('\n'));
        } catch (error) {
            const commandError = error as { code?: string; result?: { error?: ErrorLine }; message?: string };
            const output = { ...history, code: commandError.code, result: commandError.result ?? result };
            const message = error instanceof SessionError && error.outcomeUnknown
                ? 'session_outcome_unknown' : commandError.message ?? String(error);
            return this.observation(operation, input, output, null, false, message, commandError.result?.error);
        }
    }

    async agent(message: AgentManagementMessage, active: () => boolean = () => true,
        target?: ActivityRemovalTarget): Promise<NativeObservation> {
        const ready = this.readiness();
        if (!ready.trusted || !ready.nativeEnabled || ready.service !== 'ready') throw new Error('AIRK agent management is unavailable.');
        const folders = this.folders();
        if ('project' in message && message.project !== undefined && !folders.includes(message.project))
            throw new Error('Choose an open workspace folder.');
        switch (message.type) {
            case 'agent-skills': return this.agentCommand('agents.skills', ['agents','skills','list','--agent',message.agent]);
            case 'agent-skill-change': {
                const { agent, skill, action, expected_revision } = message.change;
                return this.agentCommand('agents.skills', ['agents','skills',action,'--agent',agent,'--skill',skill,'--expected-revision',expected_revision]);
            }
            case 'agent-level': return this.agentCommand('agents.permission', ['settings','permission',message.agent,'show']);
            case 'agent-level-change': {
                const { agent, expected_revision, change } = message.update;
                const action = (change.action === 'save' ? change.level : change.action).replaceAll('_','-');
                return this.agentCommand('agents.permission', ['settings','permission',agent,action,'--expected-revision',expected_revision,
                    ...(change.action === 'acknowledge_full_access' ? ['--accept-risk'] : [])]);
            }
            case 'agent-connect':
                return this.agentCommand('agents.connect', connectArgv(message.client, message.project));
            case 'agent-manual':
                return this.agentCommand('agents.manual', ['agents', 'manual', '--client', message.client, '--project-folder', message.project]);
            case 'agent-repair': {
                if (!folders.length) throw new Error('Open a workspace folder to repair its agent entries.');
                const listed = await this.list(folders);
                if (!active()) throw new Error('The reviewed connections changed.');
                return this.agentCommand('agents.repair', repairArgv(folders), undefined, listed);
            }
            case 'agent-disconnect':
                if (!folders.length) throw new Error('Open a workspace folder to disconnect its agent entries.');
                return this.disconnectAgents(folders, active);
            case 'agent-hooks':
                return this.agentCommand('agents.hooks', ['agents', 'hooks', message.action, '--client', message.client]);
            case 'agent-sessions':
                return this.trailSessions(message, active, target);
            case 'agent-silence':
                return this.agentCommand('agents.silence', ['agents', 'silence', ...(message.project ? [message.project] : []),
                    ...(message.action === 'remove' ? ['--remove'] : [])]);
            case 'agent-clients':
                return this.agentCommand('workbench.clients', ['workbench', 'clients']);
        }
    }

    private async trailSessions(message: Extract<AgentManagementMessage, { type: 'agent-sessions' }>, active: () => boolean,
        target?: ActivityRemovalTarget): Promise<NativeObservation> {
        const generation = ++this.trailGeneration;
        const argv = ['agents', 'sessions', '--index', message.index];
        if (message.after) argv.push('--after', message.after);
        if (message.session) argv.push('--clear', '--session', message.session);
        if (message.review) {
            const preview = this.trailPreview;
            if (!preview || preview.index !== message.index || preview.session !== message.session || preview.review !== message.review)
                throw new Error('Review the current native removal preview first.');
            const { sessionLabel, folderLabel } = preview.target;
            const approved = await vscode.window.showWarningMessage(
                'Remove ' + preview.count + ' saved activity ' + (preview.count === 1 ? 'event' : 'events') + '?',
                { modal: true, detail: 'Session: ' + sessionLabel + '\nFolder: ' + folderLabel }, 'Remove reviewed activity');
            if (approved !== 'Remove reviewed activity') return this.observation('agents.sessions.cancelled',
                { index: message.index, session: message.session, review: message.review }, null, null, true);
            const ready = this.readiness();
            if (!active() || this.trailGeneration !== generation || this.trailPreview !== preview
                || !ready.trusted || !ready.nativeEnabled || ready.service !== 'ready')
                throw new Error('AIRK permissions or the reviewed selection changed.');
            this.trailPreview = undefined;
            argv.push('--review', message.review);
            return this.agentCommand('agents.sessions.apply', argv);
        }
        this.trailPreview = undefined;
        if (message.session && !target) throw new Error('Check saved sessions and select the session again.');
        const observation = await this.agentCommand(message.session ? 'agents.sessions.preview' : 'agents.sessions', argv);
        if (observation.ok && message.session && target && generation === this.trailGeneration) {
            const preview = observation.output as { review?: unknown; index_id?: unknown;
                plan?: { session_id?: unknown; event_count?: unknown } } | null;
            if (preview?.index_id !== message.index || preview.plan?.session_id !== message.session
                || typeof preview.review !== 'string' || !/^[0-9a-f]{32}$/.test(preview.review)
                || typeof preview.plan.event_count !== 'number' || !Number.isSafeInteger(preview.plan.event_count)
                || preview.plan.event_count <= 0) throw new Error('AIRK returned a different removal preview.');
            this.trailPreview = { index: message.index, session: message.session, review: preview.review,
                count: preview.plan.event_count, target };
        }
        return observation;
    }

    private async disconnectAgents(folders: readonly string[], active: () => boolean): Promise<NativeObservation> {
        try { requireEntryRemoval(this.airkctl); }
        catch (error) {
            return this.observation('agents.remove', { folders }, null, null, false,
                error instanceof Error ? error.message : String(error));
        }
        const listed = await this.agentCommand('agents.list', listArgv(folders, false));
        if (!listed.ok) return this.observation('agents.remove', { folders }, { reviewedList: listed.output },
            null, false, listed.error, listed.nativeError);
        const entries = agentEntries(listed.output);
        if (!entries.length) return this.observation('agents.remove', { folders }, { reviewedList: listed.output }, null, true);
        if (!active()) throw new Error('The reviewed connections changed.');
        const labels: Readonly<Record<string, string>> = {
            claude: 'Claude Code', codex: 'Codex', vscode: 'GitHub Copilot', copilot: 'GitHub Copilot',
        };
        const items = entries.map(entry => ({
            label: Object.hasOwn(labels, entry.agent) ? labels[entry.agent] : 'AIRK agent connection',
            description: entry.file,
            detail: entry.scope === 'project' ? 'Workspace configuration' : 'User configuration',
            entry,
        }));
        const selected = await vscode.window.showQuickPick(items, { title: 'Disconnect AIRK agents',
            placeHolder: 'Choose the agent connections to remove', canPickMany: true });
        if (!selected?.length) return listed;
        const answer = await vscode.window.showWarningMessage('Disconnect the selected AIRK agents?',
            { modal: true, detail: selected.map(item => item.label + ' · ' + item.description).join('\n') }, 'Disconnect agents');
        if (answer !== 'Disconnect agents') return listed;
        const ready = this.readiness();
        if (!active() || !ready.trusted || !ready.nativeEnabled || ready.service !== 'ready'
            || folders.some(folder => !this.folders().includes(folder)))
            throw new Error('The workspace changed during agent entry review.');
        return this.agentCommand('agents.remove', removeArgv(folders, selected.map(item => item.entry)), undefined, listed);
    }
}
