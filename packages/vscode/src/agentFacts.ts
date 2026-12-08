// SPDX-License-Identifier: Apache-2.0
// The four agent facts shown to people (docs/history/campaigns/arbiter/back-to-rust.md §10.4, step 5.2): the tests that
// cover a file or symbol (`airk_covering_tests`, `airk.agent.tests/1`), what belongs with a file or
// symbol (`airk_related_code`, `airk.agent.related/1`), the session map (`airk_session_map`,
// `airk.agent.map/1`) and the client sessions AIRK tracks (`airk agents sessions`). The Explorer and
// the Workbench build the same request and map the same reply through this module, so a person sees
// exactly what an agent was given. Pure: no host, browser or Node imports. Index text only ever
// becomes strings here; the renderer shows it as text, never as markup.
//
// Every field of a reply is either shown or kept in `nativeResult`, the complete native reply, and
// every cut the reply reports (more_links, more, dropped, limit_reached, cuts, examination_truncated)
// becomes a sentence in `cuts` so a subset is never presented as the whole.

type Value = Record<string, unknown>;
const obj = (value: unknown): Value => value && typeof value === 'object' && !Array.isArray(value) ? value as Value : {};
const text = (value: unknown, max = 4096): string | undefined => typeof value === 'string' ? value.slice(0, max) : undefined;
const count = (value: unknown): number | undefined => typeof value === 'number' && Number.isSafeInteger(value) && value >= 0 ? value : undefined;

/** The native tool of each read; a read names its tool and nothing else. */
export const AGENT_TOOLS = { tests: 'airk_covering_tests', related: 'airk_related_code', map: 'airk_session_map' } as const;
export type AgentToolRead = keyof typeof AGENT_TOOLS;
export type AgentFactRead = AgentToolRead | 'sessions';
export type AgentTool = typeof AGENT_TOOLS[AgentToolRead];
export const AGENT_SCHEMAS: Readonly<Record<AgentToolRead, string>> = Object.freeze({ tests: 'airk.agent.tests/1', related: 'airk.agent.related/1', map: 'airk.agent.map/1' });
/** Written into a Workbench turn's `request` so the turn is recognized and rendered from its reply alone. */
export const AGENT_REQUEST_SCHEMA = 'airk.agent.request/1';
export const MAP_FOCI = ['full', 'components', 'testing'] as const;
export type MapFocus = typeof MAP_FOCI[number];
export const RELATED_PURPOSES = ['change', 'trace'] as const;
export type RelatedPurpose = typeof RELATED_PURPOSES[number];
/** `airk agents sessions`; the one read here that is not a tool call. */
export const SESSIONS_ARGV: readonly string[] = ['agents', 'sessions', '--output', 'json'];
export const MAX_TARGET_BYTES = 512, MAX_CHANGE_BYTES = 1024, MAX_PATH_CHARS = 1024;

export interface AgentFactInput {
    readonly read: AgentToolRead;
    /** Collection-relative indexed path of the code (tests, related). */
    readonly path?: string;
    /** With a path, the line of the definition: the related target becomes `path:line`. */
    readonly line?: number;
    /** A name the file defines (tests narrow to it) or a symbol to look up (related). */
    readonly symbol?: string;
    /** Related only: what is to be changed, in place of a target. */
    readonly change?: string;
    readonly purpose?: RelatedPurpose;
    readonly detail?: boolean;
    readonly focus?: MapFocus;
}
export interface AgentFactRequest { readonly read: AgentToolRead; readonly tool: AgentTool; readonly arguments: Record<string, unknown> }
/** A request refused before anything is sent; the message is shown to the person. */
export class AgentFactInputError extends Error { constructor(message: string) { super(message); this.name = 'AgentFactInputError'; } }

