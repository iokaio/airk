# SPDX-License-Identifier: Apache-2.0
"""Exercise the production terminal's raw modes and teardown in a disposable native console or PTY."""
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile
from contextlib import nullcontext
import time

TEST = "cli::workbench::chat::live::terminal::tests::terminal_restoration_child"


def ready(child, path):
    until = time.monotonic() + 12
    while not path.is_file():
        if child.poll() is not None or time.monotonic() >= until:
            raise RuntimeError("Terminal did not enter raw mode")
        time.sleep(0.025)


def exercise(binary, mode, directory):
    proof = directory / (mode + ".ready")
    env = dict(os.environ, AIRK_TEST_TERMINAL_END=mode, AIRK_TEST_TERMINAL_READY=str(proof), TERM="xterm")
    command = [str(binary), "--exact", TEST, "--ignored", "--nocapture"]
    if sys.platform == "win32":
        import ctypes
        import win32console
        source = win32console.GetStdHandle(win32console.STD_INPUT_HANDLE)
        screen = win32console.GetStdHandle(win32console.STD_ERROR_HANDLE)
        original = (source.GetConsoleMode(), screen.GetConsoleMode(), screen.GetConsoleCursorInfo()[1])
        # Python remains attached to the private console while the child handles these events.
        @ctypes.WINFUNCTYPE(ctypes.c_int, ctypes.c_ulong)
        def parent_control(event):
            return int(event in (0, 1))
        kernel = ctypes.windll.kernel32
        if not kernel.SetConsoleCtrlHandler(parent_control, True):
            raise ctypes.WinError()
        child = subprocess.Popen(command, env=env)
        try:
            ready(child, proof)
            if mode in ("interrupt", "break"):
                if not kernel.GenerateConsoleCtrlEvent(0 if mode == "interrupt" else 1, 0):
                    raise ctypes.WinError()
            if child.wait(timeout=12):
                raise RuntimeError("Terminal child failed in " + mode)
            observed = (source.GetConsoleMode(), screen.GetConsoleMode(), screen.GetConsoleCursorInfo()[1])
            if observed != original:
                raise RuntimeError(f"Modes differ after {mode}: {observed} != {original}")
        finally:
            if child.poll() is None:
                child.kill()
                child.wait(timeout=8)
            kernel.SetConsoleCtrlHandler(parent_control, False)
    else:
        import fcntl
        import pty
        import termios
        master, slave = pty.openpty()
        original = termios.tcgetattr(slave)
        def foreground():
            os.setsid()
            fcntl.ioctl(0, termios.TIOCSCTTY, 0)
        child = subprocess.Popen(command, stdin=slave, stdout=slave, stderr=slave, env=env, preexec_fn=foreground)
        try:
            ready(child, proof)
            signals = {"interrupt": signal.SIGINT, "terminate": signal.SIGTERM, "hangup": signal.SIGHUP}
            if mode in signals:
                os.kill(child.pid, signals[mode])
            if child.wait(timeout=12) or termios.tcgetattr(slave) != original:
                raise RuntimeError("PTY restoration failed after " + mode)
        finally:
            if child.poll() is None:
                child.kill()
                child.wait(timeout=8)
            os.close(master)
            os.close(slave)


def main():
    binary = Path(sys.argv[1]).resolve(strict=True)
    if len(sys.argv) == 4:
        exercise(binary, sys.argv[2], Path(sys.argv[3]))
        return
    modes = ["normal", "error", "panic", "interrupt"]
    modes += ["break", "close_callback"] if sys.platform == "win32" else ["terminate", "hangup"]
    provisioned = os.environ.get("AIRK_TEST_TERMINAL_RESTORE_DIR")
    if provisioned and (not Path(provisioned).is_dir() or any(Path(provisioned).iterdir())):
        raise ValueError("Provide an empty directory for terminal restoration receipts")
    with (nullcontext(provisioned) if provisioned else tempfile.TemporaryDirectory()) as root:
        for mode in modes:
            if sys.platform == "win32":
                info = subprocess.STARTUPINFO()
                info.dwFlags |= subprocess.STARTF_USESHOWWINDOW
                info.wShowWindow = 0
                subprocess.run([sys.executable, "-B", __file__, str(binary), mode, root], check=True,
                               creationflags=subprocess.CREATE_NEW_CONSOLE, startupinfo=info, timeout=22)
            else:
                exercise(binary, mode, Path(root))
            print("Restored terminal after " + mode, flush=True)


if __name__ == "__main__":
    main()
