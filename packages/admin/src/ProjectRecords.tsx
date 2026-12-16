// SPDX-License-Identifier: Apache-2.0
import { type ComponentProps } from 'preact';
import { useState } from 'preact/hooks';
import { browserPath } from './browserRoutes';
import { currentSession } from './session';
import { workbenchReadProblem } from './WorkbenchPresentation';
import { retainedExportDocument } from './WorkbenchExportControls';
import { WorkbenchRecordTransfer } from './WorkbenchRecordTransfer';
import { WorkbenchRecipes } from './WorkbenchRecipes';
import { ProjectDispositions, projectDisposition } from './ProjectDispositions';
import { projectSelection } from './projectSpace';
import type { ContextItem } from '../../ui/src/workbench/composeDraft';
import { caseReason } from '../../ui/src/workbench/caseReview';
import { browseRecords, findBookmarkedRecord, readRecordBody, savedDecisions } from './recordBrowser';
import { RecordsPage, type RecordsHost } from './RecordsPage';
import { admittedReviewItems } from './recordReads';

export function ProjectRecords({ project, bookmark, items = [], visible, add, searchQuery = '', ...rest }:
  Omit<ComponentProps<typeof RecordsPage>, 'host' | 'actions' | 'decision'> & {
    items?: readonly ContextItem[]; searchQuery?: string; add?: (item: ContextItem, asked: number) => string | undefined;
  }) {
  const [importing, setImporting] = useState(false);
  const [visited, visit] = useState(false);
  const [importRequest, setImportRequest] = useState(0);
  const [changes, setChanges] = useState(0);
  const changed = () => setChanges(value => value + 1);
  const host: RecordsHost = {
    identity: currentSession, problem: workbenchReadProblem,
    list: (filters, cursor) => browseRecords(project, filters, cursor),
    detail: (record, retain) => readRecordBody(project, record, retain),
    find: (id, current, firstPage) => findBookmarkedRecord(project, id, current, firstPage),
    href: record => browserPath({ space: project.id, area: 'workbench', view: 'records', record: record.ref.id }),
    exportDocument: request => retainedExportDocument(project.id, request),
    copy: text => navigator.clipboard.writeText(text),
    async receipt(record, caseId, current) {
      const address = { selection: projectSelection(project, project.members.filter(member => member.roots.length).map(member => member.id)),
        index_id: record.indexId, id: record.ref.id };
       const decision = await projectDisposition(project.id, { ...address, request: { action: caseId ? 'reopen_case' : 'reopen' } });
      if (!current()) throw Error('The connection changed. Open the record again.');
      if (decision.status === 'found' && !caseId) return decision;
      if (decision.status === 'case_unavailable') throw Error(caseReason[decision.reason]);
      if (decision.status !== 'case_found') throw Error(decision.status === 'expired'
        ? 'This saved decision has expired.' : 'The original receipt is unavailable.');
      const observed = await projectDisposition(project.id, { ...address, request: { action: 'read_case_detail', record_id: decision.evidence_id } });
      if (observed.status === 'case_unavailable') throw Error(caseReason[observed.reason]);
      if (observed.status !== 'case_run_detail') throw Error(observed.status === 'expired'
        ? 'The original case receipt has expired.' : 'The original case receipt is unavailable.');
      if (observed.receipt.case_id !== caseId) throw Error('The returned receipt does not match this decision.');
      return observed;
    },
    transfer: record => <WorkbenchRecordTransfer project={project} record={record}/>,
  };
  return <RecordsPage {...rest} project={project} bookmark={bookmark} visible={visible} changes={changes} host={host}
      actions={<>
        <button type="button" onClick={() => { visit(true); setImporting(true); setImportRequest(value => value + 1); }}>Import records…</button>
        <button type="button" aria-expanded={importing} onClick={() => { visit(true); setImporting(!importing); }}>
          {importing ? 'Close saved searches and workflow guides' : 'Saved searches and workflow guides…'}
        </button>
      </>}
      decision={() => <ProjectDispositions onSaved={changed} project={project} items={admittedReviewItems(project, items)} newDecision list={(index, cursor) => savedDecisions(project, index, cursor)}/>}>
    {visited && <div hidden={!importing}><WorkbenchRecipes onWritten={changed} project={project} query={searchQuery}
      active={visible && !bookmark && importing} importRequest={importRequest} add={add}/></div>}
  </RecordsPage>;
}