const bytes = (value: string) => new TextEncoder().encode(value).length;
const CONTROL = /[\u0000-\u001f\u007f]/;
function cleanText(value: string | undefined, label: string, maxBytes: number): string | undefined {
    const trimmed = value?.trim();
    if (!trimmed) { return undefined; }
    if (CONTROL.test(trimmed)) { throw new AgentFactInputError(`${label} contains a control character.`); }
    if (bytes(trimmed) > maxBytes) { throw new AgentFactInputError(`${label} exceeds ${maxBytes} bytes.`); }
    return trimmed;
}
/** An indexed path is collection-relative with forward slashes; the native tools refuse anything else. */
export function relativeIndexedPath(value: string | undefined): string | undefined {
    const trimmed = value?.trim();
    if (!trimmed) { return undefined; }
    if (trimmed.length > MAX_PATH_CHARS || CONTROL.test(trimmed) || trimmed.includes('\\') || trimmed.startsWith('/') || /^[A-Za-z]:/.test(trimmed)
        || trimmed.split('/').some(part => part === '..' || part === '.' || part === '')) {
        throw new AgentFactInputError('Give a collection-relative indexed path with forward slashes, never an absolute path.');
    }
    return trimmed;
}

/** The exact native arguments of one read. Only given fields are sent, as `airkctl tests`, `related` and `map` do. */
export function agentFactRequest(input: AgentFactInput): AgentFactRequest {
    const path = relativeIndexedPath(input.path);
    const symbol = cleanText(input.symbol, 'The symbol', MAX_TARGET_BYTES);
    if (input.line !== undefined && (!Number.isSafeInteger(input.line) || input.line < 1)) { throw new AgentFactInputError('A line is a whole number from 1.'); }
    switch (input.read) {
        case 'tests': {
            if (!path) { throw new AgentFactInputError('Choose an indexed source file to find its covering tests.'); }
            return { read: 'tests', tool: AGENT_TOOLS.tests, arguments: { path, ...(symbol ? { symbol } : {}) } };
        }
        case 'related': {
            const change = cleanText(input.change, 'The change', MAX_CHANGE_BYTES);
            if (change && (path || symbol || input.line !== undefined)) { throw new AgentFactInputError('Give a target or a described change, not both.'); }
            if (!change && !path && !symbol) { throw new AgentFactInputError('Choose an indexed source file, name a symbol, or describe a change.'); }
            if (input.purpose !== undefined && !RELATED_PURPOSES.includes(input.purpose)) { throw new AgentFactInputError('The purpose is change or trace.'); }
            // One string names the target: a path:line from an outline row, a symbol the person typed, else the file.
            const target = change ? undefined : path && input.line !== undefined ? `${path}:${input.line}` : symbol ?? path;
            if (target && bytes(target) > MAX_TARGET_BYTES) { throw new AgentFactInputError(`The target exceeds ${MAX_TARGET_BYTES} bytes.`); }
            return { read: 'related', tool: AGENT_TOOLS.related, arguments: { ...(target ? { target } : {}), ...(change ? { change } : {}),
                ...(input.purpose ? { purpose: input.purpose } : {}), ...(input.detail ? { detail: true } : {}) } };
        }
        case 'map': {
            if (input.focus !== undefined && !MAP_FOCI.includes(input.focus)) { throw new AgentFactInputError('The focus is full, components or testing.'); }
            return { read: 'map', tool: AGENT_TOOLS.map, arguments: { focus: input.focus ?? 'full' } };
        }
    }
}

export interface AgentFactRow {
    readonly title: string;
    /** `path:start–end`; the location the row is about. */
    readonly location?: string;
    readonly tags: readonly string[];
    readonly lines: readonly string[];
}
export interface AgentFactSection { readonly title: string; readonly rows: readonly AgentFactRow[]; readonly empty?: string }
export interface AgentFactView {
    readonly read: AgentFactRead;
    /** Native tool, or `airk agents sessions`. */
    readonly source: string;
    readonly schema?: string;
    /** The arguments sent, or the argv run. */
    readonly requested: unknown;
    readonly headline: string;
    readonly facts: readonly { readonly label: string; readonly value: string }[];
    readonly sections: readonly AgentFactSection[];
    /** The map text itself, shown as preformatted text. */
    readonly text?: string;
    /** Every cut, drop, limit and unchecked location the reply reports, as sentences. */
    readonly cuts: readonly string[];
    readonly note?: string;
    /** A typed native refusal (`invalid_input`, `scope_refused`, `index_unavailable`) or a failed command. */
    readonly error?: { readonly code?: string; readonly message?: string };
    readonly nativeResult: Value;
}

