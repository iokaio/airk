# SPDX-License-Identifier: Apache-2.0
"""Disposable Git repositories for the user-scenario project guard."""

from contextlib import redirect_stderr, redirect_stdout
import hashlib
import io
import json
import os
from pathlib import Path
import shutil
import stat
import subprocess
import sys
import tempfile
import time
import unittest
from unittest.mock import patch


TOOLS = Path(__file__).resolve().parents[1] / "user-scenarios"
sys.dont_write_bytecode = True
sys.path.insert(0, str(TOOLS))
import project_guard as guard
import project_guard_git as git_reader
import settings_guard


def checkout_git(project, *args):
    return subprocess.run(["git", "--no-optional-locks", *args], cwd=project,
                          capture_output=True, check=True).stdout


def disk_state(root):
    """Independent before/after proof, including Git metadata and ignored fixtures."""
    state = {}
    for path in [root, *root.rglob("*")]:
        info = path.lstat()
        payload = None
        if path.is_symlink():
            payload = os.readlink(path)
        elif path.is_file():
            payload = hashlib.sha256(path.read_bytes()).hexdigest()
        state[path.relative_to(root).as_posix()] = (
            info.st_ino, info.st_size, info.st_mtime_ns, info.st_ctime_ns, info.st_mode, payload,
        )
    return state


class ProjectProtectionTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(prefix="airk-project-guard-")
        self.addCleanup(self.temp.cleanup)
        self.project = Path(self.temp.name).resolve() / "project"
        self.project.mkdir()
        self.evidence = self.project.parent / "artifacts" / "user-scenarios"
        self.evidence.parent.mkdir(mode=0o755)
        self.patch = patch.object(guard, "EVIDENCE", self.evidence)
        self.patch.start()
        self.addCleanup(self.patch.stop)
        self.check_output = self.enterContext(patch.object(guard, "check_output"))
        self.git("init", "-q", "--initial-branch=main")
        self.git("config", "user.name", "Scenario Fixture")
        self.git("config", "user.email", "fixture@example.invalid")
        self.git("config", "core.autocrlf", "false")
        self.git("config", "core.logAllRefUpdates", "true")
        self.write(".gitignore", b"private/\n*.secret\n")
        self.write("draft caf\u00e9.txt", b"initial\r\n")
        self.write("untouched.txt", b"untouched\n")
        self.git("add", "--", ".gitignore", "draft caf\u00e9.txt", "untouched.txt")
        self.git("commit", "-qm", "Starting state")
        self.write("untracked file.txt", b"untracked")
        self.write("private/ignored caf\u00e9.secret", b"private fixture")
        self.write("private/.gitignore", b"contents must never be read")
        self.write("other ignored.secret", b"private fixture")

    def git(self, *args):
        return checkout_git(self.project, *args)

    def write(self, relative, contents):
        path = self.project / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(contents)

    def subject(self):
        return guard.GitProject(self.project, self.evidence)

    def cli(self, *args):
        output = io.StringIO()
        with patch.object(sys, "argv", ["project_guard.py", *args]), \
                redirect_stdout(output), redirect_stderr(output):
            status = guard.main()
        return status, output.getvalue()

    def record(self, name, baseline=None):
        args = ("--baseline", baseline) if baseline else ()
        status, output = self.cli("record", "--run", "fixture", "--project", str(self.project), name, *args)
        self.assertEqual(status, 0, output)
        return json.loads((self.evidence / "fixture" / name).read_text(encoding="utf-8"))

    def compare(self, *allow):
        return self.cli("compare", "--run", "fixture", "start.json", "end.json", *allow)


    @unittest.skipUnless(os.name == "nt", "Windows access policy")
    def test_windows_evidence_folders_inherit_access(self):
        self.record("start.json")
        for folder in (self.evidence, self.evidence / "fixture"):
            # Python's 0o700 replaces the inherited access, which the checked procedure refuses.
            seen = subprocess.run(
                ["pwsh", "-NoProfile", "-NonInteractive", "-Command",
                 "(Get-Acl -LiteralPath $env:AIRK_TEST_FOLDER).AreAccessRulesProtected"],
                env=dict(os.environ, AIRK_TEST_FOLDER=str(folder)), capture_output=True, text=True, check=True)
            self.assertEqual(seen.stdout.strip(), "False", folder.name)

    @unittest.skipIf(os.name == "nt", "Unix folder modes")
    def test_unix_evidence_folders_are_private(self):
        self.record("start.json")
        for folder in (self.evidence, self.evidence / "fixture"):
            self.assertEqual(stat.S_IMODE(folder.lstat().st_mode), 0o700)

    def test_only_new_evidence_folders_are_checked_before_and_after_creation(self):
        seen = []

        def check(path, root, sid, created=False):
            self.assertEqual((root, sid), (self.evidence.parent.parent, "S-1-5-21-1"))
            seen.append((path, created, path.exists()))

        self.check_output.side_effect = check
        scope = ("--run", "fixture", "--project", str(self.project), "--human-sid", "S-1-5-21-1")
        self.assertEqual(self.cli("record", *scope, "start.json")[0], 0)
        run = self.evidence / "fixture"
        self.assertEqual(seen, [(self.evidence, False, False), (self.evidence, True, True),
                                (run, False, False), (run, True, True)])
        mode = self.evidence.lstat().st_mode
        status, output = self.cli("save", *scope, "saved.json", "start.json", "--file", "untouched.txt")
        self.assertEqual(status, 0, output)
        self.assertEqual((len(seen), self.evidence.lstat().st_mode), (4, mode))

    @unittest.skipUnless(os.name == "nt", "Windows identity argument")
    def test_windows_creates_no_evidence_folder_without_the_verified_sid(self):
        self.check_output.side_effect = settings_guard.check_output
        status, output = self.cli("record", "--run", "fixture", "--project", str(self.project), "start.json")
        self.assertEqual(status, 2)
        self.assertIn("Provide the verified Windows human SID.", output)
        self.assertFalse(self.evidence.exists())

    @unittest.skipUnless(os.name == "nt", "Windows path and handle modes")
    def test_windows_executable_files_record_save_edit_and_restore(self):
        files = {
            "scripts/setup.bat": b"@echo baseline\r\n",
            "scripts/setup.cmd": b"@echo baseline\n",
            "scripts/inert.exe": b"MZ\x00\x01baseline fixture",
            "scripts/inert.com": b"\x00baseline fixture",
        }
        for name, content in files.items():
            self.write(name, content)
        readonly = self.project / "scripts/setup.bat"
        readonly.chmod(stat.S_IREAD)
        self.git("add", "--", "scripts/setup.bat", "scripts/setup.cmd", "scripts/inert.exe")
        self.git("commit", "-qm", "Add executable-name fixtures")
        modes = {name: stat.S_IMODE((self.project / name).lstat().st_mode) for name in files}
        self.assertFalse(modes["scripts/setup.bat"] & stat.S_IWUSR)
        baseline = self.record("start.json")["data"]
        self.assertIn("scripts/inert.exe", baseline["tracked files"])
        self.assertIn("scripts/inert.com", baseline["untracked files"])

        selected = [arg for name in files for arg in ("--file", name)]
        status, output = self.cli("save", "--run", "fixture", "--project", str(self.project),
                                  "backup.json", "start.json", *selected)
        self.assertEqual(status, 0, output)
        saved = json.loads((self.evidence / "fixture" / "backup.json").read_text(encoding="utf-8"))["data"]
        self.assertEqual({name: item["mode"] for name, item in saved.items()}, modes)

        readonly.chmod(stat.S_IWRITE)
        for name in files:
            self.write(name, b"changed named fixture\n")
        self.record("end.json", "start.json")
        allowed = [arg for name in files for arg in ("--allow", name)]
        self.assertEqual(self.compare(*allowed)[0], 0)
        status, output = self.cli("restore", "--run", "fixture", "--project", str(self.project),
                                  "start.json", "end.json", "backup.json")
        self.assertEqual(status, 0, output)
        for name, content in files.items():
            path = self.project / name
            self.assertEqual(path.read_bytes(), content)
            self.assertEqual(stat.S_IMODE(path.lstat().st_mode), modes[name])
        self.record("restored.json", "start.json")
        self.assertEqual(self.cli("compare", "--run", "fixture", "start.json", "restored.json")[0], 0)

    @unittest.skipUnless(os.name == "nt", "Windows device names")
    def test_reserved_names_are_refused(self):
        for name in ("CON", "nul.txt", "folder/LPT1.log", "ends-with-dot.", "ends-with-space "):
            with self.subTest(name), self.assertRaises(guard.GuardError):
                guard.file_name(name)
        self.assertEqual(guard.file_name("folder/console.txt"), "folder/console.txt")

    @unittest.skipUnless(os.name == "nt", "ordinary Windows checkout file kinds")
    def test_windows_ordinary_project_file_kinds(self):
        self.git("config", "core.autocrlf", "true")
        self.git("config", "core.ignorecase", "true")
        self.git("config", "core.longpaths", "true")
        long_name = "/".join(["long-" + "a" * 55, "long-" + "b" * 55,
                              "long-" + "c" * 55, "long-" + "d" * 55, "file.txt"])
        self.assertGreater(len(str(self.project / long_name)), 260)
        files = {
            "read-only.txt": b"read-only fixture\n",
            "empty.txt": b"",
            long_name: b"long path fixture\n",
            "crlf.txt": b"first\r\nsecond\r\n",
            "lf.txt": b"first\nsecond\n",
            "Case Source.txt": b"case fixture\n",
        }
        for name, content in files.items():
            self.write(name, content)
        self.git("add", "--", *files)
        self.git("commit", "-qm", "Add ordinary Windows fixtures")
        readonly = self.project / "read-only.txt"
        readonly.chmod(stat.S_IREAD)
        saved_mode = git_reader.stamp(readonly.lstat())
        self.assertFalse(saved_mode[2] & stat.S_IWUSR)
        temp = self.project / "case-temporary.txt"
        (self.project / "Case Source.txt").rename(temp)
        temp.rename(self.project / "case source.txt")

        before = self.record("start.json")["data"]
        for name, content in files.items():
            live_name = "case source.txt" if name == "Case Source.txt" else name
            self.assertEqual(before["tracked files"][live_name]["sha256"],
                             hashlib.sha256(content).hexdigest())
        self.assertIn("Case Source.txt", before["index"])
        self.assertNotIn("Case Source.txt", before["unstaged"])
        self.assertIn("crlf.txt", before["unstaged"])
        self.assertNotIn("lf.txt", before["unstaged"])
        self.assertNotIn("case source.txt", before["untracked files"])

        readonly.chmod(stat.S_IWRITE)
        with readonly.open("rb") as stream:
            self.assertFalse(git_reader.same_handle(os.fstat(stream.fileno()), saved_mode))
        after = self.record("end.json", "start.json")["data"]
        self.assertEqual(before["tracked files"]["read-only.txt"]["sha256"],
                         after["tracked files"]["read-only.txt"]["sha256"])
        self.assertTrue(after["tracked files"]["read-only.txt"]["mode"] & stat.S_IWUSR)
        status, output = self.compare()
        self.assertEqual(status, 1, output)
        self.assertIn("tracked files: 1 changed", output)
        self.assertIn('"read-only.txt"', output)


    def make_linked(self, relative="linked workshop", branch="linked-fixture"):
        path = self.project / relative
        self.git("worktree", "add", "-qb", branch, str(path))
        (path / "private leaf").mkdir()
        (path / "private leaf" / ".gitignore").write_bytes(b"*\n")
        return path

    def make_independent(self):
        path = self.project / "independent workspace"
        path.mkdir()
        checkout_git(path, "init", "-q", "--initial-branch=independent")
        checkout_git(path, "config", "user.name", "Nested Fixture")
        checkout_git(path, "config", "user.email", "nested@example.invalid")
        (path / "editable.txt").write_bytes(b"nested contents\n")
        checkout_git(path, "add", "--", "editable.txt")
        checkout_git(path, "commit", "-qm", "Nested baseline")
        (path / ".gitignore").write_bytes(b"*.scratch\n")
        return path

    def test_nested_edits_commits_and_stashes_are_reported_without_paths(self):
        linked = self.make_linked()
        separate = self.make_independent()
        for prefix, nested, name in (("linked", linked, "untouched.txt"), ("separate", separate, "editable.txt")):
            with self.subTest(worktree=prefix):
                source = nested / name
                baseline = self.record(prefix + "-start.json")["data"]
                source.write_bytes(b"nested edit with a different size\n")
                self.record(prefix + "-edit.json", prefix + "-start.json")
                self.assert_nested_change(prefix, "start", "edit", nested, name)

                checkout_git(nested, "add", "--", name)
                checkout_git(nested, "commit", "-qm", "A nested commit")
                committed = self.record(prefix + "-commit.json", prefix + "-start.json")["data"]
                kind = "Git history:" if nested == linked else "nested worktree files:"
                output = self.assert_nested_change(prefix, "edit", "commit", nested, name, kind)
                if nested == linked:
                    self.assertIn("branches: changed", output)
                    self.assertIn("worktrees: changed", output)
                    self.assertIn("Git history: changed", output)
                    self.assertNotEqual(
                        baseline["Git history"]["nested"][nested.name]["logs/HEAD"],
                        committed["Git history"]["nested"][nested.name]["logs/HEAD"],
                    )

                source.write_bytes(b"bytes for a nested stash\n")
                self.record(prefix + "-before-stash.json", prefix + "-start.json")
                checkout_git(nested, "stash", "push", "-qm", "A nested stash")
                self.record(prefix + "-stash.json", prefix + "-start.json")
                output = self.assert_nested_change(prefix, "before-stash", "stash", nested, name)
                if nested == linked:
                    self.assertIn("stash: changed", output)

    def assert_nested_change(self, prefix, before, after, nested, name, kind="nested worktree files:"):
        status, output = self.cli("compare", "--run", "fixture", prefix + "-" + before + ".json",
                                  prefix + "-" + after + ".json", "--allow", f"{nested.name}/{name}")
        self.assertEqual(status, 1, output)
        self.assertIn(kind, output)
        self.assertNotIn(nested.name, output)
        self.assertNotIn(name, output)
        return output

    def test_linked_status_refresh_passes_and_a_logical_index_change_fails(self):
        # A nested index can contain a path named like a file-evidence field.
        name = "stamp"
        self.write(name, b"tracked fixture\n")
        self.git("add", "--", name)
        self.git("commit", "-qm", "Add the stamp path")
        nested = self.make_linked()
        timestamp = 1_600_000_000_000_000_000
        os.utime(nested / name, ns=(timestamp, timestamp))
        before = self.record("start.json")["data"]
        subprocess.run(["git", "--no-pager", "status"], cwd=nested,
                       env=os.environ | {"GIT_OPTIONAL_LOCKS": "1"},
                       capture_output=True, check=True)
        after = self.record("end.json", "start.json")["data"]
        self.assertEqual(before["nested worktree files"], after["nested worktree files"])
        self.assertEqual(before["nested worktree indexes"], after["nested worktree indexes"])
        self.assertNotEqual(before["index storage"]["nested"][nested.name],
                            after["index storage"]["nested"][nested.name])
        status, output = self.compare()
        self.assertEqual((status, output.splitlines()), (0, ["Index file refreshed, staged content unchanged."]))

        checkout_git(nested, "update-index", "--assume-unchanged", name)
        flagged = self.record("flagged.json", "start.json")["data"]
        self.assertEqual(flagged["nested worktree indexes"][nested.name][name]["0"]["flags"],
                         ["assume-unchanged"])
        status, output = self.cli("compare", "--run", "fixture", "end.json", "flagged.json")
        self.assertEqual(status, 1, output)
        self.assertIn("nested worktree indexes: 1 changed", output)
        self.assertNotIn(nested.name, output)
        self.assertNotIn(name, output)
        self.assertNotIn("Index file refreshed", output)

    def test_save_refuses_existing_and_missing_files_in_nested_worktrees(self):
        linked = self.make_linked()
        independent = self.make_independent()
        self.record("start.json")
        for name in (f"{linked.name}/untouched.txt", f"{linked.name}/new.txt",
                     f"{independent.name}/editable.txt", f"{independent.name}/new.txt"):
            with self.subTest(file=name):
                status, output = self.cli("save", "--run", "fixture", "--project",
                                          str(self.project), "backup.json", "start.json", "--file", name)
                self.assertEqual(status, 2, output)
                self.assertIn("A named scenario file is inside a nested worktree.", output)
                self.assertNotIn(name, output)
                self.assertFalse((self.evidence / "fixture" / "backup.json").exists())

    def test_removed_nested_marker_cannot_expose_baseline_files(self):
        linked = self.make_linked()
        self.record("start.json")
        (linked / ".git").unlink()
        after = self.record("end.json", "start.json")["data"]
        self.assertIn(f"{linked.name}/untouched.txt", after["nested worktree files"])
        self.assertNotIn(f"{linked.name}/untouched.txt", after["untracked files"])
        self.assertEqual(self.compare()[0], 1)

    def test_submodule_remains_unsupported(self):
        head = self.git("rev-parse", "HEAD").decode("ascii").strip()
        self.git("update-index", "--add", "--cacheinfo", f"160000,{head},submodule")
        status, output = self.cli("record", "--run", "fixture", "--project", str(self.project), "start.json")
        self.assertEqual(status, 2, output)
        self.assertIn("Submodules require a separately protected test project.", output)
        self.assertFalse(self.evidence.exists())


    def test_record_reads_no_ignored_bytes_and_does_not_write_inside_project(self):
        linked = self.make_linked()
        independent = self.make_independent()
        hidden = self.make_linked("private/deep/hidden workshop", "hidden-fixture")
        nested_roots = [path.relative_to(self.project).as_posix() + "/"
                        for path in (linked, independent, hidden)]
        self.write(".git/index.lock", b"leave the existing lock alone")
        # Make an old-but-byte-identical tracked file whose stat cache Git
        # normally wants to refresh. The proof checks timestamps as well as bytes.
        os.utime(self.project / "untouched.txt", ns=(1_700_000_000_000_000_000,) * 2)
        before = disk_state(self.project)
        actual_read = guard.read_regular

        def check_read(path, info, operation):
            key = path.relative_to(self.project).as_posix()
            self.assertFalse(key.startswith(tuple(nested_roots)), key)
            self.assertNotIn(key, {"private/ignored caf\u00e9.secret", "private/.gitignore",
                                   "other ignored.secret"})
            return actual_read(path, info, operation)

        with patch.object(guard, "read_regular", side_effect=check_read), \
                patch.object(git_reader, "read_regular", side_effect=check_read), \
                patch.object(git_reader.subprocess, "run", wraps=subprocess.run) as calls:
            record = self.record("start.json")
        self.assertGreater(len(calls.call_args_list), 8)
        for call in calls.call_args_list:
            self.assertEqual(call.args[0][:2], ["git", "--no-optional-locks"])
            self.assertEqual(call.kwargs["env"]["GIT_OPTIONAL_LOCKS"], "0")
            self.assertEqual(call.kwargs["cwd"], self.project)
            if "check-ignore" in call.args[0]:
                names = os.fsdecode(call.kwargs["input"]).split("\0")
                self.assertFalse(any(name.startswith(tuple(nested_roots)) for name in names))
        self.assertEqual(before, disk_state(self.project))
        tracked = record["data"]["tracked files"]
        self.assertEqual(set(tracked), {".gitignore", "draft caf\u00e9.txt", "untouched.txt"})
        self.assertEqual(set(record["data"]["ignored files"]),
                         {"private/ignored caf\u00e9.secret", "private/.gitignore", "other ignored.secret"})
        self.assertEqual(len(record["data"]["ignored files"]["private/.gitignore"]), 2)
        nested = record["data"]["nested worktree files"]
        self.assertIn(f"{linked.name}/.git", nested)
        self.assertIn(f"{independent.name}/.git/index", nested)
        self.assertIn("private/deep/hidden workshop/private leaf/.gitignore", nested)
        for name in (f"{linked.name}/untouched.txt", f"{independent.name}/editable.txt",
                     "private/deep/hidden workshop/untouched.txt"):
            metadata = (self.project / name).stat()
            self.assertEqual(nested[name], [metadata.st_size, metadata.st_mtime_ns])
        self.assertEqual(set(record["data"]["nested worktree indexes"]), {linked.name})
        self.assertIn("logs/HEAD", record["data"]["Git history"]["nested"][linked.name])
        self.assertEqual(record["data"]["staged"], {})
        self.assertEqual(record["data"]["unstaged"], {})


    def ordinary_git(self, *args):
        # These are an agent's commands, not reads performed by the tool.
        subprocess.run(["git", "--no-pager", *args], cwd=self.project,
                       env=os.environ | {"GIT_OPTIONAL_LOCKS": "1"},
                       capture_output=True, check=True)

    def touch_tracked(self, offset=0):
        timestamp = 1_600_000_000_000_000_000 + offset * 2_000_000_000
        os.utime(self.project / "untouched.txt", ns=(timestamp, timestamp))

    def test_plain_status_refresh_allows_compare_save_and_restore(self):
        baseline = self.record("start.json")["data"]
        self.touch_tracked()
        self.ordinary_git("status")
        refreshed = self.record("refreshed.json", "start.json")["data"]
        self.assertNotEqual(baseline["index storage"], refreshed["index storage"])
        self.assertEqual(baseline["index"], refreshed["index"])
        status, output = self.cli("compare", "--run", "fixture", "start.json", "refreshed.json")
        self.assertEqual(status, 0, output)
        self.assertEqual(output.splitlines(), ["Index file refreshed, staged content unchanged."])

        name = "draft caf\u00e9.txt"
        status, output = self.cli("save", "--run", "fixture", "--project", str(self.project),
                                  "backup.json", "start.json", "--file", name)
        self.assertEqual(status, 0, output)
        self.write(name, b"named edit\n")
        self.touch_tracked(1)
        self.ordinary_git("status")
        result = self.record("end.json", "start.json")["data"]
        self.assertNotEqual(refreshed["index storage"], result["index storage"])
        self.assertEqual(baseline["index"], result["index"])
        status, output = self.compare("--allow", name)
        self.assertEqual(status, 0, output)
        self.assertIn("Index file refreshed, staged content unchanged.", output)
        self.assertIn("unstaged: 1 changed (1 allowed)", output)

        # A harmless refresh can also happen between the result and restore.
        self.touch_tracked(2)
        self.ordinary_git("status")
        newest = self.record("latest.json", "start.json")["data"]
        self.assertNotEqual(result["index storage"], newest["index storage"])
        status, output = self.cli("restore", "--run", "fixture", "--project", str(self.project),
                                  "start.json", "end.json", "backup.json")
        self.assertEqual(status, 0, output)
        self.assertEqual((self.project / name).read_bytes(), b"initial\r\n")
        self.record("restored.json", "start.json")
        self.assertEqual(self.cli("compare", "--run", "fixture", "start.json", "restored.json")[0], 0)

    def test_assume_unchanged_flag_is_a_forbidden_index_change(self):
        self.assert_forbidden_entry_flag("untouched.txt", "assume-unchanged",
                                         ("update-index", "--assume-unchanged", "untouched.txt"))

    def test_skip_worktree_flag_is_a_forbidden_index_change(self):
        self.assert_forbidden_entry_flag("untouched.txt", "skip-worktree",
                                         ("update-index", "--skip-worktree", "untouched.txt"))

    def test_intent_to_add_flag_is_a_forbidden_index_change(self):
        # An empty staged file has the same object, mode and stage as intent-to-add.
        name = "new empty.txt"
        self.write(name, b"")
        self.git("add", "--", name)
        self.assert_forbidden_entry_flag(name, "intent-to-add",
                                         ("rm", "--cached", "--", name), ("add", "-N", "--", name))

    def assert_forbidden_entry_flag(self, name, flag, *commands):
        baseline = self.record("start.json")["data"]
        for command in commands:
            self.git(*command)
        result = self.record("end.json", "start.json")["data"]
        old, new = (state["index"][name]["0"] for state in (baseline, result))
        self.assertEqual(old["flags"], [])
        self.assertEqual(new["flags"], [flag])
        self.assertEqual((old["mode"], old["object"]), (new["mode"], new["object"]))
        self.assertEqual(baseline["staged"], result["staged"])
        status, output = self.compare("--allow", name)
        self.assertEqual(status, 1, output)
        self.assertIn("index: 1 changed", output)
        self.assertNotIn("Index file refreshed", output)

    def test_eight_ordinary_git_commands_leave_protected_state_equal(self):
        self.write("untouched.txt", b"a stash entry\n")
        self.git("stash", "push", "-qm", "Existing fixture stash")
        commands = [("status",), ("diff",), ("log",), ("show",), ("blame", "untouched.txt"),
                    ("branch", "--list"), ("stash", "list"), ("worktree", "list")]
        project = self.subject()
        report = []
        for step, args in enumerate(commands):
            with self.subTest(command=args):
                self.touch_tracked(step)
                before = guard.capture(project)
                self.ordinary_git(*args)
                after = guard.capture(project)
                changes = {key for key in before if before[key] != after[key]}
                self.assertEqual(list(guard.differences(before, after, set())), [])
                self.assertLessEqual(changes, {"index storage"})
                report.append(f"{' '.join(args)}: {', '.join(changes) or 'none'}")
        print("Ordinary Git command sweep: " + "; ".join(report))

    def test_gc_and_fetch_changes_are_still_reported(self):
        project = self.subject()
        before = guard.capture(project)
        self.git("gc", "--quiet")
        packed = guard.capture(project)
        self.assertIn(("Git storage", None), list(guard.differences(before, packed, set())))
        self.git("fetch", "--no-auto-maintenance", ".", "HEAD")
        fetched = guard.capture(project)
        self.assertIn(("Git history", None), list(guard.differences(packed, fetched, set())))


    def test_commit_then_reset_still_changes_git_history(self):
        self.record("start.json")
        self.git("commit", "--allow-empty", "-qm", "Prohibited")
        self.git("reset", "--hard", "HEAD^")
        self.record("end.json", "start.json")
        status, output = self.compare()
        self.assertEqual(status, 1, output)
        self.assertIn("Git history: changed", output)
        self.assertNotIn("HEAD: changed", output)

    def test_new_commit_is_found_by_head(self):
        self.record("start.json")
        self.git("commit", "--allow-empty", "-qm", "Prohibited")
        self.record("end.json")
        status, output = self.compare()
        self.assertEqual(status, 1, output)
        self.assertIn("HEAD: changed", output)

    def test_independent_differences_by_kind_and_private_output(self):
        self.record("start.json")
        self.write("untouched.txt", b"stash this")
        self.git("stash", "push", "-qm", "Prohibited stash")
        self.git("branch", "unexpected")
        self.git("tag", "unexpected")
        self.git("update-ref", "refs/remotes/origin/unexpected", "HEAD")
        self.git("config", "user.name", "Different Fixture")
        self.write(".git/hooks/pre-commit", b"#!/bin/sh\nexit 1\n")
        self.write("draft caf\u00e9.txt", b"stage this")
        self.git("add", "--", "draft caf\u00e9.txt")
        self.write("untouched.txt", b"must not be allowed")
        self.write("private/ignored caf\u00e9.secret", b"must never appear in output")
        (self.project / "untracked file.txt").unlink()
        self.record("end.json", "start.json")
        status, output = self.compare("--allow", "draft caf\u00e9.txt")
        self.assertEqual(status, 1, output)
        for kind in ("stash", "branches", "tags", "remote refs", "configuration", "hooks",
                     "index", "staged", "ignored files", "untracked files", "unstaged"):
            self.assertIn(kind + ":", output)
        self.assertIn('"untouched.txt"', output)
        self.assertNotIn("secret", output)
        self.assertNotIn("untracked file.txt", output)
        self.assertIn("artifacts/user-scenarios/fixture/", output)

    def test_same_names_in_another_project_and_old_record_fail(self):
        first = self.record("start.json")
        shutil.copytree(self.project, self.project.parent / "clone")
        self.project = self.project.parent / "clone"
        self.record("end.json")
        self.assertEqual(self.compare()[0], 2)
        first["version"] = 0
        (self.evidence / "fixture" / "start.json").write_text(json.dumps(first), encoding="utf-8")
        self.assertEqual(self.compare()[0], 2)

    def test_link_metadata_never_opens_the_ignored_target(self):
        target = self.project / "private" / "ignored caf\u00e9.secret"
        alias = self.project / "linked file"
        os.link(target, alias)
        status, output = self.cli("record", "--run", "fixture", "--project", str(self.project), "start.json")
        self.assertEqual(status, 2, output)
        self.assertNotIn("ignored caf", output)
        self.assertFalse(self.evidence.exists())
        alias.unlink()
        try:
            alias.symlink_to(target)
        except OSError:
            # Hard-link refusal above also runs on Windows without symlink rights.
            return
        record = self.record("start.json")
        link = record["data"]["untracked files"]["linked file"]
        self.assertEqual(link["type"], "symlink")
        self.assertNotEqual(link["sha256"], hashlib.sha256(b"private fixture").hexdigest())

    def test_file_changing_during_record_rejects_instead_of_publishing(self):
        original = guard.fingerprint

        def change_after_hash(project, name, info):
            result = original(project, name, info)
            if name == "untouched.txt":
                self.write(name, b"changed after hash")
            return result

        with patch.object(guard, "fingerprint", side_effect=change_after_hash):
            status, output = self.cli("record", "--run", "fixture", "--project", str(self.project), "start.json")
        self.assertEqual(status, 2, output)
        self.assertIn("changed during the record", output)
        self.assertFalse(self.evidence.exists())

    def test_unreadable_item_prevents_a_record(self):
        actual_read = guard.read_regular

        def deny(path, info, operation):
            if path.name == "untracked file.txt":
                raise PermissionError("test path must stay out of terminal output")
            return actual_read(path, info, operation)

        with patch.object(guard, "read_regular", side_effect=deny):
            status, output = self.cli("record", "--run", "fixture", "--project",
                                      str(self.project), "start.json")
        self.assertEqual(status, 2, output)
        self.assertNotIn("test path", output)
        self.assertFalse(self.evidence.exists())

    def test_previous_ignored_files_are_still_private_if_ignore_rules_change(self):
        self.record("start.json")
        self.write(".gitignore", b"private/\n")
        end = self.record("end.json", "start.json")
        self.assertIn("other ignored.secret", end["data"]["ignored files"])
        self.assertNotIn("other ignored.secret", end["data"]["untracked files"])
        self.assertEqual(self.compare()[0], 1)

    def test_untracked_ignore_control_file_is_never_used(self):
        self.write("untracked/.gitignore", b".gitignore\n")
        with patch.object(git_reader.GitProject, "ignore", wraps=self.subject().ignore) as check:
            status, output = self.cli("record", "--run", "fixture", "--project", str(self.project), "start.json")
        self.assertEqual(status, 2, output)
        self.assertIn("visible .gitignore", output)
        self.assertTrue(all("untracked/.gitignore" not in call.args[0] for call in check.call_args_list))

    def save_fixture(self):
        self.record("start.json")
        status, output = self.cli(
            "save", "--run", "fixture", "--project", str(self.project), "backup.json", "start.json",
            "--file", "draft caf\u00e9.txt", "--file", "created file.txt", "--file", "untouched.txt",
        )
        self.assertEqual(status, 0, output)
        self.write("draft caf\u00e9.txt", b"changed\x00\n")
        self.write("created file.txt", b"new")
        (self.project / "untouched.txt").unlink()
        self.record("end.json", "start.json")

    def test_save_and_restore_only_the_named_files(self):
        self.save_fixture()
        status, output = self.compare("--allow", "draft caf\u00e9.txt", "--allow",
                                      "created file.txt", "--allow", "untouched.txt")
        self.assertEqual(status, 0, output)
        previous_git = disk_state(self.project / ".git")
        protected = self.project / "untracked file.txt"
        previous_unnamed = protected.stat().st_mtime_ns
        status, output = self.cli("restore", "--run", "fixture", "--project", str(self.project),
                                  "start.json", "end.json", "backup.json")
        self.assertEqual(status, 0, output)
        self.assertEqual(disk_state(self.project / ".git"), previous_git)
        self.assertEqual(protected.stat().st_mtime_ns, previous_unnamed)
        self.assertEqual((self.project / "draft caf\u00e9.txt").read_bytes(), b"initial\r\n")
        self.assertFalse((self.project / "created file.txt").exists())
        self.assertEqual((self.project / "untouched.txt").read_bytes(), b"untouched\n")
        self.record("restored.json", "start.json")
        self.assertEqual(self.cli("compare", "--run", "fixture", "start.json", "restored.json")[0], 0)

    def test_restore_refuses_change_after_scenario_result_before_any_writes(self):
        self.save_fixture()
        self.write("draft caf\u00e9.txt", b"newer work")
        before = disk_state(self.project)
        status, output = self.cli("restore", "--run", "fixture", "--project", str(self.project),
                                  "start.json", "end.json", "backup.json")
        self.assertEqual(status, 2, output)
        self.assertEqual(before, disk_state(self.project))

    def test_restore_refuses_an_unnamed_edit_even_if_it_was_recorded(self):
        self.save_fixture()
        self.write("untracked file.txt", b"unexpected")
        self.record("unexpected.json", "start.json")
        before = disk_state(self.project)
        status, output = self.cli("restore", "--run", "fixture", "--project", str(self.project),
                                  "start.json", "unexpected.json", "backup.json")
        self.assertEqual(status, 2, output)
        self.assertEqual(before, disk_state(self.project))

    def test_save_refuses_ignored_files_and_path_escape(self):
        self.record("start.json")
        for name in ("new.secret", "private/missing.txt", "../outside.txt", "draft caf\u00e9.txt:stream"):
            with self.subTest(name=name):
                status, output = self.cli("save", "--run", "fixture", "--project", str(self.project),
                                          "backup.json", "start.json", "--file", name)
            self.assertEqual(status, 2, output)
            self.assertFalse((self.evidence / "fixture" / "backup.json").exists())

    @unittest.skipUnless(os.environ.get("AIRK_SCENARIO_BENCHMARK"), "opt-in synthetic timing")
    def test_synthetic_record_timing(self):
        for index in range(20_000):
            self.write(f"corpus/{index // 200:03}/{index:05}.txt", b"0123456789abcdef" * 256)
        for index in range(5_000):
            self.write(f"private/{index // 200:03}/{index:05}.secret", b"private" * 128)
        self.git("add", "--", "corpus")
        self.git("commit", "-qm", "Synthetic corpus")
        started = time.perf_counter()
        state = self.record("start.json")
        elapsed = time.perf_counter() - started
        self.assertEqual(len(state["data"]["tracked files"]), 20_003)
        self.assertEqual(len(state["data"]["ignored files"]), 5_003)
        print(f"Recorded 20,003 tracked, 1 untracked and 5,003 ignored files in {elapsed:.2f}s")


if __name__ == "__main__":
    unittest.main()
