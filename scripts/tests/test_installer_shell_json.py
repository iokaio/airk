# SPDX-License-Identifier: Apache-2.0
"""Exercise actual shell serializer functions without native setup."""
import itertools
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
GIT_BASH = Path('C:/Program Files/Git/bin/bash.exe')
BASH = str(GIT_BASH) if os.name == 'nt' and GIT_BASH.is_file() else shutil.which('bash')
SH = BASH if os.name == 'nt' else shutil.which('sh')
FIELDS = ['schema', 'operation_id', 'kind', 'created_unix_ms', 'expires_unix_ms', 'requested_by', 'acknowledgements', 'locations', 'payload_inventory_sha256', 'options']


def function(text, name):
    start = text.index(name + '() {')
    return text[start:text.index('\n}', start) + 2]


def installer_shell(case, wrapper):
    shell = BASH if wrapper.startswith('installers/macos/') else SH
    if shell is None:
        case.skipTest(f'the declared installer interpreter for {wrapper} is unavailable')
    return shell


class ShellCanonicalOperation(unittest.TestCase):
    def test_both_real_serializers_preserve_unicode_quotes_and_backslashes(self):
        for name, requested_by in [('installers/linux/install.sh.in', 'install-sh'), ('installers/macos/Install AIRK.command.in', 'dmg')]:
            with self.subTest(wrapper=name), tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                (root / 'payload').mkdir()
                (root / 'payload/payload-inventory.json').write_bytes(b'{}')
                (root / 'work').mkdir()
                prefix = '/Users/fixture-\u00e9-\u65e5\u672c\u8a9e-\U0001f642'
                locations = {role: prefix + '/' + role + ' "quoted"' + chr(92) + 'literal' for role in ['program', 'data', 'state', 'cache', 'logs']}
                for role, value in locations.items():
                    (root / role).write_text(value, encoding='utf-8', newline='')
                text = (ROOT / name).read_text(encoding='utf-8')
                serializer = function(text, 'write_operation')
                encoder = text[text.index('json_path() {'):text.index('\n', text.index('json_path() {'))]
                assignments = '\n'.join('j_' + role + '=$(json_path "$(cat "' + (root / role).as_posix() + '")")' for role in locations)
                script = 'set -eu\numask 077\nexport LC_ALL=C\n' + encoder + '\n' + assignments + '\n' + serializer + '\nsequence=0\nwork="$CASE_WORK"\ninventory_sha256=' + ('5' * 64) + '\nwrite_operation install false false false\n'
                (root / 'case.sh').write_text(script, encoding='utf-8', newline='')
                result = subprocess.run([installer_shell(self, name), (root / 'case.sh').as_posix()], cwd=root, env={**os.environ, 'CASE_WORK': (root / 'work').as_posix()}, capture_output=True, timeout=30)
                self.assertEqual(result.returncode, 0, result.stderr.decode('utf-8', 'replace'))
                raw = (root / 'work/operation-1/operation.json').read_bytes()
                operation = json.loads(raw)
                self.assertEqual(raw, (json.dumps(operation, ensure_ascii=False, separators=(',', ':')) + '\n').encode('utf-8'))
                self.assertEqual(list(operation), FIELDS)
                self.assertEqual(operation['locations'], locations)
                self.assertEqual(operation['requested_by'], requested_by)
                self.assertEqual(operation['options'], {'login_startup': False, 'start': False, 'delete_indexes': 'keep'})
                self.assertEqual((root / 'work/operation-1/operation-request.json').read_bytes(), raw)


