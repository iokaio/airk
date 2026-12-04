// SPDX-License-Identifier: Apache-2.0
import { createProjectDispositions } from '../../ui/src/workbench/dispositionScreen';
import { reviewHost } from './reviewHost';

export const ProjectDispositions = createProjectDispositions(reviewHost);
export { projectDisposition } from './reviewHost';
