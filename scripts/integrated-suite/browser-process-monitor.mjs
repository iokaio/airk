// SPDX-License-Identifier: Apache-2.0
import { spawn } from 'node:child_process';
import { once, EventEmitter } from 'node:events';
import { fileURLToPath } from 'node:url';
import { createInterface } from 'node:readline';
import { HarnessFailure } from './browser-common.mjs';

const script = fileURLToPath(new URL('./browser-process-tree.py', import.meta.url));
const processKey = row => row.pid + ':' + row.created;

export async function startProcessMonitor({python, cwd, pid, onSample}) {
  const child = spawn(python, ['-B', script, String(pid)], {cwd, stdio:['pipe','pipe','pipe'], windowsHide:true});
  const lines = createInterface({input:child.stdout});
  const events = new EventEmitter();
  const observed = new Map();
  let before, after, failure, stderr = '', samples = 0, stopping = false;
  const closed = new Promise(resolve => child.once('close', resolve));
  child.on('error',error => { failure = error; });
  child.stdin.on('error',error => { if (error.code !== 'EPIPE') failure = error; });
  child.stderr.setEncoding('utf8');
  child.stderr.on('data',text => { stderr = (stderr + text).slice(-2048); });

  const reportFailure = message => new HarnessFailure(
    message + (failure?.message || stderr.trim() ? ': ' + (failure?.message ?? stderr.trim()) : ''),
  );
  const ready = once(events,'ready',{signal:AbortSignal.timeout(5000)});
  const reading = (async () => {
    try {
      for await (const line of lines) {
        const sample = JSON.parse(line);
        if (sample[0]?.pid !== pid || (before && processKey(sample[0]) !== processKey(before[0]))) {
          throw new Error('The watched service process changed');
        }
        after = sample;
        samples++;
        for (const row of sample.slice(1)) observed.set(processKey(row),row);
        if (!before) {
          before = sample;
          events.emit('ready');
        }
        onSample?.(sample);
      }
    } catch (error) {
      failure = error;
      child.kill();
    } finally {
      if (!stopping && !failure) failure = new Error('The process observer exited before preview finished');
      if (!before) events.emit('ready');
    }
  })();
  try {
    await ready;
    if (failure || !before) throw reportFailure('Could not start the service process observer');
  } catch (error) {
    child.kill();
    await closed;
    await reading;
    if (error.name === 'AbortError') throw reportFailure('Timed out starting the service process observer');
    throw error;
  }

  return {
    async stop() {
      stopping = true;
      child.stdin.end();
      const deadline = setTimeout(() => {
        failure = new Error('The process observer did not stop');
        child.kill();
      },5000);
      try {
        const code = await closed;
        await reading;
        const error = code !== 0 || failure || samples < 2
          ? reportFailure('The service process observation was incomplete') : undefined;
        return {before,after,observed:[...observed.values()],samples,error};
      } finally { clearTimeout(deadline); }
    },
  };
}