const MAX_ROWS = 256;
function rows<T>(value: unknown, cuts: string[], label: string): T[] {
    const all = Array.isArray(value) ? value : [];
    if (all.length > MAX_ROWS) { cuts.push(`${all.length - MAX_ROWS} ${label} beyond the first ${MAX_ROWS} are not shown here; the complete native response holds them.`); }
    return all.slice(0, MAX_ROWS) as T[];
}
const names = (value: unknown): string[] => (Array.isArray(value) ? value : []).flatMap(entry => typeof entry === 'string' ? [entry.slice(0, 512)] : []);
const plural = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;
const label = (value: unknown) => (text(value, 128) ?? '').replaceAll('_', ' ');
function range(value: unknown): string | undefined {
    const span = obj(value), start = count(span.start), end = count(span.end);
    return start === undefined ? undefined : end === undefined || end === start ? `${start}` : `${start}–${end}`;
}
const where = (path: unknown, lines?: string) => { const name = text(path, 1024); return name ? lines ? `${name}:${lines}` : name : undefined; };
function settings(value: unknown): { label: string; value: string }[] {
    const stamp = obj(value);
    if (!Object.keys(stamp).length) { return []; }
    return [{ label: 'Settings', value: [text(stamp.profile, 128) ? `profile ${text(stamp.profile, 128)}` : 'no profile', text(stamp.digest, 128) ? `digest ${text(stamp.digest, 128)!.slice(0, 16)}` : '',
        text(stamp.label, 256) ? `label ${text(stamp.label, 256)}` : ''].filter(Boolean).join(' · ') }];
}
function commandRows(value: unknown, cuts: string[]): AgentFactRow[] {
    return rows<Value>(value, cuts, 'commands').map(entry => {
        const command = obj(entry), selects = names(command.selects), preconditions = names(command.preconditions);
        return { title: text(command.command, 4096) ?? '(no command)',
            tags: [...(text(command.trust, 64) ? [`trust ${label(command.trust)}`] : []), ...(text(command.project, 1024) ? [`project ${text(command.project, 1024)}`] : [])],
            lines: [...(selects.length ? [`selects ${selects.join(', ')}`] : []), ...preconditions.map(item => `precondition: ${item}`)] };
    });
}
function testRows(value: unknown, cuts: string[]): AgentFactRow[] {
    return rows<Value>(value, cuts, 'test files').map(entry => {
        const link = obj(entry), uses = names(link.uses), tests = names(link.tests);
        return { title: text(link.path, 1024) ?? '(no path)', location: where(link.path),
            tags: [...(text(link.evidence, 64) ? [`evidence ${label(link.evidence)}`] : []), ...(text(link.confidence, 64) ? [`confidence ${label(link.confidence)}`] : []),
                ...(text(link.framework, 128) ? [text(link.framework, 128)!] : [])],
            lines: [...(uses.length ? [`uses ${uses.join(', ')}`] : []), ...(tests.length ? [`tests ${tests.join(', ')}`] : [])] };
    });
}

