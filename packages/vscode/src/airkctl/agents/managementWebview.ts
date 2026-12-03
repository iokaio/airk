// SPDX-License-Identifier: Apache-2.0
// Runs in the trusted management webview and sends bounded messages to the host.
export const agentControlsScript = `function addAgentControls(root) {
    const ready = state.ready.trusted && state.ready.nativeEnabled && state.ready.service === 'ready';
    const selectFrom = entries => {
        const select = document.createElement('select');
        for (const [value, label] of entries) { const option = text('option', label); option.value = value; select.append(option); }
        return select;
    };
    const send = message => vscode.postMessage(message);
    const connections = text('section', '', 'card');
    const client = selectFrom([['claude', 'Claude Code'], ['codex', 'Codex'], ['vscode', 'VS Code / Copilot']]);
    const project = selectFrom(state.workspaceFolders.map(folder => [folder, folder]));
    const configAction = (label, run) => {
        const control = button(label, run, true);
        control.disabled = !ready || !state.workspaceFolders.length;
        return control;
    };
    connections.append(text('h2', 'MCP connection'), field('Agent', client), field('Workspace folder', project),
        configAction('Read manual setup', () => send({ type: 'agent-manual', client: client.value, project: project.value })),
        configAction('Connect', () => send({ type: 'agent-connect', client: client.value, project: project.value })),
        configAction('Repair stale entries', () => send({ type: 'agent-repair' })),
        configAction('Disconnect exact entries', () => send({ type: 'agent-disconnect' })));
    root.append(connections);

    const clients = text('section', '', 'card');
    const check = button('Check Workbench clients and sign-in', () => send({ type: 'agent-clients' }), true);
    check.disabled = !ready;
    clients.append(text('h2', 'Workbench clients'), text('p', 'This checks the selected Workbench adapters separately from MCP connection setup.'), check);
    const checked = [...state.observations].reverse().find(value => value.operation === 'workbench.clients');
    for (const observed of checked?.output?.clients ?? []) {
        clients.append(text('p', observed.adapter_id + ' · ' + (observed.status_label ?? (observed.available ? 'Available' : 'Unavailable')), 'badge'));
    }
    root.append(clients);
    const profiles = text('section', '', 'card');
    const recent = operation => [...state.observations].reverse().find(value => value.ok && value.operation === operation)?.output;
    const inventoryResult = recent('agents.skills');
    const inventory = Array.isArray(inventoryResult) ? inventoryResult[0] : inventoryResult;
    const review = recent('agents.permission');
    const agent = selectFrom(['claude','codex','copilot','grok','agy','gemini'].map(id => [id,id]));
    const reviewAgent = (type) => button(type === 'agent-skills' ? 'Inspect skills' : 'Inspect permissions', () => send({type,agent:agent.value}), true);
    profiles.append(text('h2','Profile skills and permissions'),field('Agent profile',agent),reviewAgent('agent-skills'),reviewAgent('agent-level'));
    if (inventory) {
        profiles.append(text('h3',inventory.agent + ' skills'),text('p',inventory.home),text('p','Read by ' + inventory.readers.join(', ')));
        for (const row of inventory.skills) {
            const block = text('div','');
            block.append(text('strong',row.activity),text('p',row.status.replaceAll('_',' ') + ' · Release ' + row.release + (row.installed_release ? ' · Installed ' + row.installed_release : '')));
            if (row.detail) block.append(text('p',row.detail));
            for (const action of row.actions) block.append(button(action, () => send({type:'agent-skill-change',change:{
                agent:inventory.agent,skill:row.skill,action,expected_revision:row.revision}}),true));
            profiles.append(block);
        }
    }
    if (review) {
        const level = selectFrom([['full_access','Full access'],['automatic','Auto'],['ask_before_editing','Ask before editing']]);
        level.value = review.requested.level;
        const change = (label, make) => button(label, () => send({type:'agent-level-change',update:{
            agent:review.policy.agent,expected_revision:review.policy.settings_revision,change:make()}}),true);
        profiles.append(text('h3',review.policy.agent + ' permissions'),field('Saved permission',level),
            text('p','Source: ' + review.requested.source + '. Effective: ' + (review.effective || 'Unavailable').replaceAll('_',' ')),
            change('Save level',() => ({action:'save',level:level.value})));
        if (review.policy.saved_level) profiles.append(change('Clear saved level',() => ({action:'clear'})));
        if (!review.policy.full_access_acknowledged) profiles.append(text('p',review.warning),change('I acknowledge the Full access risk',() => ({action:'acknowledge_full_access'})));
        else profiles.append(change('Revoke Full access acknowledgement',() => ({action:'revoke_full_access'})));
    }
    root.append(profiles);

    const hooks = text('section', '', 'card');
    const hookClient = selectFrom([['claude', 'Claude Code'], ['codex', 'Codex'], ['copilot', 'Copilot']]);
    const hookAction = selectFrom([['status', 'Status'], ['install', 'Install'], ['repair', 'Repair'], ['remove', 'Remove']]);
    const run = button('Run hook action', () => send({ type: 'agent-hooks', client: hookClient.value, action: hookAction.value }), true);
    const silence = button('Read silenced folders', () => send({ type: 'agent-silence', action: 'list' }), true);
    for (const control of [run, silence]) control.disabled = !ready;
    hooks.append(text('h2', 'Silent hooks'), field('Hook client', hookClient), field('Hook action', hookAction), run, silence,
        configAction('Silence this workspace folder', () => send({ type: 'agent-silence', action: 'add', project: project.value })),
        configAction('Resume hooks for this workspace folder', () => send({ type: 'agent-silence', action: 'remove', project: project.value })));
    root.append(hooks);

    const trail = text('section', '', 'card');
    const index = document.createElement('input');
    index.placeholder = 'idx_…';
    index.maxLength = 36;
    const latestList = [...state.observations].reverse().find(item => item.ok && item.operation === 'agents.sessions');
    const page = latestList?.output;
    if (page?.index_id) index.value = page.index_id;
    const list = button('List Workbench trail sessions', () => send({ type: 'agent-sessions', index: index.value }), true);
    list.disabled = !ready;
    trail.append(text('h2', 'Workbench trail sessions'), field('Index ID', index), list);
    if (Array.isArray(page?.sessions) && page.sessions.length) {
        const select = selectFrom(page.sessions.map(session => [session, session]));
        const preview = button('Preview removal', () => send({
            type: 'agent-sessions', index: page.index_id, session: select.value,
        }), true);
        preview.disabled = !ready;
        trail.append(field('Retained session', select), preview);
    }
    if (page?.scan_limited) trail.append(text('p', 'The service reached the trail scan limit.'));
    if (page?.next_after) {
        const next = button('Next page', () => send({ type: 'agent-sessions', index: page.index_id, after: page.next_after }), true);
        next.disabled = !ready;
        trail.append(next);
    }
    const latestEdit = [...state.observations].reverse().find(item =>
        item.operation === 'agents.sessions' || item.operation.startsWith('agents.sessions.'));
    const reviewed = latestEdit?.ok && latestEdit.operation === 'agents.sessions.preview' ? latestEdit.output : undefined;
    if (reviewed?.plan && reviewed.review) {
        const apply = button('Remove reviewed Activity', () => send({
            type: 'agent-sessions', index: reviewed.index_id, session: reviewed.plan.session_id, review: reviewed.review,
        }), true);
        apply.disabled = !ready;
        trail.append(text('p', 'Session ' + reviewed.plan.session_id + ' · ' + reviewed.plan.event_count + ' Activity events'), apply);
    }
    root.append(trail);

    const latest = [...state.observations].reverse().find(value => value.ok
        && (value.operation === 'agents.settings' || value.operation === 'agents.settings_apply'));
    const settings = latest?.operation === 'agents.settings_apply' ? latest.output : latest?.output?.result?.document;
    if (!settings || !Array.isArray(settings.entries)) return;
    const policy = text('section', '', 'card');
    const section = selectFrom([['', 'Global'], ...settings.sections.map(item => [item.name, item.name])]);
    section.value = settings.section;
    section.disabled = !ready;
    section.addEventListener('change', () => send({ type: 'native', operation: 'agents.settings', body: { agent_settings: { section: section.value } } }));
    const entries = settings.entries.filter(entry => !entry.key.startsWith('workbench.permissions.') && (!settings.section || !entry.global_only));
    const key = selectFrom(entries.map(entry => [entry.key, entry.key]));
    const description = text('p', '', 'muted');
    const value = document.createElement('input');
    const updateValue = () => {
        const entry = entries.find(item => item.key === key.value);
        value.value = entry ? JSON.stringify(entry.value) : '';
        description.textContent = entry?.description ?? '';
    };
    key.addEventListener('change', updateValue);
    updateValue();
    const apply = button('Review and apply setting', () => {
        let parsed;
        try { parsed = JSON.parse(value.value); }
        catch { value.setCustomValidity('Enter a JSON value. Quote text values.'); value.reportValidity(); return; }
        send({ type: 'native', operation: 'agents.settings_apply', body: { agent_settings_apply: { request: {
            expected_revision: settings.revision, section: settings.section, changes: [{ key: key.value, value: parsed }],
        } } } });
    });
    value.addEventListener('input', () => value.setCustomValidity(''));
    apply.disabled = !ready || !entries.length;
    policy.append(text('h2', 'Agent policy'), text('p', 'Revision ' + settings.revision + ' · Digest ' + settings.digest, 'muted'),
        field('Section', section), field('Setting', key), description, field('New value (JSON)', value), apply);
    root.append(policy);
}
`;
