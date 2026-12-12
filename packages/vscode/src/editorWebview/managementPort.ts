// SPDX-License-Identifier: Apache-2.0
import { parseEnvelope } from '../../../admin/src/envelope';
import { adoptNativeSession, dropSession } from '../../../admin/src/session';
import type { RetainedPreparation } from '../../../ui/src/apiPort';
import { createNativeSessionLifetime, type NativeSessionLifetime } from '../../../ui/src/nativeSessionLifetime';
import type { AdminUiObservation, AdminUiRequest } from '../adminUiContract';
import type { CatalogExportRequest, IndexStatusRequest, PublicManagementObservation } from '../management/pageState';

type Message = AdminUiRequest | IndexStatusRequest | CatalogExportRequest;
type Payload = Omit<IndexStatusRequest, 'requestId'> | Omit<CatalogExportRequest, 'requestId'> | { type: 'admin.session' | 'admin.close' } | Pick<Extract<AdminUiRequest, { type: 'admin.call' }>, 'type' | 'operation' | 'payload'>;
type Connection = { epoch: number; serviceInstance: string; pending: RetainedPreparation[] };
const epoch = 1;

export function createManagementPort(refresh: () => void) {
  let serial = 0;
  let instance: string | undefined;
  let lifetime: NativeSessionLifetime | undefined;
  let opening: Promise<void> | undefined;
  const pending = new Map<string, (result: unknown) => void>();
  window.addEventListener('message', ({ data }) => {
    if (data?.type === 'management.admin-result' && typeof data.requestId === 'string') {
      pending.get(data.requestId)?.(data.result);
    }
  });

  function request<T>(payload: Payload, send: (message: Message) => void): Promise<T | undefined> {
    const requestId = 'management-ui-' + ++serial;
    return new Promise(resolve => {
      const resolveRequest = (value: unknown) => {
        window.clearTimeout(timer);
        pending.delete(requestId);
        resolve(value as T | undefined);
      };
      // The native owner caps I2 calls at 120 seconds, including delivery.
      const timer = window.setTimeout(() => resolveRequest(undefined), 125_000);
      pending.set(requestId, resolveRequest);
      send(payload.type === 'management.index-status' || payload.type === 'management.catalog-export' ? { ...payload, requestId } : { ...payload, v: 1, epoch, requestId } as AdminUiRequest);
    });
  }

  function bind(serviceInstance: string | undefined, send: (message: Message) => void): void {
    if (serviceInstance === instance) return;
    if (serviceInstance !== instance) {
      instance = serviceInstance;
      if (lifetime) dropSession();
      lifetime = undefined;
      opening = undefined;
    }
    if (!serviceInstance) return;
    const original = request<Connection>({ type: 'admin.session' }, send);
    const opened = original.then(connection => {
      if (opening !== opened || instance !== serviceInstance) return;
      opening = undefined;
      if (connection?.epoch !== epoch || connection.serviceInstance !== serviceInstance || !Array.isArray(connection.pending)) {
        refresh();
        return;
      }
      const owner = createNativeSessionLifetime({
        kind: 'native',
        serviceInstance,
        preparations: connection.pending,
        isCurrent: () => instance === serviceInstance && lifetime === owner,
        close: async () => { await request({ type: 'admin.close' }, send); },
        async call(operation, body) {
          const response = await request<AdminUiObservation | { refusal: string }>({ type: 'admin.call', operation, payload: { body } }, send);
          if (response && 'refusal' in response) return { kind: 'failed', status: 409, envelope: {
            schema: 'airk-admin/1', ok: false, error: { code: response.refusal, class: 'refused', retryable: false },
          } };
          if (!response || response.epoch !== epoch) {
            return { kind: 'transport', status: null, message: 'The original request did not return a result.' };
          }
          if ('transport' in response.reply) {
            return { kind: 'transport', status: response.reply.httpStatus, message: response.reply.message };
          }
          return parseEnvelope(response.reply.httpStatus, response.reply.body);
        },
      });
      lifetime = owner;
      adoptNativeSession(owner);
      refresh();
    });
    opening = opened;
  }
  return { bind, reset() { if (!lifetime && !opening) instance = undefined; },
    isOpen: () => lifetime?.isOpen() ?? false, pending: () => opening !== undefined,
    async catalogExport(capture: CatalogExportRequest['capture'], send: (message: Message) => void) {
      const reply = await request<string>({ type: 'management.catalog-export', capture }, send);
      if (typeof reply !== 'string') throw Error('AIRK could not export the retained catalog pages. Check the current index list and try again.');
      return reply;
    },
    indexStatus(indexId: string, send: (message: Message) => void) {
      return request<PublicManagementObservation>({ type: 'management.index-status', indexId }, send);
    },
  };
}