function testsView(request: AgentFactRequest, payload: Value, cuts: string[]): Pick<AgentFactView, 'headline' | 'facts' | 'sections' | 'note'> {
    const target = obj(payload.target), path = text(target.path, 1024) ?? String(request.arguments.path ?? ''), symbol = text(target.symbol, 512);
    const links = testRows(payload.links, cuts), commands = commandRows(payload.commands, cuts);
    const more = count(payload.more_links) ?? 0, examined = count(payload.examined);
    if (more > 0) { cuts.push(`${plural(more, 'further test file')} also ${more === 1 ? 'links' : 'link'} to this target and ${more === 1 ? 'is' : 'are'} not listed.`); }
    if (payload.examination_truncated === true) { cuts.push('The examination of test files stopped at its bound; a missing link here does not show that no test covers this code.'); }
    return {
        headline: `Covering tests for ${path}${symbol ? ` · ${symbol}` : ''}`,
        facts: [{ label: 'Target', value: `${path}${symbol ? ` · symbol ${symbol}` : ''}` }, ...(text(payload.role, 64) ? [{ label: 'Role of the file', value: label(payload.role) }] : []),
            ...(text(payload.language, 128) ? [{ label: 'Language', value: text(payload.language, 128)! }] : []),
            ...(text(payload.catalog_entry, 256) ? [{ label: 'Test-run catalog entry', value: text(payload.catalog_entry, 256)! }] : []),
            ...(names(payload.symbols).length ? [{ label: 'Symbols sought', value: names(payload.symbols).join(', ') }] : []),
            ...(examined !== undefined ? [{ label: 'Test files examined', value: String(examined) }] : []), ...settings(payload.settings)],
        sections: [{ title: 'Test files', rows: links, empty: 'No test file links to this code. Tests that reach it through HTTP or reflection are not seen.' },
            { title: 'Commands that run only these tests', rows: commands, empty: 'No test command is known for this code.' }],
        ...(text(payload.note, 2048) ? { note: text(payload.note, 2048) } : {}),
    };
}

function relatedView(request: AgentFactRequest, payload: Value, cuts: string[]): Pick<AgentFactView, 'headline' | 'facts' | 'sections' | 'note'> {
    const target = obj(payload.target), targetPath = text(target.path, 1024), outcome = text(payload.outcome, 64);
    const locations = rows<Value>(payload.locations, cuts, 'locations').map((entry): AgentFactRow => {
        const location = obj(entry), span = range(location.range), live = text(location.live, 64), basis = text(location.basis, 64);
        return { title: text(location.name, 1024) ?? text(location.path, 1024) ?? '(unnamed)', ...(where(location.path, span) ? { location: where(location.path, span) } : {}),
            tags: [...(text(location.role, 64) ? [label(location.role)] : []), ...(text(location.file_role, 64) ? [`file ${label(location.file_role)}`] : []),
                ...(basis ? [basis === 'candidate' ? 'candidate: more than one possible definition' : basis] : []), ...(live ? [`working file ${live}`] : [])],
            lines: text(location.why, 2048) ? [text(location.why, 2048)!] : [] };
    });
    const tests = rows<Value>(payload.tests, cuts, 'test files').map((entry): AgentFactRow => {
        const test = obj(entry), listed = names(test.tests);
        return { title: text(test.path, 1024) ?? '(no path)', location: where(test.path), tags: text(test.evidence, 64) ? [`evidence ${label(test.evidence)}`] : [], lines: listed.length ? [`tests ${listed.join(', ')}`] : [] };
    });
    const changed = names(payload.changed).map((path): AgentFactRow => ({ title: path, location: path, tags: [], lines: [] }));
    const more = count(payload.more) ?? 0, dropped = count(payload.dropped) ?? 0, limit = text(payload.limit_reached, 32);
    if (more > 0) { cuts.push(`${plural(more, 'further location')} ${more === 1 ? 'belongs' : 'belong'} with this target and ${more === 1 ? 'is' : 'are'} not listed.`); }
    if (dropped > 0) { cuts.push(`${plural(dropped, 'indexed location')} ${dropped === 1 ? 'was' : 'were'} left out because the working file no longer holds ${dropped === 1 ? 'it' : 'them'}.`); }
    if (limit === 'time') { cuts.push('The time limit was reached; the list may be incomplete.'); }
    else if (limit === 'size') { cuts.push('The reply size limit was reached; the list may be incomplete.'); }
    else if (limit) { cuts.push(`A limit was reached (${limit}); the list may be incomplete.`); }
    const unchecked = locations.filter(row => row.tags.includes('working file unchecked')).length;
    if (unchecked > 0) { cuts.push(`${plural(unchecked, 'location')} ${unchecked === 1 ? 'was' : 'were'} not confirmed against the working files (live checking is sampled or off).`); }
    const subject = targetPath ? `${targetPath}${range(target.range) ? `:${range(target.range)}` : ''}${text(target.name, 512) ? ` · ${text(target.name, 512)}` : ''}`
        : String(request.arguments.target ?? request.arguments.change ?? '');
    return {
        headline: `${text(payload.purpose, 32) === 'trace' ? 'Call path for' : 'Related to'} ${subject}`,
        facts: [...(text(payload.purpose, 32) ? [{ label: 'Purpose', value: label(payload.purpose) }] : []), ...(outcome ? [{ label: 'Outcome', value: label(outcome) }] : []),
            ...(subject ? [{ label: 'Target', value: subject }] : []), ...(text(payload.order, 32) ? [{ label: 'Order', value: text(payload.order, 32) === 'model' ? 'reordered by the local model' : 'by rule' }] : []),
            ...(text(payload.revision, 256) ? [{ label: 'Revision', value: text(payload.revision, 256)! }] : []), ...settings(payload.settings)],
        sections: [{ title: text(payload.purpose, 32) === 'trace' ? 'Call path, in order' : 'Locations', rows: locations, empty: outcome === 'not_indexed' ? 'The target is not indexed.' : 'Nothing was found that belongs with this target.' },
            { title: 'Covering tests', rows: tests, empty: 'No covering test file was found.' },
            { title: 'Commands that run only those tests', rows: commandRows(payload.commands, cuts), empty: 'No test command is known.' },
            ...(changed.length ? [{ title: 'Files republished since the revision given', rows: changed }] : [])],
        ...(text(payload.note, 2048) ? { note: text(payload.note, 2048) } : {}),
    };
}

