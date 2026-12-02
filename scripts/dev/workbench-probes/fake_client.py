# SPDX-License-Identifier: Apache-2.0
"""Inert NDJSON stream and descendant fixture for the Windows probe."""
import json
import os
import subprocess
import sys
import threading


def launch(mode, stdout=None):
    return subprocess.Popen([sys.executable, "-B", __file__, mode], stdout=stdout)


def main():
    mode = sys.argv[1:2]
    if mode == ["--leaf"]:
        print(os.getpid(), flush=True)
        threading.Event().wait()
    elif mode == ["--parent"]:
        child = launch("--leaf", subprocess.PIPE)
        print(child.stdout.readline().decode().strip(), flush=True)
        threading.Event().wait()
    elif mode == ["--linger"]:
        child = launch("--parent", subprocess.PIPE)
        leaf = int(child.stdout.readline())
        print(json.dumps({"type": "descendants_ready", "pids": [os.getpid(), child.pid, leaf]}),
              flush=True)
        threading.Event().wait()
    else:
        message = json.loads(sys.stdin.buffer.readline())
        assert message["prompt"] == "echo"
        delta = json.dumps({"type": "delta", "text": message["attachment"]}, ensure_ascii=False)
        prefix, suffix = delta.encode().split(b"\xc3", 1)
        os.write(1, prefix + b"\xc3")
        os.write(1, suffix + b"\n")
        print(json.dumps({"type": "result"}), flush=True)


if __name__ == "__main__":
    main()