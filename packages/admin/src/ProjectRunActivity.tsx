// SPDX-License-Identifier: Apache-2.0
import type { ComponentProps } from 'preact';
import { readBrowserRecordTool } from './recordBrowser';
import { RecordedActivity, readRecordedTrail as readTrail } from './RecordedActivity';
import { currentSession } from './session';
import { workbenchReadProblem } from './WorkbenchPresentation';

export type { RecordedSession } from './RecordedActivity';

export function readRecordedTrail(project: Parameters<typeof readTrail>[0], session: Parameters<typeof readTrail>[1],
  options: Parameters<typeof readTrail>[2] = {}) {
  return readTrail(project, session, options, readBrowserRecordTool);
}

export function ProjectRunActivity(props: Omit<ComponentProps<typeof RecordedActivity>, 'identity' | 'readTool'>) {
  return <RecordedActivity {...props} identity={currentSession} readTool={readBrowserRecordTool} problem={workbenchReadProblem}/>;
}