function mapView(payload: Value, cuts: string[]): Pick<AgentFactView, 'headline' | 'facts' | 'sections' | 'text'> {
    const own = names(payload.cuts);
    for (const part of own) { cuts.push(`Cut to fit the map budget: ${part}`); }
    const tokens = count(payload.approximate_tokens), budget = count(payload.budget_tokens);
    return {
        headline: `Session map · ${label(payload.focus) || 'full'}`,
        facts: [...(text(payload.focus, 32) ? [{ label: 'Focus', value: text(payload.focus, 32)! }] : []), ...(text(payload.publication, 256) ? [{ label: 'Publication', value: text(payload.publication, 256)! }] : []),
            ...(count(payload.files) !== undefined ? [{ label: 'Indexed files counted', value: String(count(payload.files)) }] : []),
            ...(tokens !== undefined && budget !== undefined ? [{ label: 'Size', value: `about ${tokens} of ${budget} tokens` }] : []), ...settings(payload.settings)],
        sections: [],
        ...(typeof payload.text === 'string' ? { text: payload.text.slice(0, 65536) } : {}),
    };
}

/** The typed native refusal inside a reply or a failed call: `{error: {code, message}}`. */
export function nativeRefusal(payload: Value): { code?: string; message?: string } | undefined {
    const error = obj(payload.error);
    if (!Object.keys(error).length) { return undefined; }
    return { ...(text(error.code, 128) ? { code: text(error.code, 128) } : {}), ...(text(error.message, 2048) ? { message: text(error.message, 2048) } : {}) };
}

/** Map one reply of a tool read. `payload` is the materialized reply; `nativeResult` the complete original. */
export function agentFactView(request: AgentFactRequest, payload: Value, nativeResult: Value = payload): AgentFactView {
    const base = { read: request.read, source: request.tool, requested: request.arguments, nativeResult };
    const refusal = nativeRefusal(payload);
    if (refusal) { return { ...base, headline: 'AIRK refused this read', facts: [], sections: [], cuts: [], error: refusal }; }
    const cuts: string[] = [];
    const schema = text(payload.schema, 64);
    if (schema !== AGENT_SCHEMAS[request.read]) {
        return { ...base, ...(schema ? { schema } : {}), headline: 'Unexpected reply', facts: [], sections: [],
            cuts: [`The reply is ${schema ? `"${schema}"` : 'not a versioned reply'}, not ${AGENT_SCHEMAS[request.read]}; only the complete native response is shown.`],
            error: { code: 'unexpected_reply', message: `Expected ${AGENT_SCHEMAS[request.read]}.` } };
    }
    const body = request.read === 'tests' ? testsView(request, payload, cuts) : request.read === 'related' ? relatedView(request, payload, cuts) : mapView(payload, cuts);
    return { ...base, schema, ...body, cuts };
}

