// SPDX-License-Identifier: Apache-2.0
import { EVIDENCE_READS } from './evidenceReads';

export const evidenceControls = '<details id="evidenceDesk"><summary>Evidence</summary>'
    + '<button id="openImpact" type="button">Impact and agent facts</button>'
    + '<label for="evidenceIndex">Originating index</label><select id="evidenceIndex"></select>'
    + '<form id="evidenceRead"><label for="evidenceTool">Read operation</label><select id="evidenceTool"></select>'
    + '<label for="evidenceArgs">Native arguments</label><textarea id="evidenceArgs" maxlength="32768" rows="8"></textarea>'
    + '<button type="submit">Read workspace evidence</button><button type="button" id="resetEvidence">Reset arguments</button></form>'
    + '<form id="evidenceBatch"><label for="evidenceCitations">Report text or reviewed citation JSON</label>'
    + '<textarea id="evidenceCitations" maxlength="65536" rows="4"></textarea><button type="submit">Check citations</button></form>'
    + '<p id="evidenceStatus" role="status"></p><div id="evidenceResult"></div>'
    + '<button type="button" id="evidenceNext" hidden>Load next native page</button>'
    + '<button type="button" id="evidenceExport" hidden>Export evidence</button></details>'
    + '<details id="searchReceipt" hidden><summary>Complete native search request and result</summary><pre></pre>'
    + '<button id="exportEvidence" type="button" hidden>Export evidence</button></details>'
    + '<details id="sourceReceipt" hidden><summary>Source-open verification</summary><pre></pre>'
    + '<button id="sourceExport" type="button">Export source verification</button></details>';

export const evidenceScript = `
const evidenceReads = ${JSON.stringify(EVIDENCE_READS).replace(/</g, "\\u003c")};
const evidenceTool = $('evidenceTool'), evidenceArgs = $('evidenceArgs');
for (const [value, [label]] of Object.entries(evidenceReads)) {
    const option = document.createElement('option');
    option.value = value;
    option.textContent = label;
    evidenceTool.append(option);
}
const evidenceDrafts = new Map();
const loadEvidenceArgs = () => {
    evidenceArgs.value = evidenceDrafts.get(evidenceTool.value) ?? JSON.stringify(evidenceReads[evidenceTool.value][1], null, 2);
};
evidenceArgs.addEventListener('input', () => evidenceDrafts.set(evidenceTool.value, evidenceArgs.value));
evidenceTool.addEventListener('change', loadEvidenceArgs);
$('resetEvidence').addEventListener('click', () => { evidenceDrafts.delete(evidenceTool.value); loadEvidenceArgs(); });
loadEvidenceArgs();
$('evidenceRead').addEventListener('submit', event => {
    event.preventDefault();
    try {
        const args = JSON.parse(evidenceArgs.value);
        if (!args || Array.isArray(args) || typeof args !== 'object') throw Error('Enter a JSON object.');
        const origin = $('evidenceIndex').value;
        send({ type: 'evidence.read', tool: evidenceTool.value, arguments: origin ? { ...args, index_ids: [origin] } : args });
    } catch (error) { $('evidenceStatus').textContent = error.message; }
});
$('evidenceBatch').addEventListener('submit', event => {
    event.preventDefault();
    const indexId = $('evidenceIndex').value;
    send({ type: 'evidence.check', source: $('evidenceCitations').value, ...(indexId ? { indexId } : {}) });
});
$('evidenceNext').addEventListener('click', () => send({ type: 'evidence.next' }));
$('openImpact').addEventListener('click', () => send({ type: 'impact.open' }));
$('exportEvidence').addEventListener('click', () => send({ type: 'export' }));
for (const [id, target] of [['evidenceExport', 'evidence'], ['sourceExport', 'source']]) {
    $(id).addEventListener('click', () => send({ type: 'evidence.export', target }));
}
function renderEvidence(state) {
    const { evidence, searchRead, sourceOpen } = state;
    $('exportEvidence').hidden = !state.exportReady;
    const origin = $('evidenceIndex'), selected = origin.value;
    const scoped = state.scope?.index_ids ?? [];
    origin.replaceChildren();
    for (const [value, label] of [['', 'All workspace indexes'], ...scoped.map(id => [id, state.roots.find(root => root.id === id)?.name ?? id])]) {
        const option = document.createElement('option');
        option.value = value;
        option.textContent = label;
        origin.append(option);
    }
    if (scoped.includes(selected)) origin.value = selected;
    for (const [id, value] of [['searchReceipt', searchRead], ['sourceReceipt', sourceOpen]]) {
        const receipt = $(id);
        receipt.hidden = !value;
        receipt.querySelector('pre').textContent = value ? JSON.stringify(value, null, 2) : '';
    }
    const status = evidence?.error || (evidence?.busy ? 'Reading evidence…' : '');
    $('evidenceStatus').textContent = status;
    $('evidenceRead').querySelector('button').disabled = !!evidence?.busy;
    $('evidenceBatch').querySelector('button').disabled = !!evidence?.busy;
    $('evidenceNext').hidden = !evidence?.hasNext;
    const result = $('evidenceResult');
    result.replaceChildren();
    if (evidence?.batch) {
        const report = document.createElement('pre');
        report.textContent = JSON.stringify({ checks: evidence.batch.checks, limited: evidence.batch.limited }, null, 2);
        result.append(report);
    }
    for (const [index, observation] of (evidence?.observations ?? []).entries()) {
        const receipt = document.createElement('details'), summary = document.createElement('summary'), body = document.createElement('pre');
        summary.textContent = 'Native read ' + (index + 1) + ' · complete request and result';
        body.textContent = JSON.stringify(observation, null, 2);
        receipt.append(summary, body);
        result.append(receipt);
    }
    for (const { id, label } of evidence?.followups ?? []) {
        const follow = document.createElement('button');
        follow.type = 'button';
        follow.textContent = label;
        follow.addEventListener('click', () => send({ type: 'evidence.follow', id }));
        result.append(follow);
    }
    if (evidence?.omittedFollowups) {
        const more = document.createElement('p');
        more.textContent = evidence.omittedFollowups + ' additional follow-ups are listed in the native read.';
        result.append(more);
    }
    $('evidenceExport').hidden = !evidence?.observations.length;
}
`;
