// SPDX-License-Identifier: Apache-2.0
// Windows DOM fixtures only. A sidecar survives partial recursive removal.
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { lstat, mkdir, readFile, readdir, realpath, rename, rm, unlink, writeFile } from 'node:fs/promises';
import { once } from 'node:events';
import { connect, createServer } from 'node:net';
import { tmpdir } from 'node:os';
import { basename, dirname, join } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { verifyEmptyWindowsJobs } from './windowsBrowserJob.mjs';

const prefix = 'airk-shared-ui-dom-';
const uuid = '[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}';
const ownerId = new RegExp('^' + uuid + '$');
const markerName = new RegExp('^' + prefix + '(' + uuid + ')\\.owner(?:\\.reaping-(' + uuid + '))?$');
const schema = 'airk.dom-test-profile/1';

function paths(root, id) {
  const directory = join(root, prefix + id);
  return { root, id, directory, userDataDir: join(directory, 'profile'), marker: directory + '.owner' };
}

export async function retryWindowsRemoval(action) {
  const end = performance.now() + 2000;
  for (let attempt = 0; ; attempt++) {
    try { return await action(); } catch (error) {
      if (process.platform !== 'win32' || !['EBUSY', 'EPERM', 'ENOTEMPTY'].includes(error.code) ||
          attempt >= 7 || performance.now() >= end) throw error;
      await delay(Math.min(25 * (2 ** attempt), Math.max(0, end - performance.now())));
    }
  }
}

// The kernel releases this lease on process exit, including a worker crash.
// A random pipe per worker avoids treating a reused PID as the old owner.
const owner = randomUUID();
const pipe = id => '\\\\.\\pipe\\airk-dom-test-owner-' + id;
let lease;
function holdLease() {
  if (!lease) {
    const server = createServer(socket => socket.destroy());
    lease = once(server, 'listening').then(() => server.unref());
    server.listen(pipe(owner));
  }
  return lease;
}

async function live(id) {
  const socket = connect(pipe(id));
  try {
    await once(socket, 'connect', { signal: AbortSignal.timeout(1000) });
    return true;
  } catch (error) {
    // Only absence proves that this specific owner is gone.
    if (error.code === 'ENOENT') return false;
    if (error.code === 'ABORT_ERR' || error.code === 'EBUSY' || error.code === 'EACCES') return true;
    throw error;
  } finally { socket.destroy(); }
}

async function readMarker(profile) {
  const info = await lstat(profile.marker);
  if (!info.isFile() || info.nlink !== 1 || info.size > 4096) return;
  let mark;
  try { mark = JSON.parse(await readFile(profile.marker, 'utf8')); } catch (error) {
    if (error instanceof SyntaxError) return;
    throw error;
  }
  if (mark?.schema === schema && mark.root === profile.root && mark.id === profile.id &&
      typeof mark.owner === 'string' && ownerId.test(mark.owner)) return mark;
}

async function removeProfile(profile) {
  const { root, directory, marker, id } = profile;
  assert.equal(root, await realpath(tmpdir()));
  assert.equal(dirname(directory), root);
  assert.equal(dirname(marker), root);
  assert.equal(markerName.exec(basename(marker))?.[1], id);
  assert.equal(basename(directory), prefix + id);
  assert.ok(await readMarker(profile), 'Profile marker no longer matches');
  await retryWindowsRemoval(async () => {
    const info = await lstat(directory).catch(error => {
      if (error.code !== 'ENOENT') throw error;
    });
    if (!info) return;
    assert.ok(info.isDirectory() && !info.isSymbolicLink(), 'Refusing a replaced browser profile');
    assert.equal(await realpath(directory), directory);
    await rm(directory, { recursive: true, maxRetries: 0 });
  });
  await retryWindowsRemoval(() => unlink(marker));
}

export async function sweepWindowsProfiles() {
  const root = await realpath(tmpdir());
  for (const name of await readdir(root)) {
    const match = markerName.exec(name);
    if (!match) continue;
    const profile = paths(root, match[1]);
    profile.marker = join(root, name);
    const claimed = profile.directory + '.owner.reaping-' + owner;
    try {
      const mark = await readMarker(profile);
      if (!mark || await live(mark.owner) || (match[2] && await live(match[2]))) continue;
      await holdLease();
      // The launcher denies rename from before creating the browser until it
      // closes the job. Claiming also fences any launcher still starting up.
      await retryWindowsRemoval(() => rename(profile.marker, claimed));
    } catch (error) {
      if (error.code === 'ENOENT') continue; // Claimed by another worker.
      throw error;
    }
    profile.marker = claimed;
    await verifyEmptyWindowsJobs([profile.id], {waitForDrain: true});
    await removeProfile(profile);
  }
}

export async function createWindowsProfile() {
  const root = await realpath(tmpdir());
  await holdLease();
  const profile = paths(root, randomUUID());
  await writeFile(profile.marker, JSON.stringify({ schema, root, id: profile.id, owner }),
    { flag: 'wx', mode: 0o600 });
  try { await mkdir(profile.directory, { mode: 0o700 }); } catch (error) {
    await unlink(profile.marker);
    throw error;
  }
  try {
    await mkdir(profile.userDataDir, { mode: 0o700 });
  } catch (error) {
    await removeProfile(profile);
    throw error;
  }
  return { ...profile, remove: () => removeProfile(profile) };
}
