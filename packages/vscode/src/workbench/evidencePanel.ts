// SPDX-License-Identifier: Apache-2.0
import { ToolCallError, type AirkctlToolSession, type ToolTransport } from '../airkctl/tools';
import type { EvidenceMessage, SearchState } from './contracts';
import {
    checkEvidenceCitations, continuationOf, evidencePayload, selectedEvidenceIndexes,
    type EvidenceInput, type EvidenceObservation, type EvidenceRequest, type VerifiedRead,
} from './evidenceReads';

type EvidenceState = NonNullable<SearchState['evidence']>;
type ReadAction = Exclude<EvidenceMessage, { type: 'evidence.export' }>;

/** Owns only the Evidence form lifetime. The session and native service own admission. */
export class WorkbenchEvidenceController {
    private transport?: AirkctlToolSession;
    private next?: { request: EvidenceRequest; scope: string };
    private generation = 0;

    constructor(private readonly deps: {
        readScope(): unknown;
        scopeArguments(): EvidenceInput;
        transport(): AirkctlToolSession;
        current(): EvidenceState | undefined;
        changed(state: EvidenceState): void;
    }) {}

    cancel() {
        this.generation++;
        this.transport?.close();
        this.transport = undefined;
        this.next = undefined;
    }

    async run(message: ReadAction) {
        if (this.transport) return;
        const generation = ++this.generation;
        const binding = JSON.stringify(this.deps.readScope());
        const prior = this.next;
        const observations: EvidenceObservation[] = message.type === 'evidence.next'
            ? [...(this.deps.current()?.observations ?? [])] : [];
        this.next = undefined;
        this.deps.changed({ busy: true, observations });
        let transport: AirkctlToolSession | undefined;
        try {
            if (!binding || message.type === 'evidence.next' && prior?.scope !== binding) {
                throw new Error('Reapply the intended workspace scope before reading evidence.');
            }
            const scope = this.deps.scopeArguments();
            transport = this.deps.transport();
            this.transport = transport;
            const read = async (request: EvidenceRequest) => {
                const result = await readEditorEvidence(transport!, request, scope);
                if (generation !== this.generation || binding !== JSON.stringify(this.deps.readScope())) throw new Error('The workspace scope changed during the read.');
                observations.push(result.observation);
                this.deps.changed({ busy: true, observations: [...observations] });
                return result;
            };
            if (message.type === 'evidence.check') {
                const batch = await checkEvidenceCitations(message.source, input => read(message.indexId
                    ? { ...input, arguments: { ...input.arguments, index_ids: [message.indexId] } } : input));
                if (generation === this.generation) this.deps.changed({ busy: false, observations, batch });
            } else {
                const input = message.type === 'evidence.read' ? message.input : prior?.request;
                if (!input) throw new Error('The native continuation is no longer available.');
                const result = await read(input);
                const cursor = continuationOf(result.payload);
                if (cursor) this.next = { scope: binding, request: { ...input, arguments: { ...input.arguments, cursor } } };
                this.deps.changed({ busy: false, observations, hasNext: !!this.next });
            }
        } catch (error) {
            if (generation === this.generation) this.deps.changed({ busy: false, observations, error: error instanceof Error ? error.message : String(error) });
        } finally {
            transport?.close();
            if (this.transport === transport) this.transport = undefined;
        }
    }
}

/** The request and response on the actual framed editor session, before view projection. */
export async function readEditorEvidence(
    transport: ToolTransport,
    input: EvidenceRequest,
    scope: EvidenceInput,
    timeoutMs = 90000,
): Promise<VerifiedRead> {
    const { index_ids: admitted } = scope;
    const indexIds = Array.isArray(admitted) ? selectedEvidenceIndexes(input, admitted) : undefined;
    const { index_ids: _selected, ...native } = input.arguments;
    const args = input.tool === 'airk_query_scope' ? native : { ...native, ...scope, index_ids: indexIds };
    const request = { name: input.tool, arguments: input.tool === 'airk_query_scope' ? args : { ...args, response_mode: 'full' } };
    try {
        const response = await transport.request('tools/call', request, timeoutMs);
        return { observation: { request, response }, payload: evidencePayload(response) ?? {} };
    } catch (error) {
        if (!(error instanceof ToolCallError) || !error.result) throw error;
        return { observation: { request, response: error.result }, payload: {} };
    }
}
