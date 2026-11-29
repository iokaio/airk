// SPDX-License-Identifier: Apache-2.0
// Host side of the agent facts (step 5.2): one call through the window's evidence session, which sends
// `airkctl tools call <tool> --args <json>` with the reviewed selection named, exactly as every other
// read does. Used by the Explorer controller and the Workbench view so both show the same reply.
import { READ_TRANSPORT_DEADLINE_MS } from './generated/arbiterBudget';
import { agentFactFailure, agentFactView, AgentFactInputError, type AgentFactRequest, type AgentFactView } from './agentFacts';
import { explorerError } from './explorerErrors';
import { EvidenceFailure, type EvidenceReadPort } from './explorerEvidenceCore';
import { readResultBody } from './sourceVerification';

export interface AgentFactCall { readonly view: AgentFactView; readonly payload: Record<string, unknown> }

/** Map an input refusal to the Explorer's own error, keeping the message the person must act on. */
export function invalidAgentFactInput(error: unknown): unknown {
    return error instanceof AgentFactInputError ? new EvidenceFailure(explorerError('INVALID_MESSAGE', error.message)) : error;
}

/** Run one tool read. A refusal that carries the native reply returns its view; transport failures throw. */
export async function runAgentFact(session: EvidenceReadPort, request: AgentFactRequest, supersede?: string): Promise<AgentFactCall> {
    try {
        const result = await session.call(request.tool, request.arguments, { timeout: READ_TRANSPORT_DEADLINE_MS, ...(supersede ? { supersede } : {}) });
        return { view: agentFactView(request, result.payload, result.rawPayload ?? result.payload), payload: result.rawPayload ?? result.payload };
    } catch (error) {
        if (error instanceof EvidenceFailure && error.nativeResponse) {
            const body = error.nativePayload && Object.keys(error.nativePayload).length ? error.nativePayload : readResultBody(error.nativeResponse);
            return { view: agentFactFailure(request, body, error.nativeResponse), payload: error.nativeResponse };
        }
        throw error;
    }
}
