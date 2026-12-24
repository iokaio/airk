// SPDX-License-Identifier: Apache-2.0
import type { LogKind } from '../../contracts-gen/i3';

/** What a person reads for each kind of log entry. */
export const LOG_WORDS: Record<LogKind, string> = {
  service_started: 'Service started',
  shutdown_requested: 'Stop requested',
  idle_exit: 'Service stopped after being idle',
  signal_exit: 'Service stopped after a system request',
  service_stopped: 'Service stopped',
  service_failed: 'Service stopped after a failure',
  previous_instance_ended_without_record: 'The previous service session ended without a recorded stop',
  control_failed: 'A service request failed',
  control_capacity: 'The service reached its request limit',
  peer_rejected: 'A connection was refused',
  connection_failed: 'The connection failed',
  worker_failed: 'Indexing stopped unexpectedly',
  job_failed: 'An indexing job failed',
  worker_stopped: 'Indexing stopped',
  model_failed: 'The local model stopped unexpectedly',
  model_recovery: 'The local model restarted',
  model_stopped: 'The local model stopped',
  source_worker_failed: 'A source check failed',
  source_traversal_unavailable: 'A source folder could not be read',
  source_traversal_recovered: 'The source folder is readable again',
  source_project_removed: 'The service removed a source registration',
  project_removal_completed: 'The service finished removing an index',
  project_removal_failed: 'The service could not finish removing an index',
  metadata_unavailable: 'The service could not read index information',
  records_dropped: 'Some log records were not retained',
};