/** A failed native call that returned its own reply: the typed refusal and the complete reply stay visible. */
export function agentFactFailure(request: AgentFactRequest, body: Value, nativeResult: Value): AgentFactView {
    const refusal = nativeRefusal(body) ?? { code: 'tool_error', message: 'AIRK reported an error without a typed refusal; the complete native response is below.' };
    return { read: request.read, source: request.tool, requested: request.arguments, headline: 'AIRK refused this read', facts: [], sections: [], cuts: [], error: refusal, nativeResult };
}

/** The outcome of `airk agents sessions`, as the host captured it (`CommandOutcome`). */
export interface AgentCommandOutcome {
    readonly ok: boolean; readonly argv: readonly string[]; readonly class: string; readonly exitCode: number;
    readonly result?: unknown; readonly stdout?: string; readonly stderr?: string; readonly error?: unknown;
}
const HOOK_CLIENTS: Readonly<Record<string, string>> = Object.freeze({ 'claude-code': 'Claude Code' });
/** Unix seconds as the service stores them; anything else is shown as the number it is. */
function eventTime(value: unknown): string | undefined {
    const n = count(value);
    if (n === undefined) { return undefined; }
    const at = n < 1e11 ? n * 1000 : n;
    return at <= 8.64e15 ? `${new Date(at).toISOString()} (${n})` : String(n);
}

/** The tracked sessions: what each was given, whether AIRK holds working state for it, and when it was last heard. */
export function sessionsView(outcome: AgentCommandOutcome): AgentFactView {
    const nativeResult = outcome as unknown as Value, cuts: string[] = [];
    const base = { read: 'sessions' as const, source: `airk ${outcome.argv.filter(part => part !== '--output' && part !== 'json').join(' ')}`.trim(), requested: [...outcome.argv], nativeResult };
    const result = obj(outcome.result);
    if (!outcome.ok) {
        const error = obj(outcome.error);
        return { ...base, headline: 'Tracked sessions could not be read', facts: [{ label: 'Outcome', value: `${outcome.class} (exit ${outcome.exitCode})` }], sections: [], cuts,
            error: { ...(text(error.code, 128) ? { code: text(error.code, 128) } : { code: outcome.class }), ...(text(error.message, 2048) ? { message: text(error.message, 2048) } : outcome.stderr ? { message: outcome.stderr.slice(0, 2048) } : {}) } };
    }
    if (!Array.isArray(result.sessions)) {
        return { ...base, headline: 'Unexpected reply', facts: [], sections: [], cuts: ['The command printed no sessions list; only the complete outcome is shown.'], error: { code: 'unexpected_reply', message: 'Expected {"sessions": […]}.' } };
    }
    if (result.schema === 'airk.workbench.trail-sessions/1') {
        const entries = rows<unknown>(result.sessions, cuts, 'sessions').flatMap((id): AgentFactRow[] =>
            typeof id === 'string' && /^[0-9a-f]{32}$/.test(id) ? [{ title: id, tags: [], lines: [] }] : []);
        if (result.scan_limited === true) cuts.push('The service reached the trail scan limit. The full response includes continuation when available.');
        return { ...base, schema: result.schema, headline: plural(entries.length, 'retained trail session'),
            facts: [], sections: [{ title: 'Sessions', rows: entries, empty: 'No visible retained trail sessions.' }], cuts };
    }
    const entries = rows<Value>(result.sessions, cuts, 'sessions').map((entry): AgentFactRow => {
        const session = obj(entry), key = obj(session.key), client = text(key.client, 64) ?? 'unknown client', agent = text(key.agent, 256);
        const supplied = names(session.supplied), time = eventTime(session.last_event);
        return { title: `${HOOK_CLIENTS[client] ?? client} · ${text(key.session, 256) ?? '(no session id)'}${agent ? ` · sub-agent ${agent}` : ''}`,
            tags: [session.working_state === true ? 'AIRK holds working state' : 'no working state'],
            lines: [...(text(session.cwd, 1024) ? [`folder ${text(session.cwd, 1024)}`] : []), ...(time ? [`last event ${time}`] : []),
                supplied.length ? `given: ${supplied.join(', ')}` : 'given: nothing yet'] };
    });
    return { ...base, schema: result.schema === undefined ? undefined : String(result.schema), headline: `${plural(entries.length, 'tracked session')}`,
        facts: [...(count(result.cleared) !== undefined ? [{ label: 'Cleared by this command', value: String(count(result.cleared)) }] : [])],
        sections: [{ title: 'Sessions', rows: entries, empty: 'AIRK is tracking no client session. A session appears when a connected agent starts one.' }], cuts };
}