class ShellOriginalRecovery(unittest.TestCase):
    def test_replacement_prepare_streams_recovery_and_keeps_machine_output(self):
        for wrapper in ['installers/linux/install.sh.in', 'installers/macos/Install AIRK.command.in']:
            with self.subTest(wrapper=wrapper), tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                source = (ROOT / wrapper).read_text(encoding='utf-8')
                script = (
                    'set -eu\n'
                    'work="$CASE_ROOT"\n'
                    'operation="$CASE_ROOT/request.json"\n'
                    'setup_kind=upgrade\n'
                    'native() {\n'
                    '  printf "candidate report\\n"\n'
                    '  printf "To finish it, run:\\nverified-setup-command\\n" >&2\n'
                    '  return 73\n'
                    '}\n'
                    + function(source, 'run_setup')
                    + '\nrun_setup native --prepare\n'
                )
                result = subprocess.run(
                    [installer_shell(self, wrapper)], input=script.encode('utf-8'),
                    env={**os.environ, 'CASE_ROOT': root.as_posix()}, capture_output=True, timeout=30,
                )
                self.assertEqual(result.returncode, 73)
                self.assertEqual(result.stdout, b'')
                self.assertEqual(result.stderr, b'To finish it, run:\nverified-setup-command\n')
                self.assertEqual((root / 'setup.out').read_bytes(), b'candidate report\n')
                self.assertFalse((root / 'setup.err').exists())

    def test_a_failed_prepare_says_nothing_was_placed_only_when_airk_is_unchanged(self):
        operation_id = "0e" * 16
        for wrapper in ["installers/linux/install.sh.in", "installers/macos/Install AIRK.command.in"]:
            source = (ROOT / wrapper).read_text(encoding="utf-8")
            resumed = source.index('if [ -n "$resume" ]; then\n    operation=$resume')
            resumed = source[source.index("        run_setup", resumed):source.index("\n    fi\n", resumed)]
            fresh = source.index('run_setup "$image" --prepare || ', source.index("# Retirement and the drain run"))
            fresh = source[fresh:source.index("\n", fresh)]
            shell = installer_shell(self, wrapper)
            for (name, step), kind, owner in itertools.product(
                (("fresh", fresh), ("resumed", resumed)), ("install", "repair", "upgrade"), ("none", "other", "this")
            ):
                with self.subTest(wrapper=wrapper, step=name, kind=kind, owner=owner), tempfile.TemporaryDirectory() as directory:
                    root = Path(directory)
                    (root / "install-pointer").mkdir()
                    active = root / "install-pointer/active-setup.json"
                    # The earlier installation's own setup is named in the same record.
                    if owner != "none":
                        new = operation_id if owner == "this" else "1f" * 16
                        active.write_text(
                            '{"operation":{"operation_id":"%s"},"prior":{"operation_id":"%s"}}' % (new, "2a" * 16),
                            encoding="utf-8", newline="",
                        )
                    helpers = "".join(
                        function(source, helper) + "\n" for helper in ("setup_owns", "prepare_failed") if helper + "() {" in source
                    )
                    script = (
                        "set -eu\n"
                        'fail() { printf "AIRK installer: %s\\n" "$*" >&2; exit 83; }\n'
                        f"id={operation_id}; setup_kind={kind}; image=native\n"
                        'pointer="$CASE_ROOT/install-pointer/current.json"\n'
                        'setup_failure() { printf "Error: service_drain_failed\\n" >&2; }\n'
                        "run_setup() { return 1; }\n" + helpers + step + "\n"
                    )
                    result = subprocess.run(
                        [shell, "-s"], input=script, capture_output=True, text=True, timeout=20,
                        env={**os.environ, "CASE_ROOT": root.as_posix()},
                    )
                    self.assertEqual(result.returncode, 83, result.stderr)
                    last = result.stderr.splitlines()[-1]
                    if owner != "this":
                        expected = (
                            "setup did not prepare the installation; nothing was placed." if name == "fresh"
                            else "original setup could not resume preparation; nothing was placed."
                        )
                    elif kind == "install":
                        expected = "setup is not finished. Fix the problem shown above, then run the same installer again."
                    else:
                        expected = ("setup is not finished, and AIRK cannot start again until it is. "
                                    "Fix the problem shown above, then run the command shown above.")
                    self.assertEqual(last, f"AIRK installer: {expected}")

    def test_native_location_scalar_preserves_trailing_lf_empty_and_failure(self):
        for wrapper in ['installers/linux/install.sh.in', 'installers/macos/Install AIRK.command.in']:
            for value in ['', '/original/root\n', '/original/root.\n\n', '/original/root.', '/original/\u00e9-\u65e5\U0001f642']:
                for code in [0, 73]:
                    with self.subTest(wrapper=wrapper, value=value, native_exit=code), tempfile.TemporaryDirectory() as directory:
                        root = Path(directory)
                        (root / 'scalar').write_bytes(value.encode('utf-8'))
                        helper = function((ROOT / wrapper).read_text(encoding='utf-8'), 'recovery_location')
                        script = 'set -eu\nrecovery_field() { cat "$CASE_ROOT/scalar"; return '+str(code)+'; }\n'+helper+'\nprogram=unassigned\nif recovery_location program; then printf success > "$CASE_ROOT/result"; else printf "%s" "$?" > "$CASE_ROOT/result"; fi\nprintf "%s" "$program" > "$CASE_ROOT/observed"\n'
                        (root / 'case.sh').write_text(script, encoding='utf-8', newline='')
                        result = subprocess.run([installer_shell(self, wrapper), (root / 'case.sh').as_posix()], env={**os.environ, 'CASE_ROOT':root.as_posix()}, capture_output=True, timeout=30)
                        self.assertEqual(result.returncode, 0, result.stderr.decode('utf-8', 'replace'))
                        self.assertEqual((root / 'result').read_bytes(), b'success' if code == 0 else b'73')
                        self.assertEqual((root / 'observed').read_bytes(), value.encode('utf-8') if code == 0 else b'unassigned')

    def test_native_wrapper_lease_reexec_preserves_original_and_silent_flag(self):
        for wrapper in ['installers/linux/install.sh.in','installers/macos/Install AIRK.command.in']:
            for silent in [False,True]:
                with self.subTest(wrapper=wrapper,silent=silent), tempfile.TemporaryDirectory() as directory:
                    root=Path(directory)
                    (root / 'native.sh').write_text('#!/bin/sh\nif [ "${5:-}" = --recovery-field ]; then printf false; else printf "%s\\n" "$@" > "$CASE_ROOT/observed-args"; printf "%s" "$AIRK_INSTALLER_INVOKING_PATH" > "$CASE_ROOT/observed-path"; fi\n',encoding='utf-8',newline='')
                    (root / 'native.sh').chmod(0o700)
                    text=(ROOT / wrapper).read_text(encoding='utf-8')
                    original='/private/original request é/operation-request.json'
                    script='set -eu\nwork="$CASE_ROOT"\nimage="$CASE_ROOT/native.sh"\nunattended='+('true' if silent else 'false')+'\ninvoking_path="/original path:/bin"\npackage_dir="/verified original"\ninstaller_dir="/verified original"\nfail() { exit 81; }\n'+function(text,'lease_wrapper')+'\nlease_wrapper "'+original+'"\nexit 91\n'
                    (root / 'case.sh').write_text(script,encoding='utf-8',newline='')
                    result=subprocess.run([installer_shell(self, wrapper),(root / 'case.sh').as_posix()],env={**os.environ,'CASE_ROOT':root.as_posix()},capture_output=True,timeout=30)
                    self.assertEqual(result.returncode,0,result.stderr.decode('utf-8','replace'))
                    expected=['__airk_role','setup','--operation',original,'--wrapper-lease-script','/verified original/'+('Install AIRK.command' if 'macos' in wrapper else 'install.sh')]
                    if silent: expected.append('--wrapper-silent')
                    self.assertEqual((root / 'observed-args').read_text(encoding='utf-8').splitlines(),expected)
                    self.assertEqual((root / 'observed-path').read_text(encoding='utf-8'), '/original path:/bin')

    def test_resume_refuses_option_overrides_before_native_execution(self):
        for wrapper in ['installers/linux/install.sh.in', 'installers/macos/Install AIRK.command.in']:
            with self.subTest(wrapper=wrapper), tempfile.TemporaryDirectory() as directory:
                root=Path(directory)
                request=root / 'operation-request.json'
                request.write_bytes(b'opaque original request')
                for arguments in [['--no-start'], ['--program-dir', '/foreign'], ['--acknowledge-reset']]:
                    result=subprocess.run([installer_shell(self, wrapper), (ROOT / wrapper).as_posix(), '--resume', request.as_posix(), *arguments], capture_output=True, timeout=30)
                    self.assertNotEqual(result.returncode, 0)
                    self.assertIn(b'overrides are forbidden', result.stderr)
                    self.assertEqual(request.read_bytes(), b'opaque original request')

    def test_native_removal_resume_reconciles_before_original_completion(self):
        for wrapper in ['installers/linux/install.sh.in', 'installers/macos/Install AIRK.command.in']:
            boundaries = ['before_image_removal', 'already_closed', 'image_removed_receipt_open']
            if 'macos' in wrapper:
                boundaries.extend(['older_payload', 'login_refused', 'legacy_submitted'])
            for boundary in boundaries:
                with self.subTest(wrapper=wrapper, boundary=boundary), tempfile.TemporaryDirectory() as directory:
                    root = Path(directory)
                    completed = boundary == 'already_closed'
                    image_removed = boundary == 'image_removed_receipt_open'
                    login_refused = boundary in ('login_refused', 'legacy_submitted')
                    submitted = boundary == 'legacy_submitted'
                    inventory_digest = ('6' if boundary == 'older_payload' else '5') * 64
                    original=b'opaque original removal request\n'
                    (root / 'operation-request.json').write_bytes(original)
                    fields={'kind':'uninstall', 'requested-by':'airkctl', 'inventory-sha256':inventory_digest,
                            'wrapper-lease-held':'true', 'completion-required':'false' if completed else 'true'}
                    fields.update({role:'/original/'+role for role in ['program','data','state','cache','logs']})
                    for name,value in fields.items(): (root / name).write_text(value, encoding='utf-8', newline='')
                    receipt = root / 'setup-receipt.json'
                    closed_receipt = b'{"closed":true}\n'
                    raw_receipt = closed_receipt if completed else b'{"closed":false}\n'
                    receipt.write_bytes(raw_receipt)
                    if image_removed:
                        (root / 'image-removed').touch()
                    if login_refused:
                        (root / 'login-refused').touch()
                    if submitted:
                        (root / 'legacy-submitted').touch()
                    (root / 'native.sh').write_text(
                        '#!/bin/sh\n[ "$4" = "$CASE_ROOT/operation-request.json" ] || exit 81\n'
                        'if [ "${5:-}" = --recovery-field ]; then\n'
                        '    [ "$6" != completion-required ] || [ ! -f "$CASE_ROOT/image-removed" ] || exit 82\n'
                        '    cat "$CASE_ROOT/$6"\n'
                        'else\n'
                        '    if [ -f "$CASE_ROOT/login-refused" ]; then\n'
                        '        echo "login_startup_removal_failed: installation identity differs" >&2\n'
                        '        if [ -f "$CASE_ROOT/legacy-submitted" ]; then\n'
                        '            echo "Turn off the AIRK entry under Login Items & Extensions." >&2\n'
                        '            printf "\x27./Install AIRK.command\x27 --resume \x27%s\x27\\n" "$4" >&2\n'
                        '        fi\n'
                        '        exit 1\n'
                        '    fi\n'
                        '    printf complete > "$CASE_ROOT/completed"\n'
                        '    printf \'{"closed":true}\\n\' > "$CASE_ROOT/setup-receipt.json"\n'
                        'fi\n',
                        encoding='utf-8', newline='',
                    )
                    (root / 'native.sh').chmod(0o700)
                    text=(ROOT / wrapper).read_text(encoding='utf-8')
                    start=text.index('recovery_field() {')
                    end=text.index('\nsupport=',start) if 'macos' in wrapper else text.index('\nd_program=',start)
                    refusal = function(text, 'fail') if 'macos' in wrapper else 'fail() { echo "$*" >&2; exit 1; }'
                    script='set -eu\n'+refusal+'\nwork="$CASE_ROOT"\nresume="$CASE_ROOT/operation-request.json"\nimage="$CASE_ROOT/native.sh"\ninvoking_path=/usr/bin\ninventory_sha256='+'5'*64+'\n'+text[start:end]+'\nexit 91\n'
                    (root / 'case.sh').write_text(script,encoding='utf-8',newline='')
                    result=subprocess.run([installer_shell(self, wrapper),(root / 'case.sh').as_posix()],cwd=root,env={**os.environ,'CASE_ROOT':root.as_posix()},capture_output=True,timeout=30)
                    success = b'Original native removal completed; retained diagnostics are preserved.'
                    if image_removed:
                        self.assertEqual(result.returncode, 1)
                        self.assertIn(b'original removal state could not be reconciled.', result.stderr)
                        self.assertNotIn(success, result.stdout)
                        self.assertEqual(receipt.read_bytes(), raw_receipt)
                    elif login_refused:
                        self.assertEqual(result.returncode, 1)
                        self.assertIn(b'login_startup_removal_failed', result.stderr)
                        if submitted:
                            self.assertIn(b'Login Items & Extensions', result.stderr)
                            command = f"'./Install AIRK.command' --resume '{(root / 'operation-request.json').as_posix()}'"
                            self.assertIn(command.encode(), result.stderr)
                            self.assertNotIn(b'No verified next command is available', result.stderr)
                        else:
                            self.assertIn(b'No verified next command is available', result.stderr)
                        self.assertNotIn(success, result.stdout)
                        self.assertEqual(receipt.read_bytes(), raw_receipt)
                    else:
                        self.assertEqual(result.returncode, 0, result.stderr.decode('utf-8', 'replace'))
                        self.assertIn(success, result.stdout)
                        self.assertEqual(receipt.read_bytes(), closed_receipt)
                    self.assertEqual((root / 'completed').exists(), not (completed or image_removed or login_refused))
                    self.assertEqual((root / 'operation-request.json').read_bytes(), original)

    def test_scalar_projection_preserves_original_and_completed_resume_skips_prepare(self):
        for wrapper, requested_by in [('installers/linux/install.sh.in', 'install-sh'), ('installers/macos/Install AIRK.command.in', 'dmg')]:
            for completed in [False, True]:
                with self.subTest(wrapper=wrapper, completed=completed), tempfile.TemporaryDirectory() as directory:
                    root = Path(directory)
                    original = b'original operation bytes remain opaque to the wrapper\n'
                    (root / 'operation-request.json').write_bytes(original)
                    fields = {'requested-by': requested_by, 'kind': 'repair', 'inventory-sha256': '5' * 64,
                              'wrapper-lease-held':'true', 'start':'true', 'completion-required':'false' if completed else 'true', 'placement-required': 'false' if completed else 'true', 'operation-id': '0e' * 16}
                    for role in ['program', 'data', 'state', 'cache', 'logs']:
                        fields[role] = '/Users/fixture-\u00e9-\u65e5\u672c\u8a9e-\U0001f642/' + role + ' \"quoted\"' + chr(92) + 'literal.\n\n'
                    for name, value in fields.items():
                        (root / name).write_text(value, encoding='utf-8', newline='')
                    stub = root / 'native.sh'
                    stub.write_text('#!/bin/sh\n[ "$1" = __airk_role ] && [ "$2" = setup ] && [ "$3" = --operation ] && [ "$4" = "$CASE_ROOT/operation-request.json" ] && [ "$5" = --recovery-field ] || exit 81\ncat "$CASE_ROOT/$6"\n', encoding='utf-8', newline='')
                    stub.chmod(0o700)
                    text = (ROOT / wrapper).read_text(encoding='utf-8')
                    start = text.index('recovery_field() {')
                    end = text.index('\nsupport=', start) if requested_by == 'dmg' else text.index('\nd_program=', start)
                    projection = text[start:end]
                    start = text.index('if [ -n "$resume" ]; then\n    operation=$resume')
                    end = text.index('\nelse\nwrite_operation', start)
                    prepare = text[start:end] + '\nfi\n'
                    script = 'set -eu\nfail() { echo "$*" >&2; exit 1; }\nwork="$CASE_ROOT"\nresume="$CASE_ROOT/operation-request.json"\nimage="$CASE_ROOT/native.sh"\ninvoking_path=/usr/bin\nunattended=true\ninventory_sha256=' + '5' * 64 + '\n' + projection + '\nrun_setup() { printf "%s" "$operation" > "$CASE_ROOT/prepared"; }\nsetup_failure() { :; }\n' + prepare
                    script += '\nfor role in program data state cache logs; do eval "value=\\$$role"; printf "%s" "$value" > "$CASE_ROOT/observed-$role"; done\n'
                    (root / 'case.sh').write_text(script, encoding='utf-8', newline='')
                    result = subprocess.run([installer_shell(self, wrapper), (root / 'case.sh').as_posix()], cwd=root, env={**os.environ, 'CASE_ROOT': root.as_posix()}, capture_output=True, timeout=30)
                    self.assertEqual(result.returncode, 0, result.stderr.decode('utf-8', 'replace'))
                    self.assertEqual((root / 'operation-request.json').read_bytes(), original)
                    self.assertEqual((root / 'prepared').exists(), not completed)
                    if not completed:
                        self.assertEqual((root / 'prepared').read_text(), (root / 'operation-request.json').as_posix())
                    for role in ['program', 'data', 'state', 'cache', 'logs']:
                        self.assertEqual((root / ('observed-' + role)).read_text(encoding='utf-8'), fields[role])


