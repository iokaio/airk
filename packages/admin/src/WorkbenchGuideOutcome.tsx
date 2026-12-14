// SPDX-License-Identifier: Apache-2.0
import type { JSX } from 'preact';
import { array, fields, relativePath, string } from '../../ui/src/workbench/search';
import { readPlanFacts } from '../../ui/src/workbench/recipes';
import { evidenceRows } from '../../vscode/src/evidenceRows';
import { evidencePayload } from '../../vscode/src/workbench/evidenceReads';
import { projectEvidenceRows, referenceReadResult } from '../../vscode/src/editorWebview/evidenceDesk';

export type GuideOutcome = { plan: Record<string, unknown>; result: Record<string, unknown> };

function scopedCounts(responses: Record<string, unknown>[]): string[] {
  return responses.flatMap(response => {
    const references = referenceReadResult(response);
    if (references) {
      const count = array(references.hits).length;
      const coverage = fields(fields(response.page).coverage);
      const returned = count === 0 ? 'No textual reference locations returned'
        : count.toLocaleString() + (count === 1 ? ' textual reference location returned' : ' textual reference locations returned');
      return [returned, ...(coverage.token_boundary_complete === false
        ? ['The index may miss identifiers split across indexed text'] : [])];
    }
    const files = response.files;
    if (typeof files === 'number' && Number.isSafeInteger(files) && files >= 0) {
      return [files.toLocaleString() + (files === 1 ? ' indexed file' : ' indexed files')];
    }
    for (const [key, singular, plural] of [
      ['hits', 'matching passage', 'matching passages'],
      ['references', 'reference', 'references'],
      ['symbols', 'symbol', 'symbols'],
      ['files', 'file', 'files'],
    ]) {
      const entries = response[key];
      if (!Array.isArray(entries)) continue;
      const total = response.total;
      const count = typeof total === 'number' && Number.isSafeInteger(total) && total >= entries.length
        ? total : entries.length;
      return [count.toLocaleString() + ' ' + (count === 1 ? singular : plural)];
    }
    return [];
  });
}

export function WorkbenchGuideOutcome({ plan, result, folder, sources }: GuideOutcome & { folder: string; sources?: (data: Record<string, unknown>) => JSX.Element[] }): JSX.Element {
  const reports = array(result.steps).map(fields);
  const completed = reports.filter(report => report.status === 'complete').length;
  const labels = readPlanFacts(plan).steps;
  const ordered = array(plan.steps).map(fields);
  const summary = result.executed === true && ordered.length
    ? `Completed ${completed} of ${ordered.length} guide ${ordered.length === 1 ? 'step' : 'steps'}.`
    : 'No guide steps ran. Check the selected folder and preview the guide again.';

  return <section class="wb-guide-outcome" aria-label="Workflow guide outcome">
    <p role="status">{summary}{result.truncated === true ? ' Only part of the results could be returned.' : ''}</p>
    <ol>{ordered.map((step, position) => {
      const report = reports.find(candidate => candidate.id === step.id);
      const data = evidencePayload(report?.result) ?? {};
      const findings = projectEvidenceRows(data, () => folder);
      const locations = findings.length ? [] : evidenceRows(data).flatMap(row => {
        const location = string(fields(row.origin).source_relative_path) || string(fields(row.citation).path) || string(row.path);
        return location ? [location] : [];
      });
      const members = array(data.members).map(fields);
      const responses = members.length ? members.map(member => evidencePayload(member.result) ?? {}) : [data];
      const filePaths = responses.flatMap(response => array(response.files).flatMap(entry => {
        const path = relativePath(typeof entry === 'string' ? entry : fields(entry).path);
        return path ? [path] : [];
      }));
      const extraPaths = [...new Set([...locations, ...filePaths])].filter(path =>
        !findings.some(finding => finding.title === path || finding.location.split(' · ')[0] === path));
      const counts = scopedCounts(responses);
      const sourceActions = sources?.(data) ?? [];
      const namedFindings = findings.some(finding => !finding.partial && !finding.problem);
      const status = report?.status === 'complete' ? 'Completed' : report?.status === 'failed' ? 'Could not complete' : 'Did not run';
      const aggregateOnly = counts.length > 0 && !namedFindings && !extraPaths.length
        && counts.some(count => !count.startsWith('0 ') && !count.startsWith('No '));
      return <li key={position}>
        <strong>{labels[position] ?? 'Read evidence'}</strong>
        <p>{status}{counts.length ? ' · ' + counts.join(' · ') : ''}</p>
        {report?.status !== 'complete' && <p>Check the selected folder and preview the guide again.</p>}
        {findings.length > 0 && <ul>{findings.map((finding, index) =>
          <li key={index}><strong>{finding.title}</strong>
            {finding.location && <> · {finding.location}</>}
            {finding.folder && <> · {finding.folder}</>}
            {finding.version && <> · {finding.version}</>}
            {finding.text && <p>{finding.text}</p>}
            {finding.problem && <p>{finding.problem.message} {finding.problem.nextStep}</p>}
          </li>)}</ul>}
        {sourceActions.length > 0 && <ul aria-label="Sources">{sourceActions}</ul>}
        {extraPaths.length > 0 && <ul>{extraPaths.map(path => <li key={path}>{path}</li>)}</ul>}
        {aggregateOnly && <ul><li><strong>{folder}</strong> · This check returned a total without individual locations.</li></ul>}
      </li>;
    })}</ol>
  </section>;
}
