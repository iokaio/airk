// SPDX-License-Identifier: Apache-2.0
// Serve the sealed product UI with fictional data through its normal browser entry point.
import { createServer } from 'node:http';
import { once } from 'node:events';
import { readFile } from 'node:fs/promises';
import { describe, indexes, project, respond } from '../../ui/test/fixtures/workbenchSearch.mjs';

export const projectName = 'Payout demo';
export const logBinding = '06'.repeat(32);
export const projectRoot = 'C:\\Users\\demo\\payout';
export const projectBase = '/admin/spaces/' + project;
export const projectsPage = '/admin/spaces/service/manage/projects';
export const indexLibrary = '/admin/spaces/service/manage/index-library';

export async function projectShellFixture(files, { state = 'catalogued', beforeDescribe, scopedResult, exchange, logout } = {}) {
  const index = indexes[0];
  const description = describe([{ ...index, root: projectRoot, name: 'Payout export' }], { state, name: projectName });
  const response = {
    'project.describe': state === 'not_found' ? { state, project_id: project } : description,
    'catalog.detail': { detail: { namespace: description.namespace, revision: description.catalog_revision,
      item: { kind: 'index', value: { id: index.id, name: 'Payout export', backing: { binding: logBinding } } } } },
    'service.health': { status: 'health', observation: { instance: '23'.repeat(16) } },
    'logs.project_recent': { status: 'scoped_logs', page: { project: logBinding, records: [] } },
    'agents.settings': { status: 'agent_settings', document: {
      schema: 'airk.agent.settings/1', path: 'agent-settings.json', exists: true,
      revision: '0123456789abcdef', digest: 'fedcba9876543210', section: '',
      entries: [], sections: [], problems: [],
    } },
  };
  const csp = JSON.parse(await readFile(new URL('../../../fixtures/split/i3/headers.json', import.meta.url)));
  const assets = new Map(await Promise.all(Object.entries(files).map(async ([name, entry]) =>
    [name, { type: entry.type, bytes: entry.bytes ?? await readFile(entry.path) }])));
  const requests = [];
  const server = createServer(async (request, reply) => {
    const { pathname: path, search } = new URL(request.url, 'http://127.0.0.1');
    if (search && path.startsWith('/admin/spaces/')) return reply.writeHead(404).end();
    if (request.method === 'GET' && path.startsWith('/admin/assets/')) {
      const asset = assets.get(path.split('/').at(-1));
      if (asset) return reply.writeHead(200, { 'Content-Type': asset.type }).end(asset.bytes);
    }
    if (request.method === 'GET' && path.startsWith('/admin/spaces/')) {
      return reply.writeHead(200, Object.fromEntries(csp.kinds.shell)).end(assets.get('index.html').bytes);
    }
    if (request.method === 'POST' && path === '/admin/api/v1/session/logout') {
      const chunks = [];
      for await (const chunk of request) chunks.push(chunk);
      const logoutRequest = { method: request.method, path: request.url, headers: request.headers, body: Buffer.concat(chunks).toString() };
      if (logout) return logout(logoutRequest, reply);
      if (logoutRequest.body || request.headers['x-airk-request'] !== '1') return reply.writeHead(400).end();
      return reply.writeHead(204, { 'Set-Cookie': 'airk_local=; HttpOnly; SameSite=Strict; Path=/admin; Max-Age=0' }).end();
    }
    if (request.method === 'POST' && path.startsWith('/admin/api/v1/')) {
      const operation = path.split('/').at(-1);
      const chunks = [];
      for await (const chunk of request) chunks.push(chunk);
      const body = JSON.parse(Buffer.concat(chunks).toString());
      const call = { path, operation, body };
      requests.push(call);
      if (operation === 'project.describe') await beforeDescribe?.();
      const custom = await exchange?.(call);
      // A live view stays open for as long as the test keeps it open.
      if (custom?.stream) {
        reply.writeHead(200, { 'Content-Type': 'application/x-ndjson' });
        await custom.stream(line => reply.write(JSON.stringify(line) + '\n'));
        return reply.end();
      }
      const envelope = custom?.envelope ?? {
        result: await scopedResult?.(call) ?? response[operation] ?? (operation === 'catalog.page' ? respond(operation, body) : {}),
      };
      return reply.writeHead(custom?.status ?? 200, Object.fromEntries(csp.kinds.api))
        .end(JSON.stringify({ schema: 'airk-admin/1', operation, ok: true, ...envelope }));
    }
    reply.writeHead(404).end();
  });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  return { origin: 'http://127.0.0.1:' + server.address().port, requests,
    close: () => new Promise((resolve, reject) => server.close(error => error ? reject(error) : resolve())) };
}
