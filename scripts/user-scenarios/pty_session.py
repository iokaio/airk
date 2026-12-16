# SPDX-License-Identifier: Apache-2.0
"""Hold one console program in a Windows pseudo-terminal and drive it one step at a time.

`serve` starts the program and listens on a loopback port. `send` performs one
action and prints the drawn screen, so a checker reads only what a person would
see. Keys are sent about 100 ms apart. Waits end on a visible result or a deadline.
"""
import argparse
import json
import re
import secrets
import socket
import sys
import threading
import time
from pathlib import Path

KEY_INTERVAL_SECONDS = 0.1
KEYS = {
    "enter": "\r", "esc": "\x1b", "tab": "\t", "backspace": "\x7f", "space": " ",
    "up": "\x1b[A", "down": "\x1b[B", "right": "\x1b[C", "left": "\x1b[D",
    "home": "\x1b[H", "end": "\x1b[F", "pgup": "\x1b[5~", "pgdn": "\x1b[6~",
    "f1": "\x1bOP", "f2": "\x1bOQ", "f3": "\x1bOR", "f4": "\x1bOS", "f5": "\x1b[15~",
    "f6": "\x1b[17~", "f7": "\x1b[18~", "f8": "\x1b[19~", "f9": "\x1b[20~", "f10": "\x1b[21~",
    "ctrl+c": "\x03", "ctrl+q": "\x11", "ctrl+k": "\x0b", "ctrl+u": "\x15",
}


class Session:
    def __init__(self, command, cwd, columns, rows):
        import pyte
        from winpty import PtyProcess

        self.screen = pyte.Screen(columns, rows)
        self.stream = pyte.Stream(self.screen)
        self.lock = threading.Lock()
        self.changed = time.monotonic()
        # pywinpty reads the backend number as text; "0" selects ConPTY.
        self.child = PtyProcess.spawn(command, cwd=cwd, dimensions=(rows, columns), backend="0")
        threading.Thread(target=self._read, daemon=True).start()

    def _read(self):
        while True:
            try:
                data = self.child.read(4096)
            except EOFError:
                return
            if data:
                with self.lock:
                    self.stream.feed(data)
                    self.changed = time.monotonic()

    def text(self):
        with self.lock:
            lines = [line.rstrip() for line in self.screen.display]
        while lines and not lines[-1]:
            lines.pop()
        return "\n".join(lines)

    def write(self, data, gap):
        for piece in data:
            self.child.write(piece)
            time.sleep(gap)

    def wait(self, pattern, timeout):
        wanted = re.compile(pattern)
        deadline = time.monotonic() + timeout
        while True:
            text = self.text()
            if wanted.search(text):
                return True, text
            if time.monotonic() >= deadline or not self.child.isalive():
                return False, self.text()
            time.sleep(0.05)

    def settle(self, quiet, timeout):
        """Return once the drawn screen has stayed the same for `quiet` seconds."""
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            with self.lock:
                idle = time.monotonic() - self.changed
            if idle >= quiet:
                break
            time.sleep(0.05)
        return self.text()

    def act(self, request):
        op = request["op"]
        if op == "type":
            self.write(request["text"], KEY_INTERVAL_SECONDS)
        elif op == "line":
            self.write(request["text"], KEY_INTERVAL_SECONDS)
            self.write([KEYS["enter"]], KEY_INTERVAL_SECONDS)
        elif op == "key":
            presses = [KEYS[request["name"]]] * int(request.get("count", 1))
            self.write(presses, float(request.get("gap", KEY_INTERVAL_SECONDS)))
        elif op == "wait":
            found, text = self.wait(request["pattern"], float(request.get("timeout", 30)))
            return {"found": found, "alive": self.child.isalive(), "screen": text}
        elif op == "close":
            self.child.terminate(force=True)
            return {"alive": False, "screen": self.text()}
        elif op != "screen":
            raise ValueError("unknown action")
        text = self.settle(float(request.get("quiet", 0.6)), float(request.get("timeout", 20)))
        return {"alive": self.child.isalive(), "screen": text}


def serve(args):
    session = Session(args.command, args.cwd, args.columns, args.rows)
    token = secrets.token_hex(16)
    with socket.socket() as listener:
        listener.bind(("127.0.0.1", 0))
        listener.listen(1)
        Path(args.session).write_text(json.dumps({"port": listener.getsockname()[1], "token": token}), "utf-8")
        while True:
            connection, _ = listener.accept()
            with connection, connection.makefile("rw", encoding="utf-8", newline="\n") as channel:
                try:
                    request = json.loads(channel.readline())
                    if request.pop("token", None) != token:
                        raise ValueError("wrong token")
                    reply = session.act(request)
                except Exception as error:  # reported to the caller, which decides
                    reply = {"error": str(error), "screen": session.text()}
                channel.write(json.dumps(reply) + "\n")
                channel.flush()
                if request.get("op") == "close":
                    return


def send(args):
    binding = json.loads(Path(args.session).read_text("utf-8"))
    request = {"op": args.op, "token": binding["token"]}
    if args.op in ("type", "line"):
        request["text"] = args.value
    elif args.op == "key":
        request["name"] = args.value
        if args.count:
            request["count"] = args.count
        if args.gap is not None:
            request["gap"] = args.gap
    elif args.op == "wait":
        request["pattern"] = args.value
    if args.timeout is not None:
        request["timeout"] = args.timeout
    with socket.create_connection(("127.0.0.1", binding["port"])) as connection:
        with connection.makefile("rw", encoding="utf-8", newline="\n") as channel:
            channel.write(json.dumps(request) + "\n")
            channel.flush()
            reply = json.loads(channel.readline())
    label = args.op + (" " + args.value if args.value else "")
    status = "".join(" [%s=%s]" % (name, reply[name]) for name in ("found", "alive", "error") if name in reply)
    block = "=== %s%s\n%s\n" % (label, status, reply["screen"])
    if args.save:
        with open(args.save, "a", encoding="utf-8", newline="\n") as record:
            record.write(block + "\n")
    sys.stdout.reconfigure(encoding="utf-8")
    print(block)


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    modes = parser.add_subparsers(dest="mode", required=True)
    server = modes.add_parser("serve")
    server.add_argument("session")
    server.add_argument("--cwd", required=True)
    server.add_argument("--columns", type=int, default=120)
    server.add_argument("--rows", type=int, default=40)
    server.add_argument("command", nargs=argparse.REMAINDER)
    client = modes.add_parser("send")
    client.add_argument("session")
    client.add_argument("op", choices=("type", "line", "key", "wait", "screen", "close"))
    client.add_argument("value", nargs="?", default="")
    client.add_argument("--count", type=int)
    client.add_argument("--gap", type=float)
    client.add_argument("--timeout", type=float)
    client.add_argument("--save")
    args = parser.parse_args()
    (serve if args.mode == "serve" else send)(args)


if __name__ == "__main__":
    main()