class ShellFinish(unittest.TestCase):
    def test_readmes_use_single_encoded_headings_and_working_first_steps(self):
        for relative, heading in [
            ("installers/linux/README.txt.in", "AIRK Service @VERSION@ - Linux x86-64"),
            ("installers/macos/README.txt.in", "AIRK Service @@VERSION@@ - macOS @@ARCH@@"),
        ]:
            with self.subTest(relative=relative):
                readme = (ROOT / relative).read_text(encoding="utf-8")
                self.assertEqual(readme.splitlines()[0], heading)
                self.assertIn("(defaults below)", readme)
                self.assertIn(
                    "When your folder is indexed, go to it and run "
                    "airk workbench --web to open the browser Workbench.",
                    " ".join(readme.split()),
                )
                self.assertIn("airk service uninstall --yes --purge-indexes", readme)
                self.assertIn("upgrade in place", readme)
                self.assertIn("keeps the indexes and settings", readme)
                self.assertIn(
                    "If AIRK does not start after an interrupted upgrade, run the same installer "
                    "again and follow the recovery command it prints.",
                    " ".join(readme.split()),
                )

    def test_real_finish_states_against_private_commands(self):
        finish = (ROOT / "installers/unix-finish.sh.in").read_text(encoding="utf-8")
        shell = installer_shell(self, "installers/linux/install.sh.in")
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            program = root / "program with spaces" / "bin"
            links = root / "command links"
            program.mkdir(parents=True)
            links.mkdir()
            cli = program / "airk"
            cli.write_text("#!/bin/sh\nexit 81\n", encoding="utf-8", newline="\n")
            cli.chmod(0o700)
            os.link(cli, links / "airk")
            # The fixture must never run. The real finish code only looks up the name.
            path_lookup = subprocess.run(
                [shell, "-c", 'cd -- "$1" && pwd -P', "fixture", root.as_posix()],
                capture_output=True, text=True, check=True, timeout=10,
            ).stdout.rstrip("\n")
            program_path = path_lookup + "/program with spaces/bin"
            link_path = path_lookup + "/command links"
            cli_path = program_path + "/airk"
            version = "AIRK Service 1.9.1 is installed.\n"
            workbench = (
                "Next: run airk open to add your first folder in AIRK Management.\n"
                "When your folder is indexed, go to it and run airk workbench --web to open the browser Workbench.\n"
            )
            vscode = "For VS Code, install the AIRK extension from the Marketplace.\n"
            cases = [
                ("fresh link on PATH", link_path + "/airk", link_path, "true",
                 version + f"Command link: {link_path}/airk\n\n" + workbench + vscode),
                ("after removal, already on PATH", "", program_path, "true",
                 version + "airk is already on PATH.\n\n" + workbench + vscode),
                ("no PATH change possible", "", "/bin", "true", version
                 + "\nAdd the folder that holds airk to PATH for this shell:\n"
                 + f"""  export PATH='{program_path}':"$PATH"\n"""
                 + f"\nNext: add your first folder in AIRK Management:\n  '{cli_path}' open\n"
                 + "When your folder is indexed, go to it and open the browser Workbench:\n"
                 + f"  '{cli_path}' workbench --web\n" + vscode),
                ("link outside PATH", link_path + "/airk", "/bin", "true",
                 version + f"Command link: {link_path}/airk\n"
                 + "\nAdd the command link folder to PATH for this shell:\n"
                 + f"""  export PATH='{link_path}':"$PATH"\n"""
                 + f"\nNext: add your first folder in AIRK Management:\n  '{cli_path}' open\n"
                 + "When your folder is indexed, go to it and open the browser Workbench:\n"
                 + f"  '{cli_path}' workbench --web\n" + vscode),
                ("start skipped", "", program_path, "false", version + "airk is already on PATH.\n"
                 + "\nStart AIRK Service with airk service start.\n\n" + workbench + vscode),
            ]
            for label, link, path, start, expected in cases:
                with self.subTest(label=label):
                    result = subprocess.run(
                        [shell, "-s", "--", "1.9.1", cli_path, link, path, start],
                        input=finish + '\nairk_finish "$@"\n', capture_output=True, text=True,
                        check=True, timeout=10,
                    )
                    self.assertEqual(result.stdout, expected)
                    self.assertEqual(result.stderr, "")

    def test_replacement_finish_names_the_exact_open_command(self):
        finish = (ROOT / "installers/unix-finish.sh.in").read_text(encoding="utf-8")
        shell = installer_shell(self, "installers/linux/install.sh.in")
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            program = root / "Pat's AIRK"
            program.mkdir()
            airk = program / "airk"
            airk.write_text("#!/bin/sh\nexit 81\n", encoding="utf-8", newline="\n")
            airk.chmod(0o700)
            fixture_root = subprocess.run(
                [shell, "-c", 'cd -- "$1" && pwd -P', "fixture", root.as_posix()],
                capture_output=True, text=True, check=True, timeout=10,
            ).stdout.rstrip("\n")
            absolute_cli = fixture_root + "/Pat's AIRK/airk"
            quoted = "'" + fixture_root + "/Pat'\\''s AIRK/airk'"
            for kind, (path, target), start in itertools.product(
                ("repair", "upgrade"),
                ((fixture_root + "/Pat's AIRK", "airk"), ("/bin", quoted)),
                ("true", "false"),
            ):
                with self.subTest(kind=kind, target=target, start=start):
                    observed = subprocess.run(
                        [shell, "-s", "--", "1.9.1", absolute_cli, "", path, start, kind],
                        input=finish + '\nairk_finish "$@"\n', capture_output=True, text=True,
                        check=True, timeout=10,
                    )
                    self.assertEqual(
                        observed.stdout,
                        "AIRK Service 1.9.1 is installed.\n"
                        "Your indexes and settings were kept.\n"
                        + (f"First run {target} service start to start AIRK Service.\n" if start == "false" else "")
                        + f"Next: run {target} open to open AIRK Management.\n",
                    )
                    self.assertEqual(observed.stderr, "")

    def test_both_wrappers_leave_replacement_files_and_links_to_native_setup(self):
        finish = (ROOT / "installers/unix-finish.sh.in").read_text(encoding="utf-8")
        for wrapper, cli_suffix in [
            ("installers/linux/install.sh.in", "/bin/airk"),
            ("installers/macos/Install AIRK.command.in", "/AIRK.app/Contents/MacOS/airk"),
        ]:
            source = (ROOT / wrapper).read_text(encoding="utf-8")
            start = source.index("\nelse\nwrite_operation install false false false\n")
            script = (
                "set -eu\n"
                'fail() { printf "%s\\n" "$*" >&2; exit 83; }\n'
                'program="$CASE_ROOT/program"; data=$program; state=$program; cache=$program; logs=$program\n'
                'folder="$CASE_ROOT"; home="$CASE_ROOT/home"; work="$CASE_ROOT"\n'
                'version=1.9.1; image=fixture; start=$CASE_START; login=true; acknowledged=true\n'
                'invoking_path=/bin; interactive=false; placement_required=true; completion_required=true\n'
                'airkctl_relative=AIRK.app/Contents/MacOS/airk\n'
                'choose_cli_alias() { exit 84; }\n'
                'show_completion() { :; }\n'
                'setup_failure() { :; }\n'
                'write_operation() { operation="$CASE_ROOT/operation.json"; printf "%s\\n" "$*" >> "$CASE_ROOT/calls"; }\n'
                'lease_wrapper() { printf "lease %s\\n" "$#" >> "$CASE_ROOT/calls"; }\n'
                'run_setup() {\n'
                '  printf "%s\\n" "$*" >> "$CASE_ROOT/calls"\n'
                '  if [ "$#" = 2 ] && [ "$2" = --plan ]; then\n'
                '    printf \'{"kind":"%s","predecessors":[],"blockers":[],"location_problems":[]}\\n\' "$PLAN_KIND" > "$folder/plan.json"\n'
                '    : > "$folder/plan.txt"\n'
                '  fi\n'
                '}\n'
                + next(line for line in source.splitlines() if line.startswith("field() {"))
                + "\nif false; then :"
                + source[start:].replace("@@UNIX_FINISH@@", finish).replace("@UNIX_FINISH@", finish)
            )
            shell = installer_shell(self, wrapper)
            for kind, start_choice in itertools.product(("repair", "upgrade", "unknown"), ("true", "false")):
                with self.subTest(wrapper=wrapper, kind=kind, start=start_choice), tempfile.TemporaryDirectory() as directory:
                    root = Path(directory)
                    (root / "home/.local/bin").mkdir(parents=True)
                    case_root = subprocess.run(
                        [shell, "-c", 'cd -- "$1" && pwd -P', "fixture", root.as_posix()],
                        capture_output=True, text=True, check=True, timeout=10,
                    ).stdout.rstrip("\n")
                    observed = subprocess.run(
                        [shell, "-s"], input=script, cwd=root,
                        env={**os.environ, "CASE_ROOT": case_root, "CASE_START": start_choice, "PLAN_KIND": kind},
                        capture_output=True, text=True, timeout=20,
                    )
                    calls = (root / "calls").read_text(encoding="utf-8").splitlines()
                    if kind == "unknown":
                        self.assertEqual(observed.returncode, 83, observed.stderr)
                        self.assertEqual(calls, ["install false false false", "fixture --plan"])
                    else:
                        self.assertEqual(observed.returncode, 0, observed.stderr)
                        self.assertEqual(calls, [
                            "install false false false", "fixture --plan", f"{kind} false false {start_choice}",
                            "lease 1", "fixture --prepare", "fixture",
                        ])
                        client = f"'{case_root}/program{cli_suffix}'"
                        first = f"First run {client} service start to start AIRK Service.\n"
                        self.assertTrue(observed.stdout.endswith(
                            "AIRK Service 1.9.1 is installed.\n"
                            "Your indexes and settings were kept.\n"
                            + (first if start_choice == "false" else "")
                            + f"Next: run {client} open to open AIRK Management.\n"
                        ), observed.stdout)
                    self.assertFalse((root / "program").exists())
                    self.assertEqual(list((root / "home/.local/bin").iterdir()), [])

    def test_resumed_replacement_keeps_the_original_start_choice(self):
        finish = (ROOT / "installers/unix-finish.sh.in").read_text(encoding="utf-8")
        for wrapper, requested_by, client in [
            ("installers/linux/install.sh.in", "install-sh", "bin/airk"),
            ("installers/macos/Install AIRK.command.in", "dmg", "AIRK.app/Contents/MacOS/airk"),
        ]:
            source = (ROOT / wrapper).read_text(encoding="utf-8")
            begin = source.index("recovery_field() {")
            projection = source[begin:source.index("\nsupport=" if requested_by == "dmg" else "\nd_program=", begin)]
            begin = source.index('if [ -n "$resume" ]; then\n    operation=$resume')
            rest = source[begin:].replace("@@UNIX_FINISH@@", finish).replace("@UNIX_FINISH@", finish)
            shell = installer_shell(self, wrapper)
            # A finished request is resumed as well: completion is then not required again.
            for kind, start, completion, on_path in itertools.product(
                ("repair", "upgrade"), ("true", "false"), ("true", "false"), (True, False)
            ):
                with self.subTest(wrapper=wrapper, kind=kind, start=start, completion=completion, on_path=on_path), \
                        tempfile.TemporaryDirectory() as directory:
                    root = Path(directory)
                    case_root = subprocess.run(
                        [shell, "-c", 'cd -- "$1" && pwd -P', "fixture", root.as_posix()],
                        capture_output=True, text=True, check=True, timeout=10,
                    ).stdout.rstrip("\n")
                    program = f"{case_root}/Pat's AIRK"
                    image = root / "Pat's AIRK" / client
                    image.parent.mkdir(parents=True)
                    image.write_text("#!/bin/sh\nexit 81\n", encoding="utf-8", newline="\n")
                    image.chmod(0o700)
                    fields = {"kind": kind, "requested-by": requested_by, "inventory-sha256": "5" * 64,
                              "wrapper-lease-held": "true", "start": start, "completion-required": completion,
                              "placement-required": "false", "operation-id": "0e" * 16, "program": program}
                    fields.update({role: f"{case_root}/{role}" for role in ("data", "state", "cache", "logs")})
                    for name, value in fields.items():
                        (root / name).write_text(value, encoding="utf-8", newline="")
                    (root / "operation-request.json").write_bytes(b"opaque original request\n")
                    script = (
                        "set -eu\n"
                        'fail() { printf "%s\\n" "$*" >&2; exit 83; }\n'
                        'work="$CASE_ROOT"; resume="$CASE_ROOT/operation-request.json"; image=native\n'
                        "native() { cat \"$CASE_ROOT/$6\"; }\n"
                        'version=1.9.1; start=true; unattended=true; interactive=false; invoking_path=$CASE_PATH\n'
                        f"inventory_sha256={'5' * 64}; airkctl_relative=AIRK.app/Contents/MacOS/airk\n"
                        + projection
                        + '\nrun_setup() { : > "$work/setup.out"; }\nsetup_failure() { :; }\n'
                        + rest
                    )
                    observed = subprocess.run(
                        [shell, "-s"], input=script, cwd=root, capture_output=True, text=True, timeout=20,
                        env={**os.environ, "CASE_ROOT": case_root,
                             "CASE_PATH": f"{program}/{client.rsplit('/', 1)[0]}" if on_path else "/bin"},
                    )
                    self.assertEqual(observed.returncode, 0, observed.stderr)
                    quoted = program.replace("'", "'\\''")
                    command = "airk" if on_path else f"'{quoted}/{client}'"
                    first = f"First run {command} service start to start AIRK Service.\n"
                    self.assertEqual(
                        observed.stdout,
                        "AIRK Service 1.9.1 is installed.\n"
                        "Your indexes and settings were kept.\n"
                        + (first if start == "false" else "")
                        + f"Next: run {command} open to open AIRK Management.\n",
                    )

    def test_linux_login_failure_preserves_exit_and_reports_installed_service(self):
        wrapper = "installers/linux/install.sh.in"
        source = (ROOT / wrapper).read_text(encoding="utf-8")
        begin = source.index('if [ "$completion_required" = true ]; then\nif ! run_setup "$image"; then')
        end = source.index('\nshow_completion "$folder"', begin)
        shell = installer_shell(self, wrapper)
        for start, installed, diagnostic in (
            ("true", "installed and running", "Error: login_startup_failed: systemd unavailable\n"),
            ("false", "installed", '{"message":"login_startup_failed: systemd unavailable"}\n'),
            ("true", None, "Error: setup_owner_refused: bad file login_startup_failed:\n"),
        ):
            with self.subTest(start=start, diagnostic=diagnostic), tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                (root / "setup.err").write_text(diagnostic, encoding="utf-8", newline="\n")
                script = (
                    'set -eu\nwork=$1\nimage=fixture\ncompletion_required=true\nsetup_kind=install\n'
                    + f"start={start}\n"
                    + next(line for line in source.splitlines() if line.startswith("fail() {"))
                    + '\nrun_setup() { return 1; }\nsetup_failure() { cat "$work/setup.err" >&2; }\n'
                    + source[begin:end]
                )
                observed = subprocess.run(
                    [shell, "-s", "--", root.as_posix()], input=script,
                    capture_output=True, text=True, timeout=10,
                )
                self.assertEqual((observed.returncode, observed.stdout), (1, ""))
                if installed is None:
                    self.assertIn("files are installed, but setup did not complete.", observed.stderr)
                    self.assertNotIn("does not start at login", observed.stderr)
                else:
                    self.assertEqual(
                        observed.stderr,
                        diagnostic + f"AIRK installer: AIRK Service is {installed}. "
                        "AIRK does not start at login. Correct the problem shown above, "
                        "then resume the original setup.\n",
                    )

    def test_macos_login_consent_keeps_the_same_request(self):
        wrapper = "installers/macos/Install AIRK.command.in"
        finish = (ROOT / "installers/unix-finish.sh.in").read_text(encoding="utf-8")
        source = (ROOT / wrapper).read_text(encoding="utf-8")
        self.assertEqual(source.count('recovery_request="$folder/operation-request.json"'), 2)
        self.assertIn(
            'if show_login_consent "$diagnostic" "$recovery_request"; then exit 1; fi',
            source,
        )
        helper = function(source, "show_login_consent")
        shell = installer_shell(self, wrapper)
        diagnostic = (
            "login_startup_failed: Approve AIRK in System Settings Login Items, "
            "then resume the original setup\n"
        )
        request = "/fixture/Dev's recovery/operation-request.json"
        installer = "/Volumes/AIRK 1.9.1"
        script = finish + "\n" + helper + '\ninstaller_dir=$3\nshow_login_consent "$1" "$2"\n'
        begin = source.index('if [ "$completion_required" = true ]; then\nif ! run_setup "$image"; then')
        end = source.index('\nshow_completion "$folder"', begin)
        wrapper_failure = (
            finish + "\n" + helper
            + '\nwork=$1; folder=$1; recovery_request=$2; installer_dir=$3; image=fixture\n'
            + 'completion_required=true; setup_kind=install\n'
            + 'run_setup() { return 1; }\nsetup_failure() { return 89; }\n'
            + source[begin:end]
        )
        with tempfile.TemporaryDirectory() as directory:
            file = Path(directory) / "setup.err"
            file.write_text(diagnostic, encoding="utf-8", newline="\n")
            consent = subprocess.run(
                [shell, "-s", "--", Path(directory).as_posix(), request, installer],
                input=wrapper_failure, capture_output=True, text=True, timeout=10,
            )
            file.write_text("another failure\n", encoding="utf-8", newline="\n")
            unexpected = subprocess.run(
                [shell, "-s", "--", file.as_posix(), request, installer], input=script,
                capture_output=True, text=True, timeout=10,
            )
        self.assertEqual((consent.returncode, consent.stdout), (1, ""))
        self.assertEqual(consent.stderr, (
            "AIRK Service files are installed. Setup needs permission to start AIRK at login.\n\n"
            "Open System Settings, choose General, then Login Items, and allow AIRK.\n"
            "Resume the original setup from the same disk image:\n"
            "  '/Volumes/AIRK 1.9.1/Install AIRK.command' --resume "
            "'/fixture/Dev'\\''s recovery/operation-request.json'\n\n"
            "Keep the recovery request and verified setup image.\n"
        ))
        self.assertEqual((unexpected.returncode, unexpected.stdout, unexpected.stderr), (1, "", ""))


if __name__ == '__main__':
    unittest.main()
