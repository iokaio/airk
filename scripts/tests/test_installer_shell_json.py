# SPDX-License-Identifier: Apache-2.0
"""Exercise actual shell serializer functions without native setup."""
import hashlib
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


def wrapper_source(wrapper):
    text = (ROOT / wrapper).read_text(encoding="utf-8")
    helpers = (ROOT / "installers/unix-finish.sh.in").read_text(encoding="utf-8")
    return text.replace("@@UNIX_FINISH@@", helpers).replace("@UNIX_FINISH@", helpers)


def function(text, name):
    start = text.index(name + '() {')
    return text[start:text.index('\n}', start) + 2]


def installer_shell(case, wrapper):
    shell = BASH if wrapper.startswith('installers/macos/') else SH
    if shell is None:
        case.skipTest(f'the declared installer interpreter for {wrapper} is unavailable')
    return shell


class ShellCanonicalOperation(unittest.TestCase):
    def test_restore_order_and_settings_approval_in_both_wrappers(self):
        for wrapper in ("installers/linux/install.sh.in", "installers/macos/Install AIRK.command.in"):
            source = wrapper_source(wrapper)
            shell = installer_shell(self, wrapper)
            start = source.index("write_operation install false false false preview\nrestore_interrupted_settings\n")
            prefix = source[start:source.index("run_placement_review", start) + len("run_placement_review")]
            prefix = prefix.replace("\nif ! run_placement_review", "\nrun_placement_review")
            restore = function(source, "restore_interrupted_settings")
            for flags, expected in [
                ("false false false", "request\nreview\n"),
                ("true false false", "request\nreview\n"),
                ("false true false", "request\nrestore\nreview\n"),
                ("false false true", "request\nrestore\n"),
                ("false false true fail", "request\nrestore\n"),
            ]:
                with self.subTest(wrapper=wrapper, flags=flags):
                    script = (
                        "set -eu\n"
                        "review_only=$1; interactive=$2; restore_settings_only=$3; operation=/private/operation.json\n"
                        "restore_status=${4:-ok}\nimage=native\n"
                        "native() { [ \"$5\" = --restore-settings-folders ]; echo restore; [ \"$restore_status\" = ok ]; }\n"
                        "write_operation() { echo request; }; run_placement_review() { echo review; }\n"
                        + restore + "\n" + prefix + "\n"
                    )
                    result = subprocess.run([shell, "-s", "--", *flags.split()], input=script,
                                            capture_output=True, text=True, timeout=10)
                    self.assertEqual(result.returncode, int(flags.endswith("fail")), result.stderr)
                    self.assertEqual(result.stdout, expected)
            script = (
                "set -eu\nimage=native; work=$1; review_transition=retain_trim; review_prior=none;\n"
                "installer_dir=/fixture; package_dir=/fixture; confirmed_settings_reset=true; unattended=true; setup_kind=repair;\n"
                "native() { if [ \"$5\" = --recovery-field ]; then echo false; else printf '%s\\n' \"$@\"; fi; };\n"
                "hand_over() { \"$@\"; };\n"
                + function(source, "lease_wrapper") + "\n"
                + function(source, "run_initial_prepare") + "\n"
                'operation=/private/operation.json; lease_wrapper "$operation" initial\n'
                'wait_until=100; review_operation_digest=fixture; run_initial_prepare; cat "$work/setup.out"\n'
            )
            with tempfile.TemporaryDirectory() as directory:
                result = subprocess.run([shell, "-s", "--", Path(directory).as_posix()], input=script,
                                        capture_output=True, text=True, timeout=10)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(result.stdout.splitlines().count("--confirm-damaged-state-reset"), 2)
            self.assertIn("--wrapper-lease-script", result.stdout)
            self.assertIn("--prepare", result.stdout)

    def test_terminal_completion_names_the_earlier_settings_folders(self):
        summary = "Setup kept the earlier folders under these new names:\n  Settings: /example/previous-state\n  Indexes: /example/previous-indexes\n"
        for wrapper in ("installers/linux/install.sh.in", "installers/macos/Install AIRK.command.in"):
            shell = installer_shell(self, wrapper)
            with self.subTest(wrapper=wrapper), tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                (root / "leftovers-summary.txt").write_bytes(summary.encode("utf-8"))
                script = function(wrapper_source(wrapper), "show_completion") + '\nshow_completion "$1" false\n'
                result = subprocess.run([shell, "-s", "--", root.as_posix()], input=script,
                                        capture_output=True, text=True, check=True, timeout=10)
                self.assertEqual(result.stderr, summary)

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
                text = wrapper_source(name)
                serializer = function(text, 'write_operation')
                encoder = function(text, 'json_path')
                assignments = '\n'.join(role + '=$(cat "' + (root / role).as_posix() + '")' for role in locations)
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
                source = wrapper_source(wrapper)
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

            shell = installer_shell(self, wrapper)
            for kind, owner in itertools.product(("install", "repair", "upgrade"), ("none", "other", "this")):
                with self.subTest(wrapper=wrapper, kind=kind, owner=owner), tempfile.TemporaryDirectory() as directory:
                    root = Path(directory)
                    helpers = "".join(
                        function(source, helper) + "\n" for helper in ("setup_owns", "prepare_failed") if helper + "() {" in source
                    )
                    script = (
                        "set -eu\n"
                        'fail() { printf "AIRK installer: %s\\n" "$*" >&2; exit 83; }\n'
                        f"id={operation_id}; setup_kind={kind}; image=native; owner={owner}\n"
                        'operation="$CASE_ROOT/operation-request.json"\n'
                        'native() { [ "$4" = "$operation" ] && [ "$5" = --recovery-field ] '
                        '&& [ "$6" = placement-required ] && [ "$owner" = this ]; }\n'
                        'setup_failure() { printf "Error: service_drain_failed\\n" >&2; }\n'
                        "run_setup() { return 1; }\n" + helpers + resumed + "\n"
                    )
                    result = subprocess.run(
                        [shell, "-s"], input=script, capture_output=True, text=True, timeout=20,
                        env={**os.environ, "CASE_ROOT": root.as_posix()},
                    )
                    self.assertEqual(result.returncode, 83, result.stderr)
                    last = result.stderr.splitlines()[-1]
                    if owner != "this":
                        expected = "original setup could not resume preparation; nothing was placed."
                    elif kind == "install":
                        expected = "setup is not finished. Fix the problem shown above, then run the same installer again."
                    else:
                        expected = ("setup is not finished, and AIRK cannot start again until it is. "
                                    "Fix the problem shown above, then run the command shown above.")
                    self.assertEqual(last, f"AIRK installer: {expected}")

    def test_approved_macos_wrapper_rechecks_program_and_storage_mismatch(self):
        wrapper = "installers/macos/Install AIRK.command.in"
        text = wrapper_source(wrapper)
        start = text.index("if ! run_placement_review; then")
        check = text[start:text.index('\n/usr/bin/tr', start)]
        for code, approved, source, stale in (
            ("in_place_locations_mismatch", "repair", "error.txt", True),
            ("in_place_program_mismatch", "upgrade", "setup.err", True),
            ("in_place_program_mismatch", "", "error.txt", False),
            ("setup_lock_busy", "upgrade", "setup.err", False),
        ):
            with self.subTest(code=code, approved=approved, source=source):
                result = subprocess.run(
                    [installer_shell(self, wrapper), "-s", "--", approved, code, source],
                    input=(
                        'work="$PWD"; folder="$work"\n'
                        'approved_action=$1; code=$2; source=$3\n'
                        'run_placement_review() { printf "%s: native diagnostic\\n" "$code" >"$source"; return 1; }\n'
                        'setup_failure() { /bin/cat "$source" >&2; }\n'
                        'fail() { printf "AIRK installer: %s\\n" "$*" >&2; exit 83; }\n' + check + "\n"
                    ), cwd=self.enterContext(tempfile.TemporaryDirectory()), capture_output=True, text=True, timeout=10,
                )
                self.assertEqual(result.returncode, 83)
                self.assertIn(code + ": native diagnostic", result.stderr)
                expected = ("setup_action_changed: the approved folders no longer match. Review setup again."
                            if stale else "setup could not review this installation.")
                self.assertTrue(result.stderr.endswith("AIRK installer: " + expected + "\n"), result.stderr)

    def test_native_location_scalar_preserves_trailing_lf_empty_and_failure(self):
        for wrapper in ['installers/linux/install.sh.in', 'installers/macos/Install AIRK.command.in']:
            for value in ['', '/original/root\n', '/original/root.\n\n', '/original/root.', '/original/\u00e9-\u65e5\U0001f642']:
                for code in [0, 73]:
                    with self.subTest(wrapper=wrapper, value=value, native_exit=code), tempfile.TemporaryDirectory() as directory:
                        root = Path(directory)
                        (root / 'scalar').write_bytes(value.encode('utf-8'))
                        helper = function(wrapper_source(wrapper), 'recovery_location')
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
                    text=wrapper_source(wrapper)
                    original='/private/original request é/operation-request.json'
                    script='set -eu\nwork="$CASE_ROOT"\nimage="$CASE_ROOT/native.sh"\nunattended='+('true' if silent else 'false')+'\ninvoking_path="/original path:/bin"\nresume=yes\npackage_dir="/verified original"\ninstaller_dir="/verified original"\nfail() { exit 81; }\n'+function(text,'hand_over')+'\n'+function(text,'lease_wrapper')+'\nlease_wrapper "'+original+'"\nexit 91\n'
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
                assembled = root / "installer.sh"
                assembled.write_text(wrapper_source(wrapper), encoding="utf-8", newline="")
                for arguments in [['--no-start'], ['--program-dir', '/foreign'], ['--acknowledge-reset']]:
                    result=subprocess.run([installer_shell(self, wrapper), assembled.as_posix(), '--resume', request.as_posix(), *arguments], capture_output=True, timeout=30)
                    self.assertNotEqual(result.returncode, 0)
                    self.assertIn(b'overrides are forbidden', result.stderr)
                    self.assertEqual(request.read_bytes(), b'opaque original request')

    def test_linux_recovery_field_reports_retirement_without_success_output(self):
        wrapper = "installers/linux/install.sh.in"
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            script = ("set -eu\n"
                      "work=$CASE_ROOT\n"
                      "resume=original-request.json\n"
                      "native() { printf '%s\\n' portable_registration_retired >&2; return 7; }\n"
                      "image=native\n"
                      + function(wrapper_source(wrapper), "recovery_field")
                      + '\nvalue=$(recovery_field kind) || exit "$?"\nprintf "%s" "$value"\n')
            case = root / "case.sh"
            case.write_text(script, encoding="utf-8", newline="")
            result = subprocess.run([installer_shell(self, wrapper), case.as_posix()],
                                    env={**os.environ, "CASE_ROOT": root.as_posix()},
                                    capture_output=True, timeout=30)
            self.assertEqual(result.returncode, 7)
            self.assertEqual(result.stdout, b"")
            self.assertEqual(result.stderr.splitlines(), [b"portable_registration_retired"])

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
                    text=wrapper_source(wrapper)
                    start=text.index('recovery_field() {')
                    end=text.index('\nsupport=',start) if 'macos' in wrapper else text.index('\nd_program=',start)
                    refusal = function(text, 'fail') if 'macos' in wrapper else 'fail() { echo "$*" >&2; exit 1; }'
                    script='set -eu\ninitial_handoff=false\nresult_path=\n'+refusal+'\nwork="$CASE_ROOT"\nresume="$CASE_ROOT/operation-request.json"\nimage="$CASE_ROOT/native.sh"\ninvoking_path=/usr/bin\ninventory_sha256='+'5'*64+'\n'+text[start:end]+'\nexit 91\n'
                    (root / 'case.sh').write_text(script,encoding='utf-8',newline='')
                    result=subprocess.run([installer_shell(self, wrapper),(root / 'case.sh').as_posix()],cwd=root,env={**os.environ,'CASE_ROOT':root.as_posix()},capture_output=True,timeout=30)
                    success = b'Original native removal completed.'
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
                    text = wrapper_source(wrapper)
                    start = text.index('recovery_field() {')
                    end = text.index('\nsupport=', start) if requested_by == 'dmg' else text.index('\nd_program=', start)
                    projection = text[start:end]
                    start = text.index('if [ -n "$resume" ]; then\n    operation=$resume')
                    end = text.index('\nelse\nwrite_operation', start)
                    prepare = text[start:end] + '\nfi\n'
                    script = 'set -eu\ninitial_handoff=false\nfail() { echo "$*" >&2; exit 1; }\nwork="$CASE_ROOT"\nresume="$CASE_ROOT/operation-request.json"\nimage="$CASE_ROOT/native.sh"\ninvoking_path=/usr/bin\nunattended=true\ninventory_sha256=' + '5' * 64 + '\n' + projection + '\nrun_setup() { printf "%s" "$operation" > "$CASE_ROOT/prepared"; }\nsetup_failure() { :; }\n' + prepare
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
    def test_failed_handoff_retires_only_the_work_without_the_request(self):
        finish = (ROOT / "installers/unix-finish.sh.in").read_text(encoding="utf-8")
        shell = installer_shell(self, "installers/linux/install.sh.in")
        script = "\n".join(function(finish, name) for name in ("publish_result", "finish_run")) + """
work=$1
folder=$2
run_state=handed
result_path=''
trap finish_run EXIT
exit 9
"""
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            for owns_request in (True, False):
                with self.subTest(owns_request=owns_request):
                    work = root / f"scratch-{owns_request}"
                    work.mkdir()
                    (work / "airk-setup").write_bytes(b"setup image")
                    folder = (work if owns_request else root) / f"operation-{owns_request}"
                    folder.mkdir()
                    request = folder / "operation-request.json"
                    request.write_bytes(b"original request")
                    result = subprocess.run(
                        [shell, "-c", script, "fixture", work.as_posix(), folder.as_posix()],
                        capture_output=True, text=True, timeout=10,
                    )
                    self.assertEqual(result.returncode, 9, result.stderr)
                    self.assertEqual(request.read_bytes(), b"original request")
                    self.assertEqual(work.exists(), owns_request)

    def test_readmes_use_single_encoded_headings_and_working_first_steps(self):
        for relative, heading in [
            ("installers/linux/README.txt.in", "AIRK Service @VERSION@ - Linux x86-64"),
            ("installers/macos/README.txt.in", "AIRK Service @@VERSION@@ - macOS @@ARCH@@"),
        ]:
            with self.subTest(relative=relative):
                readme = (ROOT / relative).read_text(encoding="utf-8")
                self.assertEqual(readme.splitlines()[0], heading)
                self.assertIn("default paths for a new", readme)
                self.assertIn(
                    "When your folder is indexed, go to it and run "
                    "airk open workbench to open Workbench.",
                    " ".join(readme.split()),
                )
                self.assertIn("GUIDE.txt covers an existing extension", readme)
                for option in ("--review", "--approve", "--result"):
                    self.assertIn(option, readme)
                self.assertNotIn("portable CLI --resume", readme)
                self.assertIn("airk service uninstall --yes --purge-indexes", readme)
                self.assertIn("upgrade in place", readme)
                self.assertIn("keeps the indexes and settings", " ".join(readme.split()))
                self.assertIn(
                    "If AIRK does not start after an interrupted upgrade, run the same installer "
                    "again and follow the recovery command it prints.",
                    " ".join(readme.split()),
                )

    def test_package_readmes_list_current_default_storage(self):
        for platform, expected in (
            ("linux", {
                "Index data": "~/.local/share/airk/trim/<id>/state-3/data/indexes",
                "Service state": "~/.local/state/airk/trim/<id>/state-3/state/service",
                "Cache": "~/.cache/airk/trim/<id>/state-3/cache/service",
                "Logs": "~/.local/state/airk/trim/<id>/state-3/logs/service",
            }),
            ("macos", {
                "Index data": "~/Library/Application Support/AIRK/trim/<id>/state-3/data/indexes",
                "Service state": "~/Library/Application Support/AIRK/trim/<id>/state-3/state/service",
                "Cache": "~/Library/Caches/AIRK/trim/<id>/state-3/cache/service",
                "Logs": "~/Library/Logs/AIRK/trim/<id>/state-3/logs/service",
            }),
        ):
            with self.subTest(platform=platform):
                readme = (ROOT / "installers" / platform / "README.txt.in").read_text(encoding="utf-8")
                for role, expected_path in expected.items():
                    paths = [
                        line.removeprefix("  " + role).strip()
                        for line in readme.splitlines()
                        if line.startswith("  " + role + "  ")
                    ]
                    self.assertEqual(paths, [expected_path], role)

    def test_readmes_match_what_setup_does_to_startup_files(self):
        unchanged = "No shell startup file is edited."
        readmes = {
            platform: " ".join((ROOT / "installers" / platform / "README.txt.in").read_text(encoding="utf-8").split())
            for platform in ("linux", "macos")
        }
        self.assertIn(unchanged, readmes["linux"])
        self.assertNotIn(unchanged, readmes["macos"])
        self.assertIn("The review names the login startup file when Setup will edit it.", readmes["macos"])
        self.assertIn("the lines Setup added to your login startup file", readmes["macos"])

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
                "When your folder is indexed, go to it and run airk open workbench to open Workbench.\n"
            )
            vscode = ("For VS Code, add the AIRK extension. It reuses this installation. "
                      "See GUIDE.txt in this package.\n")
            cases = [
                ("fresh link on PATH", link_path + "/airk", link_path, "true",
                 version + f"Command link: {link_path}/airk\n\n" + workbench + vscode),
                ("after removal, already on PATH", "", program_path, "true",
                 version + "airk is already on PATH.\n\n" + workbench + vscode),
                ("no PATH change possible", "", "/bin", "true", version
                 + "\nAdd the folder that holds airk to PATH for this shell:\n"
                 + f"""  export PATH='{program_path}':"$PATH"\n"""
                 + f"\nNext: add your first folder in AIRK Management:\n  '{cli_path}' open\n"
                 + "When your folder is indexed, go to it and open Workbench:\n"
                 + f"  '{cli_path}' open workbench\n" + vscode),
                ("link outside PATH", link_path + "/airk", "/bin", "true",
                 version + f"Command link: {link_path}/airk\n"
                 + "\nAdd the command link folder to PATH for this shell:\n"
                 + f"""  export PATH='{link_path}':"$PATH"\n"""
                 + f"\nNext: add your first folder in AIRK Management:\n  '{cli_path}' open\n"
                 + "When your folder is indexed, go to it and open Workbench:\n"
                 + f"  '{cli_path}' open workbench\n" + vscode),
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

    @unittest.skipUnless(shutil.which("zsh") and os.name == "posix", "requires bash and zsh")
    def test_macos_next_steps_in_new_shells_and_link_parity(self):
        wrapper = "installers/macos/Install AIRK.command.in"
        text = wrapper_source(wrapper)
        finish = (ROOT / "installers/unix-finish.sh.in").read_text(encoding="utf-8")
        tail = text[text.index("# ---------- airk on PATH:"):]
        script = """
set -euo pipefail
home=$1 program=$2 setup_kind=$3 invoking_path=$4 unattended=$5 folder=$6 review_transition=$7
version=1.10.4 start=true
airkctl_relative=AIRK.app/Contents/MacOS/airk
""" + finish + "\nreport_complete() { :; }\n" + tail
        for kind, unattended, link_kind, stopped in [
            ("install", "false", "missing", False),
            ("install", "true", "missing", False),
            ("upgrade", "true", "owned", True),
            ("upgrade", "false", "owned", False),  # replacement of an earlier release
            ("repair", "true", "absent", True),
            ("repair", "true", "foreign", False),
            ("repair", "false", "path-collision", False),
            ("install", "true", "blocked-parent", False),
        ]:
            with self.subTest(kind=kind, unattended=unattended, link=link_kind), \
                    tempfile.TemporaryDirectory() as directory:
                root = Path(directory).resolve()
                home = root / "Fixture's home"
                program = home / "AIRK program"
                cli = program / "AIRK.app/Contents/MacOS/airk"
                cli.parent.mkdir(parents=True)
                cli.write_text('#!/bin/sh\nprintf "%s\\n" "$*"\n', encoding="utf-8")
                cli.chmod(0o700)
                path = "/usr/bin:/bin"
                link = home / ".local/bin/airk"
                profile = home / ".zshrc"
                profile.write_text("# kept\n", encoding="utf-8")
                setup = root / "setup"
                setup.mkdir()
                if stopped:
                    (setup / "stays-stopped.txt").touch()
                collision = root / "different"
                if link_kind in ("owned", "foreign", "path-collision"):
                    link.parent.mkdir(parents=True)
                if link_kind in ("owned", "path-collision"):
                    link.symlink_to(cli)
                if link_kind in ("foreign", "path-collision"):
                    collision.mkdir()
                    occupied = collision / "airk"
                    occupied.write_text("#!/bin/sh\nexit 81\n", encoding="utf-8")
                    occupied.chmod(0o700)
                    if link_kind == "foreign":
                        link.symlink_to(occupied)
                    path = f"{collision}:{path}"
                if link_kind == "blocked-parent":
                    collision.mkdir()
                    (home / ".local").symlink_to(collision, target_is_directory=True)
                result = subprocess.run(
                    [installer_shell(self, wrapper), "-s", "--", str(home), str(program),
                     kind, path, unattended, str(setup),
                     "predecessor_replacement" if kind == "upgrade" and unattended == "false" else ""],
                    input=script, capture_output=True, text=True, timeout=10,
                )
                self.assertEqual(result.returncode, 0, result.stderr)
                output = result.stdout
                self.assertIn("Keep this window open until you have copied the lines below.", output)
                self.assertIn("GUIDE.txt on the AIRK disk image.", output)
                self.assertIn("For VS Code, add the AIRK extension.", output)
                self.assertEqual(profile.read_text(encoding="utf-8"), "# kept\n")
                name_taken = link_kind in ("foreign", "path-collision")
                if name_taken:
                    self.assertIn("Another command uses the name airk.", output)
                    self.assertNotIn("  export ", output)
                if link_kind in ("missing", "owned", "path-collision", "absent"):
                    self.assertEqual(link.readlink(), cli)
                    expected = link
                    if kind == "install":
                        self.assertEqual(
                            (program / "airkctl-link-owner.txt").read_text(encoding="utf-8"),
                            f"airk-airkctl-link/1\n{link}\n{cli}\n",
                        )
                else:
                    expected = cli
                    if link_kind == "foreign":
                        self.assertEqual(link.readlink(), collision / "airk")
                    else:
                        self.assertFalse(link.exists())
                quoted = "'" + str(expected).replace("'", "'\\''") + "'"
                actions = ["service status", "service start", "open", "open workbench"]
                commands = [line[2:] for line in output.splitlines() if line.startswith("  '")]
                self.assertEqual(commands, [f"{quoted} {action}" for action in actions])
                env = {**os.environ, "HOME": str(home), "PATH": path}
                for shell in (["/bin/bash", "--noprofile", "--norc"], [shutil.which("zsh"), "-f"]):
                    observed = subprocess.run(
                        [*shell, "-c", "\n".join(commands)], env=env,
                        capture_output=True, text=True, check=True, timeout=10,
                    )
                    self.assertEqual(observed.stdout.splitlines(), actions)
                    if not name_taken:
                        [export] = [line.strip() for line in output.splitlines()
                                    if line.startswith("  export PATH=")]
                        lookup = subprocess.run(
                            [*shell, "-c", export + "\ncommand -v airk"], env=env,
                            capture_output=True, text=True, check=True, timeout=10,
                        )
                        self.assertEqual(lookup.stdout.strip(), str(expected))

    def test_macos_ready_profile_suppresses_the_single_window_export(self):
        wrapper = "installers/macos/Install AIRK.command.in"
        source = wrapper_source(wrapper)
        helpers = (ROOT / "installers/unix-finish.sh.in").read_text(encoding="utf-8")
        self.assertIn("--no-terminal-path) skip_terminal_path=true", source)
        script = helpers + '''
terminal_path_ready=true
airk_macos_next_steps "/fixture/program/airk" "" "" "/fixture/link"
'''
        result = subprocess.run(
            [installer_shell(self, wrapper), "-s"], input=script,
            capture_output=True, text=True, check=True, timeout=10,
        )
        self.assertIn("In a new Terminal window you can also type just airk.", result.stdout)
        self.assertNotIn("export PATH=", result.stdout)
        self.assertIn("  '/fixture/program/airk' service status", result.stdout)

    def test_macos_guidance_follows_the_observed_login_shell(self):
        wrapper = "installers/macos/Install AIRK.command.in"
        source = wrapper_source(wrapper)
        reuse = source[source.index("airk_macos_reuse_next_steps() ("):]
        reuse = reuse[:reuse.index("\n)\n") + 3]
        finish = (ROOT / "installers/unix-finish.sh.in").read_text(encoding="utf-8")
        new_window = "In a new Terminal window you can also type just airk."
        taken = "Another command uses the name airk. Keep using the full path above."
        knows = "New Terminal windows know the airk command. If Terminal is open, open a new window."
        already = "New Terminal windows already know the airk command."
        foreign = "Another command uses the name airk. Use the full path in Try AIRK in Terminal."
        # The app starts the wrapper with the system PATH, so airk is never on it.
        for run, notice, expected in (
            ("reuse", already, new_window),
            ("reuse", foreign, taken),
            ("reuse", "", None),
            ("complete", knows, new_window),
            ("complete", foreign, taken),
            ("complete", "Setup left your shell settings unchanged.", None),
        ):
            with self.subTest(run=run, notice=notice), tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                (root / "plan-action.txt").write_bytes(b"reuse\n")
                (root / "plan-location-program.txt").write_bytes(b"/Example/AIRK\n")
                (root / "plan.txt").write_bytes(f"AIRK is installed.\r\n{notice}\r\n".encode())
                image = root / "native.sh"
                image.write_text(f"#!/bin/sh\nprintf '%s\\n' '{notice}'\n", encoding="utf-8", newline="\n")
                image.chmod(0o700)
                action = (
                    "airk_macos_reuse_next_steps\n" if run == "reuse" else
                    'report_complete\nairk_macos_next_steps /Example/AIRK/$airkctl_relative "" "" "$folder/link"\n'
                )
                result = subprocess.run(
                    [installer_shell(self, wrapper), "-s", "--", root.as_posix()],
                    input=(
                        "set -euo pipefail\nfolder=$1; work=$1; home=$1; image=$1/native.sh\n"
                        "recovery_request=request; invoking_path=/usr/bin:/bin\n"
                        "airkctl_relative=AIRK.app/Contents/MacOS/airk\n" + finish + "\n" + reuse + action
                    ), capture_output=True, text=True, timeout=10,
                )
                self.assertEqual((result.returncode, result.stderr), (0, ""))
                for sentence in (new_window, taken):
                    self.assertEqual(result.stdout.count(sentence), int(sentence == expected), result.stdout)
                self.assertEqual(result.stdout.count("  export PATH="), int(expected is None), result.stdout)

    def test_macos_review_observation_stays_out_of_messages(self):
        wrapper = "installers/macos/Install AIRK.command.in"
        source = wrapper_source(wrapper)
        [visible] = [line for line in source.splitlines() if line.startswith("visible_setup_errors() {")]
        marker = "__AIRK_MAC_TERMINAL_REVIEW__=" + "a" * 64
        for call in ("setup_failure", 'show_completion "$folder" true'):
            with self.subTest(call=call), tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                (root / "setup.out").touch()
                (root / "setup.err").write_bytes(f"Keep this line.\n{marker}\nKeep this too.\n".encode())
                result = subprocess.run(
                    [installer_shell(self, wrapper), "-s", "--", root.as_posix()],
                    input="\n".join((
                        "set -euo pipefail; work=$1; folder=$1", visible, function(source, "setup_failure"),
                        source[source.index("show_completion() {"):source.index("\n}", source.index("show_completion() {")) + 2],
                        call, "",
                    )), capture_output=True, text=True, timeout=10,
                )
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(result.stderr, "Keep this line.\nKeep this too.\n")

    def test_macos_profile_lines_work_in_real_shells(self):
        rust = (ROOT / "crates/airk-service/src/setup_role/mac_terminal.rs").read_text(encoding="utf-8")

        def constant(name):
            start = rust.index(f'const {name}: &[u8] = b"') + len(f'const {name}: &[u8] = b"')
            return rust[start:rust.index('";', start)].replace('\\"', '"')

        marker, path_line, last = (constant(name) for name in ("MARKER", "PATH_LINE", "LAST_LINE"))
        shells = [[installer_shell(self, "installers/macos/Install AIRK.command.in"), "--noprofile", "--norc"]]
        # Git's bash for Windows drops a carriage return that a Mac shell keeps.
        # The dash beside it keeps the byte, as zsh and bash do on a Mac.
        if dash := shutil.which("dash") or shutil.which("dash", path=str(Path(shells[0][0]).parents[1] / "usr/bin")):
            shells.append([dash])
        if os.name == "posix" and shutil.which("zsh"):
            shells.append([shutil.which("zsh"), "-f"])
        for shell, ending, final_newline in itertools.product(shells, ("\n", "\r\n"), (True, False)):
            with self.subTest(shell=shell[0], ending=ending, final_newline=final_newline), \
                    tempfile.TemporaryDirectory() as directory:
                home = Path(directory)
                command = home / ".local/bin/airk"
                command.parent.mkdir(parents=True)
                command.write_text("#!/bin/sh\nprintf fixture\n", encoding="utf-8", newline="\n")
                command.chmod(0o700)
                # The value of the last setting shows a separator that changes it.
                settings = f"# My settings{ending}export KEPT=value"
                origin = " existing)" if final_newline else " existing without newline)"
                block = ending.join((marker + origin, path_line, last, ""))
                (home / ".profile").write_bytes(
                    (settings + (" # end" + ending if final_newline else "\n") + block).encode()
                )
                result = subprocess.run(
                    [*shell, "-c", '\n'.join((
                        'HOME=$(cd "$1" && pwd -P); PATH=/usr/bin:/bin; export HOME PATH',
                        '. "$HOME/.profile"; . "$HOME/.profile"',
                        'printf "%s|%s|" "$KEPT" "${PATH#"$HOME"}"; airk',
                    )), "fixture", home.as_posix()],
                    env={key: value for key, value in os.environ.items() if key not in ("BASH_ENV", "ENV", "ZDOTDIR")},
                    capture_output=True, timeout=10,
                )
                self.assertEqual((result.returncode, result.stderr), (0, b""))
                self.assertEqual(result.stdout, b"value|/.local/bin:/usr/bin:/bin|fixture")

    @unittest.skipUnless(os.name == "posix", "requires Unix links")
    def test_macos_short_name_review_cases(self):
        wrapper = "installers/macos/Install AIRK.command.in"
        source = wrapper_source(wrapper)
        tail = source[source.index("# ---------- airk on PATH:"):]
        finish = (ROOT / "installers/unix-finish.sh.in").read_text(encoding="utf-8")
        script = """
set -euo pipefail
home=$1 program=$2 invoking_path=$3
version=1.10.4 start=true setup_kind=upgrade
airkctl_relative=AIRK.app/Contents/MacOS/airk
""" + finish + "\nreport_complete() { :; }\n" + tail
        for case in ("working", "program-on-path", "linked-local", "linked-bin", "stale-link", "foreign"):
            with self.subTest(case=case), tempfile.TemporaryDirectory() as directory:
                root = Path(directory).resolve()
                home = root / "home"
                program = home / "AIRK"
                cli = program / "AIRK.app/Contents/MacOS/airk"
                cli.parent.mkdir(parents=True)
                cli.write_text("#!/bin/sh\nexit 0\n", encoding="utf-8")
                cli.chmod(0o700)
                local = home / ".local"
                alternate = root / "settings"
                if case == "linked-local":
                    (alternate / "bin").mkdir(parents=True)
                    local.symlink_to(alternate, target_is_directory=True)
                elif case == "linked-bin":
                    local.mkdir()
                    alternate.mkdir()
                    (local / "bin").symlink_to(alternate, target_is_directory=True)
                else:
                    (local / "bin").mkdir(parents=True)
                link = local / "bin/airk"
                path = "/usr/bin:/bin"
                if case == "stale-link":
                    link.symlink_to(root / "missing/AIRK.app/Contents/MacOS/airk")
                elif case == "foreign":
                    link.write_text("#!/bin/sh\nexit 81\n", encoding="utf-8")
                    link.chmod(0o700)
                    path = f"{link.parent}:{path}"
                else:
                    link.symlink_to(cli)
                    if case == "working":
                        path = f"{link.parent}:{path}"
                    elif case == "program-on-path":
                        path = f"{cli.parent}:{path}"

                result = subprocess.run(
                    [installer_shell(self, wrapper), "-s", "--", str(home), str(program), path],
                    input=script, capture_output=True, text=True, check=True, timeout=10,
                )
                output = result.stdout
                if case in ("working", "program-on-path"):
                    self.assertNotIn("  export PATH=", output, case)
                    self.assertIn("You can also type just airk. If a new window can't find it, see GUIDE.txt.", output)
                elif case in ("linked-local", "linked-bin"):
                    self.assertNotIn("Another command uses the name airk.", output, case)
                    self.assertIn(f"  '{link}' service status", output)
                    self.assertTrue((local if case == "linked-local" else local / "bin").is_symlink())
                elif case == "stale-link":
                    self.assertNotIn("Another command uses the name airk.", output, case)
                    self.assertIn(f"The link at {link} does not work.", output)
                    self.assertIn(f"  '{cli}' service status", output)
                    self.assertTrue(link.is_symlink())
                else:
                    self.assertNotIn("to use a shorter command", output, case)
                    self.assertIn("Another command uses the name airk.", output)
                    self.assertNotIn("  export PATH=", output)
                    self.assertEqual(link.read_text(encoding="utf-8"), "#!/bin/sh\nexit 81\n")

    def test_only_a_macos_reuse_review_with_a_result_prints_next_steps(self):
        wrapper = "installers/macos/Install AIRK.command.in"
        text = wrapper_source(wrapper)
        start = text.find("airk_macos_reuse_next_steps() (")
        reuse = text[start:text.index("\n)\n", start) + 3] if start >= 0 else ""
        finish = (ROOT / "installers/unix-finish.sh.in").read_text(encoding="utf-8")
        for action, with_result, has_commands in [
            ("reuse", True, True), ("reuse", False, False), ("install", True, False),
        ]:
            with self.subTest(action=action, with_result=with_result), tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                for name, value in (("operation-id", "fixture"), ("action", action),
                                    ("location-program", "/Example/AIRK")):
                    (root / f"plan-{name}.txt").write_bytes((value + "\n").encode())
                setup = """
set -eu
folder=$1
result_path=$2
id=fixture
review_only=true
home=$folder
invoking_path=/usr/bin:/bin
airkctl_relative=AIRK.app/Contents/MacOS/airk
"""
                observed = subprocess.run(
                    [installer_shell(self, wrapper), "-s", "--", root.as_posix(),
                     (root / "result.json").as_posix() if with_result else ""],
                    input=setup + finish + "\n" + reuse + "\nread_placement_review\n",
                    capture_output=True, text=True, timeout=10,
                )
                self.assertEqual(observed.returncode, 0, observed.stderr)
                self.assertTrue(observed.stdout.startswith("Review finished. Nothing was changed.\n"))
                if has_commands:
                    self.assertIn("\nTry AIRK in Terminal\n", observed.stdout)
                    self.assertIn("  '/Example/AIRK/AIRK.app/Contents/MacOS/airk' open\n", observed.stdout)
                else:
                    self.assertEqual(observed.stdout, "Review finished. Nothing was changed.\n")

    def test_a_service_that_the_user_stopped_is_not_shown_as_started(self):
        finish = (ROOT / "installers/unix-finish.sh.in").read_text(encoding="utf-8")
        native = (
            '#!/bin/sh\nset -eu\n'
            '[ "$1" = __airk_role ] && [ "$2" = setup ] && [ "$3" = --operation ]\n'
            'if [ "$KEPT_STOP" = yes ]; then\n'
            '    printf "%s\\n" "AIRK Service stays stopped, as you chose." > "${4%/*}/stays-stopped.txt"\n'
            '    printf "%s\\n" "AIRK Service stays stopped, as you chose." >&2\n'
            'fi\n'
        )
        for wrapper in ("installers/linux/install.sh.in", "installers/macos/Install AIRK.command.in"):
            for kept in ("yes", "no"):
                with self.subTest(wrapper=wrapper, kept=kept), tempfile.TemporaryDirectory() as directory:
                    root = Path(directory)
                    image = root / "setup.sh"
                    image.write_text(native, encoding="utf-8", newline="\n")
                    image.chmod(0o700)
                    script = (
                        'set -eu\nfolder=$1\nKEPT_STOP=$2\nexport KEPT_STOP\n'
                        'work="$folder/first"\nmkdir "$work"\n'
                        'operation="$folder/operation.json"\n: > "$operation"\nsetup_kind=upgrade\n'
                        + function(wrapper_source(wrapper), "run_setup") + "\n" + finish
                        + '\nrun_setup "$folder/setup.sh"\n'
                        'airk_finish 1.9.1 /nowhere/airk "" /bin true upgrade retain_trim\n'
                        'work="$folder/resumed"\nmkdir "$work"\n'
                        'airk_finish 1.9.1 /nowhere/airk "" /bin true upgrade retain_trim\n'
                    )
                    result = subprocess.run(
                        [installer_shell(self, wrapper), "-s", "--", root.as_posix(), kept],
                        input=script, capture_output=True, text=True, check=True, timeout=10,
                    )
                    expected = 2 if kept == "yes" else 0
                    self.assertEqual(result.stdout.count("First run '/nowhere/airk' service start"), expected)

    def test_shared_quoting_finds_sed_on_a_bin_only_path(self):
        finish = (ROOT / "installers/unix-finish.sh.in").read_text(encoding="utf-8")
        shell = installer_shell(self, "installers/linux/install.sh.in")
        with tempfile.TemporaryDirectory() as directory:
            bin_dir = Path(directory) / "bin"
            bin_dir.mkdir()
            sed = bin_dir / "sed"
            sed.write_text(
                "#!/bin/sh\n"
                "IFS= read -r input || :\n"
                "[ \"$input\" = \"/fixture path.\" ] || exit 82\n"
                "printf '%s.' '/bin sed was used'\n",
                encoding="utf-8", newline="\n",
            )
            sed.chmod(0o700)
            result = subprocess.run(
                [shell, "-s", "--", bin_dir.as_posix()],
                input=(finish + '\nPATH=$(cd "$1" && pwd -P)\nairk_shell_quote "/fixture path"\n').encode(),
                capture_output=True, timeout=10, check=True,
            )
            self.assertEqual(result.stdout, b"'/bin sed was used'")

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
            image_stub = root / "airksvc-stub"
            image_stub.write_text(
                "#!/bin/sh\n"
                '[ "$1" = __airk_role ] && [ "$2" = setup ] && [ "$3" = --operation ] && [ "$5" = --recovery-field ] && [ "$6" = keeps-indexes ] || exit 84\n'
                'if [ "${KEEPS_RC:-0}" != "0" ]; then exit "$KEEPS_RC"; fi\n'
                'printf "%s\\n" "${KEEPS_OUTCOME:-true}"\n',
                encoding="utf-8", newline="\n",
            )
            image_stub.chmod(0o700)
            op_stub = root / "operation.json"
            op_stub.write_text("{}", encoding="utf-8", newline="\n")
            stub_image_path = fixture_root + "/airksvc-stub"
            stub_op_path = fixture_root + "/operation.json"
            for kind, (path, target), start in itertools.product(
                ("repair", "upgrade"),
                ((fixture_root + "/Pat's AIRK", "airk"), ("/bin", quoted)),
                ("true", "false"),
            ):
                with self.subTest(kind=kind, target=target, start=start):
                    observed = subprocess.run(
                        [shell, "-s", "--", "1.9.1", absolute_cli, "", path, start, kind, "retain_trim"],
                        input=(
                            f'image={stub_image_path!r}\noperation={stub_op_path!r}\n'
                            + finish + '\nairk_finish "$@"\n'
                        ),
                        capture_output=True, text=True,
                        check=True, timeout=10,
                    )
                    self.assertEqual(
                        observed.stdout,
                        "AIRK Service 1.9.1 is installed.\n"
                        "Your indexes and saved service settings were kept.\n"
                        + (f"First run {target} service start to start AIRK Service.\n" if start == "false" else "")
                        + f"Next: run {target} open to open AIRK Management.\n",
                    )
                    self.assertEqual(observed.stderr, "")

            # Verify keeps-indexes outcomes on both Linux and macOS wrappers: reindex, reindex_refused, and unreadable fallback.
            for wrapper in ("installers/linux/install.sh.in", "installers/macos/Install AIRK.command.in"):
                wshell = installer_shell(self, wrapper)
                for label, outcome, rc, expected_lines in (
                    (
                        "true",
                        "true",
                        "0",
                        "Your indexes and saved service settings were kept.\n",
                    ),
                    (
                        "reindex",
                        "reindex",
                        "0",
                        "Your saved service settings and any healthy indexes were kept.\n"
                        "AIRK queued these indexes for rebuilding. Check their status in AIRK Management.\n"
                        "If the rebuild fails, open the Storage page for the folder in AIRK Management and choose Review removal, then Remove folder. Use Add folder with a new name and check its exclusions and other settings.\n",
                    ),
                    (
                        "reindex_refused",
                        "reindex_refused",
                        "0",
                        "Your saved service settings and any healthy indexes were kept.\n"
                        "AIRK could not queue a rebuild for every index. Try Rebuild index in AIRK Management.\n"
                        "If the rebuild fails, open the Storage page for the folder in AIRK Management and choose Review removal, then Remove folder. Use Add folder with a new name and check its exclusions and other settings.\n",
                    ),
                    (
                        "unreadable_error",
                        "",
                        "1",
                        "Your saved service settings were kept. Open AIRK Management to see your indexes.\n",
                    ),
                    (
                        "unset_image",
                        "",
                        "unset",
                        "Your saved service settings were kept. Open AIRK Management to see your indexes.\n",
                    ),
                ):
                    with self.subTest(wrapper=wrapper, label=label):
                        preamble = (
                            ""
                            if rc == "unset"
                            else f'image={stub_image_path!r}\noperation={stub_op_path!r}\n'
                        )
                        env = {**os.environ, "KEEPS_OUTCOME": outcome, "KEEPS_RC": "0" if rc == "unset" else rc}
                        observed = subprocess.run(
                            [wshell, "-s", "--", "1.9.1", absolute_cli, "", fixture_root + "/Pat's AIRK", "true", "repair", "retain_trim"],
                            input=preamble + finish + '\nairk_finish "$@"\n',
                            capture_output=True, text=True, check=True, timeout=10, env=env,
                        )
                        self.assertEqual(
                            observed.stdout,
                            "AIRK Service 1.9.1 is installed.\n"
                            + expected_lines
                            + "Next: run airk open to open AIRK Management.\n",
                        )
                        if label != "true":
                            self.assertNotIn("Your indexes and saved service settings were kept.", observed.stdout)
                        self.assertEqual(observed.stderr, "")

    def test_native_scalar_limit_is_utf8_bytes_with_a_single_framing_lf(self):
        wrapper = "installers/macos/Install AIRK.command.in"
        shell = installer_shell(self, wrapper)
        reader = function(wrapper_source(wrapper), "read_plan_field")
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            scalar = root / "plan-kind.txt"
            script = (
                'folder=$1\nfail() { printf "%s\\n" "$*" >&2; exit 83; }\n'
                + reader + '\nread_plan_field kind\nprintf "%s" "$plan_value"\n'
            )
            value = "\u65e5" * 5461
            for contents, exit_code in ((value + "\n", 0), (value + "\n\n", 83)):
                scalar.write_bytes(contents.encode("utf-8"))
                result = subprocess.run(
                    [shell, "-s", "--", root.as_posix()], input=script.encode(),
                    capture_output=True, timeout=10, env={**os.environ, "LC_ALL": "C.UTF-8"},
                )
                self.assertEqual(result.returncode, exit_code, result.stderr)
                if exit_code:
                    self.assertIn(b"native projection is too large", result.stderr)
                else:
                    self.assertEqual(result.stdout, value.encode("utf-8"))

    def test_unix_placement_arguments_refuse_an_incomplete_or_unexpected_handoff(self):
        for wrapper in ("installers/linux/install.sh.in", "installers/macos/Install AIRK.command.in"):
            shell = installer_shell(self, wrapper)
            source = (ROOT / wrapper).read_bytes()
            handoff = ["--resume", "/missing", "--initial-lease-handoff",
                       "--review-operation-sha256", "5a" * 32,
                       "--review-prior-record-sha256", "none", "--wait-until", "9000"]
            cases = [
                (["--review-transition", "fresh"], b"require the native initial lease handoff"),
                (["--wait-until", "9000"], b"require the native initial lease handoff"),
                (handoff[:-2] + ["--review-transition", "fresh"], b"incomplete native initial placement handoff"),
                (handoff + ["--review-transition", "fresh"], b"incomplete native reviewed placement bases"),
                (handoff + ["--review-transition", "predecessor_replacement"],
                 b"incomplete native reviewed placement bases"),
                (handoff + ["--review-transition", "retain_trim", "--review-data-base", "/different"],
                 b"retained placement cannot select new bases"),
            ]
            for args, message in cases:
                with self.subTest(wrapper=wrapper, args=args):
                    result = subprocess.run(
                        [shell, "-s", "--", *args], input=source, capture_output=True, timeout=10,
                    )
                    self.assertNotEqual(result.returncode, 0)
                    self.assertIn(message, result.stderr)

    def test_both_wrappers_leave_replacement_files_and_links_to_native_setup(self):
        for wrapper in ("installers/linux/install.sh.in", "installers/macos/Install AIRK.command.in"):
            source = wrapper_source(wrapper)
            shell = installer_shell(self, wrapper)
            begin = source.index("write_operation install false false false preview")
            end = source.index("\nfi\n\n# ---------- Place", begin)
            branch = source[begin:end]
            for kind in ("repair", "upgrade", "unknown"):
                with self.subTest(wrapper=wrapper, kind=kind), tempfile.TemporaryDirectory() as directory:
                    root = Path(directory)
                    (root / "plan.txt").touch()
                    (root / "plan-kind.txt").write_bytes((kind + "\n").encode())
                    links = root / "home/.local/bin"
                    links.mkdir(parents=True)
                    (links / "airk").write_bytes(b"existing link canary")
                    script = (
                        'set -eu\nfolder=$1; program="$folder/program"; home="$folder/home"\n'
                        'data=$program; state=$program; cache=$program; logs=$program\n'
                        'work=$folder; review_only=false; : >"$work/setup.err"\n'
                        'start=true; version=1.9.201; interactive=false; needs_acknowledgement=false\n'
                        'restore_interrupted_settings() { :; }\n'
                        'run_placement_review() { :; }\n'
                        'read_placement_review() { read_plan_field kind; setup_kind=$plan_value; }\n'
                        'fail() { printf "%s\\n" "$*" >&2; exit 83; }\n'
                        'choose_cli_alias() { exit 84; }\n'
                        'write_operation() { operation="$folder/operation.json"; printf "%s\\n" "$*" >> "$folder/calls"; }\n'
                        'lease_wrapper() { printf "native handoff %s\\n" "$2" >> "$folder/calls"; exit 0; }\n'
                        + function(source, "read_plan_field") + "\n"
                        + branch
                    )
                    observed = subprocess.run(
                        [shell, "-s", "--", root.as_posix()], input=script.encode(),
                        capture_output=True, timeout=10,
                    )
                    calls = (root / "calls").read_text(encoding="utf-8").splitlines()
                    if kind == "unknown":
                        self.assertEqual(observed.returncode, 83, observed.stderr)
                        self.assertEqual(calls, ["install false false false preview"])
                    else:
                        self.assertEqual(observed.returncode, 0, observed.stderr)
                        self.assertEqual(calls, ["install false false false preview",
                                                 f"{kind} false false true accepted", "native handoff initial"])
                    self.assertFalse((root / "program").exists())
                    self.assertEqual(list(links.iterdir()), [links / "airk"])
                    self.assertEqual((links / "airk").read_bytes(), b"existing link canary")

    def test_trim_plan_scalar_projected_locations_and_exact_resume(self):
        for wrapper, requester, script_name in [
            ("installers/linux/install.sh.in", "install-sh", "install.sh"),
            ("installers/macos/Install AIRK.command.in", "dmg", "Install AIRK.command"),
        ]:
            with self.subTest(wrapper=wrapper), tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                (root / "payload").mkdir()
                (root / "payload/payload-inventory.json").write_bytes(b"{}")
                prefix = '/fixture/Pat\'s "AIRK" \\日本語'
                install_id = "2b" * 16
                bases = {role: f"{prefix}/{role}\n" for role in ("data", "state", "cache", "logs")}
                suffixes = {"data": "data/indexes", "state": "state/service",
                            "cache": "cache/service", "logs": "logs/service"}
                locations = {"program": "/existing/custom AIRK"}
                locations.update({role: f"{bases[role]}/trim/{install_id}/{suffix}"
                                  for role, suffix in suffixes.items()})
                fields = {
                    "kind": "upgrade", "action": "replace", "transition": "predecessor_replacement",
                    "install-id": install_id, "prior-record-sha256": "3c" * 32,
                    "has-location-problems": "false", "has-blockers": "false",
                    "needs-predecessor-acknowledgement": "false",
                }
                fields.update({f"location-{role}": value for role, value in locations.items()})
                fields.update({f"base-{role}": value for role, value in bases.items()})
                for name, value in fields.items():
                    (root / f"scalar-{name}").write_bytes((value + "\n").encode("utf-8"))
                stub = root / "native.sh"
                stub.write_text(
                    '#!/bin/sh\n[ "$1" = __airk_role ] && [ "$2" = setup ] || exit 81\n'
                    'case "$5" in\n'
                    '  --plan)\n'
                    '    [ "$6" = --managed-placement-review ] && [ "$#" = 6 ] || exit 82\n'
                    '    folder=$(dirname "$4")\n'
                    '    cp "$4" "$CASE_ROOT/probe.json"\n'
                    '    id=$(basename "$folder")\n'
                    '    for scalar in "$CASE_ROOT"/scalar-*; do cp "$scalar" "$folder/plan-${scalar##*/scalar-}.txt"; done\n'
                    '    : > "$folder/plan.txt"\n'
                    '    printf "intentionally invalid disclosure" > "$folder/plan.json" ;;\n'
                    '  --recovery-field) [ "$6" = wrapper-lease-held ] || exit 83; printf false ;;\n'
                    '  --wrapper-lease-script|--prepare) printf "%s\\000" "$@" > "$CASE_ROOT/argv-$5" ;;\n'
                    '  *) exit 84 ;;\n'
                    'esac\n',
                    encoding="utf-8", newline="",
                )
                stub.chmod(0o700)
                source = wrapper_source(wrapper)
                shell = installer_shell(self, wrapper)
                helpers = "\n".join(function(source, name) for name in (
                    "json_path", "write_operation", "read_plan_field", "hand_over",
                    "keep_installation", "settle_action", "read_placement_review",
                    "run_placement_review", "lease_wrapper", "run_initial_prepare",
                ))
                script = (
                    'set -eu\numask 077\nexport LC_ALL=C\n'
                    'fail() { printf "%s\\n" "$*" >&2; exit 83; }\n'
                    'work="$CASE_ROOT"; image="$work/native.sh"; package_dir="/fixture"; installer_dir="/fixture"\n'
                    'inventory_sha256=' + '5' * 64 + '\n'
                    'sequence=0; program=/probe; data=/probe; state=/probe; cache=/probe; logs=/probe\n'
                    'program_explicit=false; review_data_base=; review_state_base=; review_cache_base=; review_logs_base=\n'
                    'unattended=true; invoking_path="/foreign path:/bin"\n'
                    'review_only=false; approved_action=replace; resume=; interactive=false\n'
                    + helpers + '\n'
                    'write_operation install false false false preview\n'
                    'run_placement_review\n'
                    'printf "%s\\n" "$id" > "$folder/plan-operation-id.txt"\n'
                    'read_placement_review\n'
                    'write_operation "$setup_kind" false false true accepted\n'
                    'lease_wrapper "$operation" initial\n'
                    'exit 85\n'
                )
                observed = subprocess.run(
                    [shell, "-s"], input=script.encode("utf-8"), cwd=root,
                    env={**os.environ, "CASE_ROOT": root.as_posix()}, capture_output=True, timeout=30,
                )
                self.assertEqual(observed.returncode, 0, observed.stderr.decode("utf-8", "replace"))
                raw = (root / "operation-1/operation.json").read_bytes()
                accepted = json.loads(raw)
                probe = json.loads((root / "probe.json").read_bytes())
                self.assertEqual(accepted["operation_id"], probe["operation_id"])
                self.assertEqual(accepted["created_unix_ms"], probe["created_unix_ms"])
                self.assertEqual(accepted["requested_by"], requester)
                self.assertEqual(accepted["locations"], locations)
                self.assertEqual(accepted["kind"], "upgrade")
                self.assertEqual((root / "operation-1/operation-request.json").read_bytes(), raw)
                self.assertEqual(raw, (json.dumps(accepted, ensure_ascii=False, separators=(",", ":")) + "\n").encode())
                argv = (root / "argv---wrapper-lease-script").read_bytes().decode().split("\0")[:-1]
                self.assertEqual(argv, [
                    "__airk_role", "setup", "--operation", f"{root.as_posix()}/operation-1/operation.json",
                    "--wrapper-lease-script", f"/fixture/{script_name}",
                    "--review-transition", "predecessor_replacement", "--review-prior-record-sha256", "3c" * 32,
                    *[token for role, base in bases.items() for token in (f"--review-{role}-base", base)],
                    "--wrapper-silent",
                ])
                for scalar in (root / "operation-1").glob("plan-*.txt"):
                    scalar.write_bytes(b"invalidated projection")
                operation = (root / "operation-1/operation-request.json").as_posix()
                digest = hashlib.sha256(raw).hexdigest()
                observed = subprocess.run(
                    [shell, "-s"], cwd=root, capture_output=True, timeout=30,
                    input=(
                        'set -eu\nimage="$CASE_ROOT/native.sh"; work="$CASE_ROOT"; operation=$ORIGINAL\n'
                        + function(source, "run_initial_prepare") + "\nrun_initial_prepare\n"
                    ).encode(),
                    env={**os.environ, "CASE_ROOT": root.as_posix(), "ORIGINAL": operation,
                         "wait_until": "9000", "review_operation_digest": digest, "review_transition": "predecessor_replacement",
                         "review_prior": "3c" * 32, **{f"review_{role}_base": base for role, base in bases.items()}},
                )
                self.assertEqual(observed.returncode, 0, observed.stderr.decode("utf-8", "replace"))
                prepare = (root / "argv---prepare").read_bytes().decode().split("\0")[:-1]
                self.assertEqual(prepare, [
                    "__airk_role", "setup", "--operation", operation, "--prepare", "--wait-until", "9000",
                    "--initial-lease-handoff", "--review-operation-sha256", digest,
                    "--review-transition", "predecessor_replacement", "--review-prior-record-sha256", "3c" * 32,
                    *[token for role, base in bases.items() for token in (f"--review-{role}-base", base)],
                ])
                self.assertEqual((root / "operation-1/operation-request.json").read_bytes(), raw)

    def settled(self, wrapper, *, action, approved="", review=False, reply=None, blockers="false",
                expected_settings_review="", settings_review="3a" * 32):
        """Run the real review reader against one native plan and report what it did."""
        source = wrapper_source(wrapper)
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            folder = root / "work/operation-1"
            folder.mkdir(parents=True)
            operation_id = "0e" * 16
            fields = {
                "operation-id": operation_id, "action": action, "has-location-problems": "false",
                "has-blockers": blockers, "kind": "repair" if action == "reuse" else "upgrade",
                "transition": "retain_trim", "prior-record-sha256": "3c" * 32,
                "needs-predecessor-acknowledgement": "false", "settings-review-sha256": settings_review,
            }
            fields.update({f"location-{role}": f"/installed/{role}"
                           for role in ("program", "data", "state", "cache", "logs")})
            for name, value in fields.items():
                (folder / f"plan-{name}.txt").write_bytes((value + "\n").encode())
            native = json.dumps({"schema": "airk-installer-result/1", "action": action}).encode()
            (folder / "installer-result.json").write_bytes(native)
            helpers = "\n".join(function(source, name) for name in (
                "read_plan_field", "publish_result", "finish_run", "keep_installation",
                "settle_action", "read_placement_review",
            ))
            script = (
                "set -eu\n"
                'fail() { printf "%s\\n" "$*" >&2; exit 83; }\n'
                f"work=$1/work; folder=$work/operation-1; result_path=$1/result.json; id={operation_id}\n"
                f"version=1.10.0; review_only={'true' if review else 'false'}; approved_action={approved}\n"
                f"interactive={'false' if reply is None else 'true'}\n"
                f"expected_settings_review={expected_settings_review}\n"
                + helpers + '\nrun_state=review\ntrap finish_run EXIT\nread_placement_review\n'
                'printf "%s\\n" "continue $setup_kind"\nexit 7\n'
            )
            (root / "case.sh").write_bytes(script.encode("utf-8"))
            observed = subprocess.run(
                [installer_shell(self, wrapper), (root / "case.sh").as_posix(), root.as_posix()],
                input=(reply or "").encode(), capture_output=True, timeout=20,
            )
            self.assertEqual((root / "result.json").read_bytes(), native)
            self.assertEqual(sorted(path.name for path in root.iterdir()), ["case.sh", "result.json"],
                             "a review leaves only the requested result")
            return observed.returncode, observed.stdout.decode(), observed.stderr.decode()

    def test_a_reviewed_action_is_the_only_action_setup_takes(self):
        kept = ("AIRK Service 1.10.0 is already installed in /installed/program and passed its check. "
                "Nothing was changed.\n")
        prompt = 'Press Enter to reuse this installation, or type "repair" to place its files again: '
        cases = [
            ("unattended reuse", dict(action="reuse"), (0, kept, "")),
            ("interactive reuse", dict(action="reuse", reply="\n"), (0, kept, prompt)),
            ("interactive repair", dict(action="reuse", reply="repair\n"), (7, "continue repair\n", prompt)),
            ("matching settings review",
             dict(action="new-settings", approved="new-settings", expected_settings_review="3a" * 32),
             (7, "continue upgrade\n", "")),
            ("changed settings review",
             dict(action="new-settings", approved="new-settings", expected_settings_review="5b" * 32),
             (83, "", "setup_action_changed: the approved settings review no longer matches. Review setup again.\n")),
            ("missing after a healthy review",
             dict(action="upgrade", approved="upgrade", expected_settings_review="none"),
             (83, "", "setup_action_changed: the approved settings review no longer matches. Review setup again.\n")),
            ("healthy after a missing review",
             dict(action="upgrade", approved="upgrade", expected_settings_review="3a" * 32, settings_review="none"),
             (83, "", "setup_action_changed: the approved settings review no longer matches. Review setup again.\n")),
            ("matching missing review",
             dict(action="upgrade", approved="upgrade", expected_settings_review="3a" * 32),
             (7, "continue upgrade\n", "")),
            ("settings approval", dict(action="new-settings", approved="new-settings"),
             (7, "continue upgrade\n", "")),
            ("interactive settings", dict(action="new-settings", reply="yes\n"),
             (7, "continue upgrade\n", 'Type "yes" to start with new AIRK settings: ')),
            ("wrong settings approval", dict(action="upgrade", approved="new-settings"),
             (83, "", "setup_action_changed: you approved new-settings, but setup now offers upgrade. Review setup again.\n")),
            ("unattended no settings approval", dict(action="new-settings"),
             (83, "", "state_database_damaged: The AIRK settings database is damaged. Review Setup, then approve starting with new settings. Nothing was changed.\n")),
            ("a bound repair now offers reuse",
             dict(action="reuse", approved="repair", expected_settings_review="none", settings_review="none"),
             (83, "", "setup_action_changed: you approved repair, but setup now offers reuse. Review setup again.\n")),
            ("approved repair of a healthy copy", dict(action="reuse", approved="repair"),
             (7, "continue repair\n", "")),
            ("approved upgrade that another setup finished", dict(action="reuse", approved="upgrade"),
             (0, kept, "")),
            ("approved action unchanged", dict(action="upgrade", approved="upgrade"),
             (7, "continue upgrade\n", "")),
            ("approved action changed", dict(action="replace", approved="upgrade"),
             (83, "", "setup_action_changed: you approved upgrade, but setup now offers replace. "
                      "Review setup again.\n")),
            ("no choice made", dict(action="upgrade"), (7, "continue upgrade\n", "")),
            ("review only", dict(action="upgrade", review=True),
             (0, "Review finished. Nothing was changed.\n", "")),
            ("review reports blockers instead of failing", dict(action="upgrade", review=True, blockers="true"),
             (0, "Review finished. Nothing was changed.\n", "")),
            ("a damaged setup with blockers is not reused", dict(action="reuse", blockers="true"),
             (83, "", "resolve the native setup blockers before installation (see above).\n")),
            ("blocked setup", dict(action="upgrade", approved="upgrade", blockers="true"),
             (83, "", "resolve the native setup blockers before installation (see above).\n")),
            ("unknown native action", dict(action="downgrade"), (83, "", "invalid native setup action.\n")),
        ]
        for wrapper in ("installers/linux/install.sh.in", "installers/macos/Install AIRK.command.in"):
            for label, options, expected in cases:
                with self.subTest(wrapper=wrapper, case=label):
                    self.assertEqual(self.settled(wrapper, **options), expected)

    def test_an_installation_finished_by_another_installer_is_success_only_for_its_own_code(self):
        helper = function(wrapper_source("installers/linux/install.sh.in"), "finished_by_another")
        shell = installer_shell(self, "installers/linux/install.sh.in")
        cases = [
            ("setup_already_current: AIRK 1.10.0 was installed by another setup.\n", 0,
             "AIRK 1.10.0 was installed by another setup.\n"),
            ("setup_lock_busy: setup_already_current: no\n", 1, ""),
            ("", 1, ""),
        ]
        for diagnostic, code, output in cases:
            with self.subTest(diagnostic=diagnostic), tempfile.TemporaryDirectory() as directory:
                (Path(directory) / "error.txt").write_text(diagnostic, encoding="utf-8", newline="\n")
                observed = subprocess.run(
                    [shell, "-s", "--", Path(directory).as_posix()],
                    input="folder=$1\n" + helper + "\nfinished_by_another\n",
                    capture_output=True, text=True, timeout=10,
                )
                self.assertEqual((observed.returncode, observed.stdout), (code, output))

    def test_review_and_approval_options_refuse_ambiguous_requests(self):
        cases = [
            (["--review", "--approve", "repair"], b"choose --review or --approve"),
            (["--approve", "repair", "--approve", "upgrade"], b"approve one setup action"),
            (["--approve", "reuse"], b"--approve needs install, repair, upgrade, replace or new-settings"),
            (["--approve"], b"--approve needs install, repair, upgrade, replace or new-settings"),
            (["--restore-settings", "--review"], b"--restore-settings runs on its own"),
            (["--restore-settings", "--approve", "repair"], b"--restore-settings runs on its own"),
            (["--restore-settings", "--result", "/result"], b"--restore-settings runs on its own"),
            (["--expect-settings-review-sha256", "none"], b"--expect-settings-review-sha256 requires --approve"),
            (["--result", "relative.json"], b"--result needs an absolute file path"),
            (["--result", "/one", "--result", "/two"], b"choose one result file"),
        ]
        for wrapper in ("installers/linux/install.sh.in", "installers/macos/Install AIRK.command.in"):
            source = wrapper_source(wrapper).encode()
            for arguments, message in cases:
                with self.subTest(wrapper=wrapper, arguments=arguments):
                    result = subprocess.run([installer_shell(self, wrapper), "-s", "--", *arguments],
                                            input=source, capture_output=True, timeout=10)
                    self.assertNotEqual(result.returncode, 0)
                    self.assertIn(message, result.stderr)

    def test_macos_requires_a_well_formed_settings_digest(self):
        wrapper = "installers/macos/Install AIRK.command.in"
        source = wrapper_source(wrapper).encode()
        shell = installer_shell(self, wrapper)
        for digest in ("bad-digest", "0" * 63, "f" * 65, "A" * 64):
            with self.subTest(digest=digest):
                result = subprocess.run(
                    [shell, "-s", "--", "--approve", "repair", "--expect-settings-review-sha256", digest],
                    input=source, capture_output=True, timeout=10)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(b"--expect-settings-review-sha256 needs a native review digest or none.", result.stderr)

    def test_late_settings_refusal_invalidates_only_a_reviewed_run(self):
        wrapper = "installers/macos/Install AIRK.command.in"
        helper = function(wrapper_source(wrapper), "hand_over")
        for action, code, status in [
            ("repair", "setup_review_changed", 83),
            ("", "setup_review_changed", 74),
            ("repair", "other_refusal", 74),
        ]:
            with self.subTest(action=action, code=code), tempfile.TemporaryDirectory() as directory:
                (Path(directory) / "error.txt").write_bytes(f"{code}: test refusal\n".encode())
                script = (
                    "set -eu\n"
                    'folder=$1; approved_action=$2; resume=; invoking_path=$PATH\n'
                    "failed_prepare() { return 74; }\n"
                    "finished_by_another() { return 1; }\n"
                    'fail() { printf "%s\\n" "$*" >&2; exit 83; }\n'
                    + helper + "\nhand_over failed_prepare\n"
                )
                result = subprocess.run([installer_shell(self, wrapper), "-s", "--",
                                         Path(directory).as_posix(), action],
                                        input=script, capture_output=True, text=True, timeout=10)
                self.assertEqual(result.returncode, status, result.stderr)
                message = ("setup_action_changed: the approved settings review no longer matches. "
                           "Review setup again.\n") if status == 83 else ""
                self.assertEqual(result.stderr, message)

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
            rest = "\n" + finish + "\n" + source[begin:]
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
                    home = f"{case_root}/Pat's home" if requested_by == "dmg" else case_root
                    (root / "Pat's home").mkdir()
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
                        'home="$CASE_HOME"; work="$CASE_ROOT"; resume="$CASE_ROOT/operation-request.json"\n'
                        'image=native; initial_handoff=false\n'
                        "native() { if [ \"$5\" = --report-complete ]; then "
                        "printf '%s' \"$start\" > \"$CASE_ROOT/reported\"; "
                        "else cat \"$CASE_ROOT/$6\"; fi; }\n"
                        'version=1.9.1; start=true; unattended=true; interactive=false; invoking_path=$CASE_PATH\n'
                        f"inventory_sha256={'5' * 64}; airkctl_relative={client}\n"
                        + projection
                        + '\nrun_setup() { : > "$work/setup.out"; }\nsetup_failure() { :; }\n'
                        + rest
                    )
                    observed = subprocess.run(
                        [shell, "-s"], input=script, cwd=root, capture_output=True, text=True, timeout=20,
                        env={**os.environ, "CASE_ROOT": case_root, "CASE_HOME": home,
                             "CASE_PATH": f"{program}/{client.rsplit('/', 1)[0]}" if on_path else "/bin"},
                    )
                    self.assertEqual(observed.returncode, 0, observed.stderr)
                    self.assertEqual((root / "reported").read_text(encoding="utf-8"), start)
                    quoted = program.replace("'", "'\\''")
                    absolute = f"'{quoted}/{client}'"
                    if requested_by == "dmg":
                        shown = absolute
                        link = root / "Pat's home/.local/bin/airk"
                        receipt = root / "Pat's AIRK/airkctl-link-owner.txt"
                        if os.name == "nt":
                            # Git Bash cannot make the private folder for the link.
                            self.assertFalse(os.path.lexists(link))
                            self.assertFalse(receipt.exists())
                        else:
                            # A repair or an update creates a missing link too.
                            self.assertEqual(os.readlink(link), f"{program}/{client}")
                            self.assertEqual(
                                receipt.read_text(encoding="utf-8"),
                                f"airk-airkctl-link/1\n{home}/.local/bin/airk\n{program}/{client}\n",
                            )
                            shown = "'" + f"{home}/.local/bin/airk".replace("'", "'\\''") + "'"
                        commands = [line[2:] for line in observed.stdout.splitlines() if line.startswith("  '")]
                        self.assertEqual(commands, [
                            f"{shown} service status", f"{shown} service start",
                            f"{shown} open", f"{shown} open workbench",
                        ])
                        continue
                    command = "airk" if on_path else absolute
                    first = f"First run {command} service start to start AIRK Service.\n"
                    self.assertEqual(
                        observed.stdout,
                        "AIRK Service 1.9.1 is installed.\n"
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
