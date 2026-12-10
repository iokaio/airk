// SPDX-License-Identifier: Apache-2.0
import { savedRequestPage } from './serviceRequestPage';

// Shared display pagination serializes only this pure function into the nonce-bound script.
export const serviceControls = `
const serviceRequestPage = ${savedRequestPage.toString()};
` + String.raw`
let savedRequestPageIndex = 0;
let savedRequestSnapshot;
const digestOf = value => typeof value === 'string' && /^[0-9a-f]{64}$/.test(value);
const adminValue = item => item?.ok && item.output?.ok === true ? item.output.result : undefined;
const latestRead = operation => state.observations.findLast(item => item.operation === operation);
function nativeButton(label, operation, input, enabled = true) {
    const node = button(label, () => {
        const body = input();
        if (body === undefined) return;
        node.disabled = true;
        vscode.postMessage({ type: 'native', operation, body });
    });
    node.disabled = state.ready.service !== 'ready' || state.busy || !enabled;
    return node;
}
function serviceField(label, initial = '') {
    const input = document.createElement('input');
    input.value = initial;
    return [input, field(label, input)];
}
function reviewedActionControls(card, operation) {
    const preparations = state.observations.filter(item => item.operation === operation && adminValue(item)?.preparation && !item.input?.recover);
    for (const item of preparations) {
        const handle = adminValue(item).preparation;
        if (state.observations.some(entry => entry.operation === operation && adminValue(entry)?.acknowledged === handle)) continue;
        const dispatched = state.observations.some(entry => entry.operation === operation && entry.input?.prepared === handle);
        const group = text('div', '', 'actions');
        group.append(text('span', 'Original preparation ' + handle), dispatched
            ? nativeButton('Read original receipt', operation, () => ({ recover: handle }))
            : nativeButton('Run reviewed action', operation, () => ({ prepared: handle })));
        const latest = state.observations.findLast(entry => entry.operation === operation
            && (entry.input?.prepared === handle || entry.input?.recover === handle));
        if (latest?.ok && !adminValue(latest)?.preparation) {
            group.append(nativeButton('Acknowledge retained result', operation, () => ({ acknowledged: handle })));
        }
        card.append(group);
    }
    return preparations.some(item => {
        const handle = adminValue(item).preparation;
        return !state.observations.some(entry => entry.operation === operation && adminValue(entry)?.acknowledged === handle);
    });
}
function addJobsControls(root) {
    const job = text('section', '', 'card');
    job.append(text('h2', 'Job receipt'));
    const activePreparation = reviewedActionControls(job, 'jobs.retry');
    const knownJob = [...state.observations].reverse().find(item => ['jobs.get', 'jobs.retry', 'jobs.cancel'].includes(item.operation) && adminValue(item)?.job);
    const record = adminValue(knownJob)?.job;
    const [jobId, jobField] = serviceField('Job ID', record?.id ?? '');
    job.append(jobField, nativeButton('Read job', 'jobs.get', () => digestOf(jobId.value) ? { job: { id: jobId.value } } : undefined));
    if (record?.state === 'failed' || record?.state === 'canceled') {
        job.append(nativeButton('Review retry of ' + record.id, 'jobs.retry', () => ({ retry: { id: record.id } }), !activePreparation));
    }
    if (record?.state === 'pending' || record?.state === 'running') {
        job.append(nativeButton('Cancel job ' + record.id, 'jobs.cancel', () => ({ cancel: { id: record.id } })));
    }
    root.append(job);

    const events = text('section', '', 'card');
    const eventRead = latestRead('events.page');
    const projectBinding = eventRead?.input?.events?.project ?? '';
    const [project, projectField] = serviceField('Event index binding (optional)', projectBinding);
    const eventPage = adminValue(eventRead)?.page;
    events.append(text('h2', 'Service events'), projectField,
        nativeButton('Read first event page', 'events.page', () => !project.value || digestOf(project.value)
            ? { events: { project: project.value || null, cursor: null, limit: 32 } } : undefined));
    if (eventPage?.next) {
        events.append(nativeButton('Read next event page', 'events.page', () => ({
            events: { project: eventPage.next.project, cursor: eventPage.next, limit: eventRead.input.events.limit },
        })));
    }
    root.append(events);

    const requests = text('section', '', 'card');
    const requestRead = latestRead('requests.list');
    requests.append(text('h2', 'Saved client requests'),
        nativeButton('Read requests', 'requests.list', () => ({ client_request_list: {} })));
    const pending = adminValue(requestRead)?.pending;
    if (Array.isArray(pending)) {
        if (savedRequestSnapshot !== requestRead.id) {
            savedRequestSnapshot = requestRead.id;
            savedRequestPageIndex = 0;
        }
        const page = serviceRequestPage(pending, savedRequestPageIndex);
        const disclosure = pending.length
            ? 'Showing ' + (page.offset + 1) + '–' + (page.offset + page.rows.length) + ' of ' + pending.length + ' saved requests.'
            : 'No saved requests.';
        requests.append(text('p', disclosure), text('pre', JSON.stringify(page.rows, null, 2)));
        const previous = button('Previous requests', () => { savedRequestPageIndex = page.current - 1; render(); }, true);
        const next = button('Next requests', () => { savedRequestPageIndex = page.current + 1; render(); }, true);
        previous.disabled = page.current === 0;
        next.disabled = page.current + 1 === page.pageCount;
        requests.append(previous, next);
    }
    root.append(requests);

    const logs = text('section', '', 'card');
    const [logJob, logJobField] = serviceField('Log job ID (optional)', record?.id ?? '');
    const [logProject, logProjectField] = serviceField('Log index binding (optional)', record?.project ?? '');
    logs.append(text('h2', 'Recent service logs'), logJobField, logProjectField,
        nativeButton('Read project logs in the workspace scope', 'logs.project_recent', () => digestOf(logProject.value)
            ? { scoped_logs: { request: { project: logProject.value, limit: 32 } } } : undefined),
        nativeButton('Read owner-wide service tail', 'logs.recent', () => ({ logs: { limit: 32 } })));
    const logPage = adminValue(state.observations.findLast(item =>
        item.operation === 'logs.project_recent' || item.operation === 'logs.recent'))?.page;
    const filtered = text('div', '');
    const showLogs = () => {
        const records = logPage?.records;
        if (!Array.isArray(records) || (logProject.value && logPage.project !== logProject.value)) return;
        const matches = records.filter(entry => (!logJob.value || entry.job === logJob.value) && (!logProject.value || entry.project === logProject.value));
        filtered.replaceChildren(text('p', matches.length + ' of ' + records.length + ' loaded records shown.'
            + (logPage.tail_truncated ? ' The service returned a bounded tail.' : '')));
        for (const entry of matches) {
            if (entry.previous_exit) filtered.append(previousExitNotice(entry.previous_exit));
        }
        filtered.append(text('pre', JSON.stringify(matches, null, 2)));
    };
    logs.append(button('Filter loaded log records', showLogs, true), filtered);
    showLogs();
    root.append(logs);

    const usage = text('section', '', 'card');
    const [binding, bindingField] = serviceField('Usage index binding', record?.project ?? projectBinding);
    const format = document.createElement('select');
    for (const name of ['json', 'csv', 'markdown']) format.add(new Option(name, name));
    const [days, daysField] = serviceField('Report days', '7');
    days.type = 'number'; days.min = 1; days.max = 30;
    usage.append(text('h2', 'Usage report'), bindingField, daysField, field('Format', format),
        nativeButton('Read usage report', 'usage.document', () => digestOf(binding.value) && days.value && days.checkValidity()
            ? { usage_document: { project: binding.value, read: { report: { days: Number(days.value), format: format.value } } } } : undefined));
    const report = state.observations.findLast(item => item.operation === 'usage.document' && item.input?.usage_document?.read?.report && adminValue(item)?.status === 'usage_document');
    if (report) {
        for (const [label, delivery] of [['Copy report', 'copy'], ['Save report', 'save']])
            usage.append(button(label, () => vscode.postMessage({ type: 'usage-document', id: report.id, delivery }), true));
    }
    root.append(usage);
}
function previousExitNotice(previous) {
    const notice = text('p', 'Previous instance ended without a record. Instance '
        + previous.instance + ', PID ' + (previous.process_id ?? 'unavailable') + '. Last log '
        + new Date(previous.last_log_unix_ms).toLocaleString() + '. Exit status '
        + (previous.exit_status ?? 'unavailable') + '.');
    notice.setAttribute('role', 'status');
    return notice;
}
function addLifecycleControls(root) {
    const card = text('section', '', 'card');
    card.setAttribute('aria-label', 'Service lifecycle');
    card.append(text('h2', 'Stop or prepare to restart'),
        text('p', 'Both actions end the current service instance. Stop for restart records a restart request. Start AIRK Service launches the replacement after the original instance stops.', 'muted'));
    const progress = state.lifecycle;
    const pending = progress?.phase === 'preparing' || progress?.phase === 'pending';
    const recover = progress?.phase === 'done' && progress.recover;
    const connection = state.serviceAdmin;
    const connected = connection?.kind === 'connected';
    if (connection?.kind === 'reconnect') {
        const explanation = connection.detail === 'admin_close_unconfirmed'
            ? 'The previous AIRK Admin session could not be confirmed closed (admin_close_unconfirmed). Reconnect to sign in to the running service again.'
            : 'The AIRK Admin session is unavailable. Reconnect to sign in again. ' + connection.detail;
        const notice = text('p', explanation, 'error');
        notice.setAttribute('role', 'alert');
        const reconnect = button('Reconnect', () => vscode.postMessage({ type: 'service-reconnect' }));
        reconnect.disabled = state.busy || pending;
        card.append(notice, reconnect);
    } else if (state.ready.service === 'ready' && state.ready.trusted && state.ready.nativeEnabled && state.busy) {
        const notice = text('p', 'Checking the AIRK Admin connection…');
        notice.setAttribute('role', 'status');
        card.append(notice);
    }
    const actions = text('div', '', 'actions');
    for (const action of ['stop', 'restart']) {
        const busy = pending && progress.action === action;
        const label = !busy ? 'Review ' + lifecycle[action].label :
            progress.phase === 'preparing' ? 'Preparing ' + lifecycle[action].label + '…' : lifecycle[action].pending;
        const control = nativeButton(label, 'service.' + action, () => ({ lifecycle: { action } }), connected && !pending && !recover);
        if (busy) control.setAttribute('aria-busy', 'true');
        actions.append(control);
    }
    card.append(actions);
    if (progress?.phase === 'review') {
        const operation = 'service.' + progress.action;
        card.append(text('p', 'Prepared for review. The service action has not run.'),
            text('pre', JSON.stringify({
                service_instance: progress.instance, operation, request: progress.input, submit: { prepared: progress.preparation },
            }, null, 2)),
            nativeButton('Apply reviewed action', operation, () => ({ prepared: progress.preparation }), connected));
    }
    if (recover) {
        card.append(nativeButton('Read original lifecycle receipt', 'service.' + progress.action, () => ({ recover }), connected));
    }
    root.append(card);
}
function addServiceRecoveryControls(root) {
    const previous = adminValue(latestRead('service.health'))?.observation?.previous_exit;
    if (previous) root.append(previousExitNotice(previous));
    const recovery = text('section', '', 'card');
    const planRead = latestRead('recovery.plan');
    const createdPlan = adminValue(latestRead('recovery.plan_create'))?.plan;
    const [planId, planField] = serviceField('Recovery plan ID', planRead?.input?.plan?.id ?? createdPlan?.id ?? '');
    const [binding, bindingField] = serviceField('Index binding for verification');
    recovery.append(text('h2', 'Recovery plan'), bindingField);
    const activePreparation = reviewedActionControls(recovery, 'recovery.plan_create');
    recovery.append(nativeButton('Prepare verification plan', 'recovery.plan_create', () => digestOf(binding.value)
        ? { plan_create: { request: { selection: { selected: [binding.value] }, operation: 'verify' } } } : undefined, !activePreparation),
        planField, nativeButton('Read recovery plan', 'recovery.plan', () => digestOf(planId.value) ? { plan: { id: planId.value } } : undefined));
    const pageRead = latestRead('recovery.plan_items');
    const next = adminValue(pageRead)?.page?.after;
    recovery.append(nativeButton('Read first plan items', 'recovery.plan_items', () => digestOf(planId.value)
        ? { plan_items: { id: planId.value, after: null, limit: 32 } } : undefined));
    if (digestOf(next)) recovery.append(nativeButton('Read next plan items', 'recovery.plan_items', () => ({
        plan_items: { ...pageRead.input.plan_items, after: next },
    })));
    root.append(recovery);

    const storage = text('section', '', 'card');
    storage.append(text('h2', 'Storage purge'));
    for (const [kind, label] of [['cache', 'cache'], ['logs', 'closed logs']]) {
        storage.append(nativeButton('Review purge of ' + label, 'storage.purge_plan', () => ({ storage_purge_plan: { kind } })));
        const observation = state.observations.findLast(item => item.operation === 'storage.purge_plan' && item.input?.storage_purge_plan?.kind === kind);
        const plan = adminValue(observation);
        if (!digestOf(plan?.plan_digest) || typeof plan.plan?.path !== 'string') continue;
        const path = plan.plan.path;
        const [typed, typedField] = serviceField('Type ' + path + ' to confirm');
        storage.append(text('pre', JSON.stringify(plan, null, 2)), typedField,
            nativeButton('Purge exactly the reviewed ' + label, 'storage.purge', () => typed.value === path
                ? { method: { storage_purge: { kind, plan_digest: plan.plan_digest } }, confirm_text: typed.value } : undefined));
    }
    root.append(storage);
}
`;