/** The view of a Workbench turn that holds one of these reads, or undefined for any other turn. */
export function agentFactViewOfTurn(request: unknown, envelope: unknown): AgentFactView | undefined {
    const recorded = obj(request);
    if (recorded.schema !== AGENT_REQUEST_SCHEMA || !obj(envelope) || !Object.keys(obj(envelope)).length) { return undefined; }
    if (recorded.read === 'sessions') {
        const outcome = obj(envelope);
        return typeof outcome.ok === 'boolean' && Array.isArray(outcome.argv) ? sessionsView(outcome as unknown as AgentCommandOutcome) : undefined;
    }
    if (recorded.read !== 'tests' && recorded.read !== 'related' && recorded.read !== 'map') { return undefined; }
    const read = recorded.read as AgentToolRead;
    const built = { read, tool: AGENT_TOOLS[read], arguments: obj(recorded.arguments) };
    return agentFactView(built, obj(envelope));
}

const RECORDED_FIELDS: Readonly<Record<AgentToolRead, readonly string[]>> = Object.freeze({ tests: ['path', 'symbol'], related: ['target', 'change', 'purpose', 'detail'], map: ['focus'] });
/** The request a saved turn recorded, checked again before a re-run sends it: its tool is the read's own and only that read's fields are present. */
export function recordedAgentFactRequest(recorded: unknown): AgentFactRequest | undefined {
    const turn = obj(recorded), read = turn.read;
    if (turn.schema !== AGENT_REQUEST_SCHEMA || (read !== 'tests' && read !== 'related' && read !== 'map')) { return undefined; }
    const args = obj(turn.arguments);
    if (turn.tool !== AGENT_TOOLS[read] || Object.keys(args).some(key => !RECORDED_FIELDS[read].includes(key))) { return undefined; }
    try {
        switch (read) {
            case 'tests': return agentFactRequest({ read, ...(typeof args.path === 'string' ? { path: args.path } : {}), ...(typeof args.symbol === 'string' ? { symbol: args.symbol } : {}) });
            case 'related': {
                // `target` is one string (path, path:line or symbol); it is sent as the symbol field so it is not re-read as a file.
                const target = typeof args.target === 'string' ? args.target : undefined;
                const request = agentFactRequest({ read, ...(target ? { symbol: target } : {}), ...(typeof args.change === 'string' ? { change: args.change } : {}),
                    ...(args.purpose === 'change' || args.purpose === 'trace' ? { purpose: args.purpose } : {}), ...(args.detail === true ? { detail: true } : {}) });
                return args.purpose !== undefined && request.arguments.purpose === undefined ? undefined : request;
            }
            case 'map': return agentFactRequest({ read, ...(typeof args.focus === 'string' && (MAP_FOCI as readonly string[]).includes(args.focus) ? { focus: args.focus as MapFocus } : {}) });
        }
    } catch { return undefined; }
}
