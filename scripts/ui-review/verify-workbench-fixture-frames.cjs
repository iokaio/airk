// SPDX-License-Identifier: Apache-2.0
// The I4 libtest runner puts native frames on stderr alongside one recording diagnostic.
const { Transform } = require('node:stream');

const prefix = Buffer.from('Workbench recording unavailable (');
const diagnostic = /^Workbench recording unavailable \("([a-z0-9_]+)"\)\r?\n$/;

function fixtureFrames(source, limit, onRecordingDiagnostic) {
  let waiting = Buffer.alloc(0);
  let malformed = false;
  const stream = new Transform({
    transform(chunk, _encoding, callback) {
      if (malformed) {
        callback(null, chunk);
        return;
      }
      waiting = Buffer.concat([waiting, chunk]);
      while (waiting.length) {
        const prefixSize = Math.min(prefix.length, waiting.length);
        if (waiting.subarray(0, prefixSize).equals(prefix.subarray(0, prefixSize))) {
          const end = waiting.indexOf(10);
          if (end === -1 && waiting.length < 160) break;
          const code = end === -1 ? undefined : diagnostic.exec(waiting.subarray(0, end + 1).toString('ascii'))?.[1];
          if (code) {
            onRecordingDiagnostic(code);
            waiting = waiting.subarray(end + 1);
            continue;
          }
          malformed = true;
          break;
        }
        if (waiting.length < 4) break;
        const length = waiting.readUInt32BE();
        if (!length || length > limit) {
          malformed = true;
          break;
        }
        if (waiting.length < length + 4) break;
        this.push(waiting.subarray(0, length + 4));
        waiting = waiting.subarray(length + 4);
      }
      if (malformed) {
        this.push(waiting);
        waiting = Buffer.alloc(0);
      }
      callback();
    },
    flush(callback) {
      // An incomplete or unrelated stream must still reach the native client's decoder.
      callback(null, waiting);
    },
  });
  source.on('error', error => stream.destroy(error));
  return source.pipe(stream);
}

module.exports = { fixtureFrames };
