# SPDX-License-Identifier: Apache-2.0
"""Fictional bytes and mocked native trust; no signing or installer run occurs."""
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location("standalone_windows", Path(__file__).parents[1] / "package-standalone-windows.py")
windows = importlib.util.module_from_spec(spec)
spec.loader.exec_module(windows)


SERVICE_ADMIN = {"inventory_sha256": "3" * 64, "bundle_sha256": "4" * 64}


def service_fixture(root):
    runtime = root / "runtime"
    files = {"airksvc.exe": b"MZ fictional signed service", "airk.exe": b"MZ fictional signed CLI",
             "LICENSE": b"license", "NOTICE": b"notice", "THIRD_PARTY_NOTICES.md": b"third party",
             "notices/inventory.json": b"[]", "notices/dep-1.0/LICENSE": b"dependency license",
             "airk-install.json": b"{}", "airk-runtime.json": b"{}", "airk-build.json": b"{}"}
    for name, data in files.items():
        (runtime / name).parent.mkdir(parents=True, exist_ok=True)
        (runtime / name).write_bytes(data)
    iscc = root / "ISCC.exe"
    iscc.write_bytes(b"MZ fictional compiler")
    (root / "license.txt").write_text("Fictional compiler license")
    payload = windows.package.inventory(runtime)
    native = {"version": "1.8.24", "target": windows.TARGET, "commit": "a" * 40, "cargo_lock_sha256": "b" * 64,
              "runtime_install_sha256": payload["airk-install.json"], "runtime_source": "c" * 64,
              "payload": payload, "native_signing_sha256": "d" * 64, "admin_assets": dict(SERVICE_ADMIN)}
    compiler = {"version": windows.INNO_VERSION, "sha256": windows.signer.digest(iscc)}
    return runtime, native, iscc, compiler


class WindowsInstallerContracts(unittest.TestCase):
    fixture = staticmethod(service_fixture)

    def prepared(self, root):
        runtime, native, iscc, compiler = self.fixture(root)
        output = root / "installer"
        def compile(context, work, *, first):
            self.assertTrue(first)
            (work / "uninstallers/unins-fixture.e32").write_bytes(b"MZ unsigned fictional uninstaller")
            return 2  # ISCC's manual uninstaller-signing boundary is not success.
        with patch.object(windows.sys, "platform", "win32"), \
                patch.object(windows, "native_inputs", return_value=(runtime, native)), \
                patch.object(windows, "compiler_identity", return_value=compiler), \
                patch.object(windows, "compile_installer", side_effect=compile):
            windows.prepare(runtime, root / "signed", output, iscc)
        return output, runtime, native, compiler

    def signature(self, binary):
        return {"platform": "Windows", "identity": "e" * 40, "team_id": None,
            "azure": windows.signer.AZURE_SIGNING, "binary_sha256": windows.signer.digest(binary),
            "verification": {"trust": "authenticode_valid", "timestamp_present": True, "signer_thumbprint": "e" * 40}}

    def context_patches(self, runtime, native, compiler):
        return (patch.object(windows, "native_inputs", return_value=(runtime, native)),
                patch.object(windows, "compiler_identity", return_value=compiler))

    def built(self, root):
        output, runtime, native, compiler = self.prepared(root)
        with (output / "uninstaller.exe").open("ab") as stream:
            stream.write(b" fictional Authenticode signature")
        def compile(context, work, *, first):
            self.assertFalse(first)
            prepared = json.loads((output / "prepared.json").read_text())
            self.assertEqual((work / "uninstallers" / prepared["cache_name"]).read_bytes(),
                             (output / "uninstaller.exe").read_bytes())
            (work / "compiled" / context["artifact"]).write_bytes(b"MZ unsigned fictional outer installer")
            return 0
        p1, p2 = self.context_patches(runtime, native, compiler)
        with p1, p2, patch.object(windows, "verified_signature", side_effect=self.signature), \
                patch.object(windows, "compile_installer", side_effect=compile), \
                patch.object(windows, "verify_compiled_payload"):
            windows.build(output)
        return output, runtime, native, compiler

    def test_inno_uses_native_per_user_lifecycle_and_failure_preserving_uninstall(self):
        script = windows.SERVICE_SCRIPT.read_text()
        for required in ("PrivilegesRequired=lowest", "SignedUninstaller=yes", "GetSHA256OfFile",
                         "__airk_role setup --operation", "AirkInventorySHA", "function InitializeUninstall"):
            self.assertIn(required, script)
        for forbidden in ("[UninstallDelete]", ".vsix", "code --install"):
            self.assertNotIn(forbidden.lower(), script.lower())
        initialize = script[script.index("function InitializeUninstall"):script.index("function InstalledLocationSnapshot")]
        self.assertIn("Verified := UninstallSourceImage;", initialize)
        self.assertIn("Result := False;", initialize)
        for command in ("RunSetup(", "RemoveOwnedUserPath;", "WriteOperation("):
            self.assertNotIn(command, initialize)

    def test_user_path_is_published_only_after_native_setup_and_removed_only_after_native_uninstall(self):
        script = windows.SERVICE_SCRIPT.read_text()
        self.assertIn("ChangesEnvironment=yes", script)
        setup = script[script.index("procedure CurStepChanged"):script.index("function InitializeUninstall")]
        completion = setup.index("if CompleteSetup(PreflightImage(SetupOperation), SetupOperation) <> 0 then")
        failure = setup.index("SetupCompletionFailure(SetupOperation));")
        self.assertLess(completion, failure)
        self.assertLess(failure, setup.index("AddOwnedUserPath;"))
        uninstall = script[script.index("procedure CurUninstallStepChanged"):]
        removal = uninstall.index("(RunSetup(Image, Operation, '') <> 0) then begin")
        hooks = uninstall.index("RemoveAgentHooks;")
        failure = uninstall[removal:hooks]
        self.assertIn("Failure := SetupFailure(Operation);", failure)
        self.assertEqual(failure.count("RaiseException("), 2)
        self.assertRegex(
            failure,
            r"if Pos\('removal_not_started:', Failure\) = 1 then begin\s+"
            r"RemovalMayNeedResume := False;\s+NativeCalled := False;\s+RaiseException\([^\n]+\);\s+end;\s+"
            r"RaiseException\([^\n]+\);\s+end;\s+ReleasePrivateFolderHold;\s*$",
        )
        self.assertLess(hooks, uninstall.index("RemoveOwnedUserPath;"))
        self.assertIn("Abort;", uninstall[uninstall.index("except"):])

    def test_user_path_uses_the_user_registry_value_and_exact_ownership(self):
        script = windows.SERVICE_SCRIPT.read_text()
        for required in ("RegQueryStringValue(HKCU, 'Environment', 'Path'", "RegWriteStringValue(HKCU, 'Environment', 'Path'",
                         "'airk-user-path/1'", "SaveStringsToUTF8File", "LoadStringsFromFile",
                         "Lines[1] := 'pending'", "Lines[1] := 'owned'", "Lines[1] <> 'owned'",
                         "ExactCount <> 1", "Parts[I] = Entry"):
            self.assertIn(required, script)
        self.assertNotIn("HKLM", script)
        owned_path = script[script.index("function PathOwnerFile"):script.index("procedure RemoveOwnedUserPath;")]
        self.assertNotIn("GetEnv('PATH')", owned_path)

    def test_user_path_receipt_cannot_claim_a_manual_entry_or_erase_later_empty_entries(self):
        script = windows.SERVICE_SCRIPT.read_text()
        add = script[script.index("procedure AddOwnedUserPath;"):script.index("procedure RemoveOwnedUserPath;")]
        manual = add[add.index("else if HasPathEntry(Before, Entry)"):add.index("SetArrayLength(Lines, 6)")]
        self.assertIn("Exit;", manual)
        # A pending receipt may become owned without a write only when the PATH
        # already equals its exact recorded result.
        resumed, written = add.split("SetArrayLength(Lines, 6)")
        self.assertEqual(resumed.count("Lines[1] := 'owned'"), 1)
        self.assertLess(resumed.index("else if HadValue and (Before = Lines[5]) then begin"), resumed.index("Lines[1] := 'owned'"))
        self.assertNotIn("WriteUserPath(", resumed)
        self.assertLess(written.index("Lines[1] := 'pending'"), written.index("WriteUserPath("))
        self.assertLess(written.index("WriteUserPath("), written.index("Lines[1] := 'owned'"))
        start = script.index("procedure RemoveOwnedUserPath;")
        remove = script[start:script.index("function InstalledBinary", start)]
        self.assertIn("(Lines[3] = '0') and (Kept = 0)", remove)
        # An interrupted update counts only when the PATH still equals one of its
        # two exact recorded values. Anything else is refused before any write.
        pending = remove[remove.index("if Lines[1] = 'pending' then begin"):remove.index("Parts := PathParts(Before);")]
        unapplied, applied = pending.split("if (not HadValue) or (Before <> Lines[5]) then")
        self.assertIn("if (Before = Lines[4]) and (HadValue = (Lines[3] = '1')) then begin", unapplied)
        self.assertIn("Exit;", unapplied)
        self.assertIn("RaiseException(", applied)
        self.assertLess(remove.index("CheckOwnedUserPathRemoval;"), remove.index("WriteUserPath("))
        self.assertLess(remove.index("Parts := PathParts(Before);"), remove.index("WriteUserPath("))
        self.assertLess(remove.index("ExactCount <> 1"), remove.index("WriteUserPath("))
        self.assertIn("manually edited entries were preserved", remove)

    def test_uninstall_confirmation_precedes_every_native_or_path_side_effect(self):
        script = windows.SERVICE_SCRIPT.read_text()
        hook = "procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);"
        confirmed = script[script.index(hook):]
        self.assertIn("if CurUninstallStep = usUninstall then begin", confirmed)
        prepare = confirmed.index(r"Operation := WriteOperationAt(ProbeFolder + '\operation-preview.json'")
        silent = confirmed[:prepare]
        self.assertRegex(
            silent,
            r"if UninstallSilent then begin\s+Purge := UninstallFlag\('/PURGE'\);\s+"
            r"if Purge <> UninstallFlag\('/ACKNOWLEDGE-RESET'\) then\s+RaiseException",
        )

        # Read-only discovery uses a private request to tell a fresh uninstall
        # from a saved one. Only the chosen branch may reach native removal.
        discovery = confirmed.index("'--recovery-field ' + Field")
        fresh = confirmed.index("if not ChooseUninstallData(Purge) then begin")
        lease = confirmed.index("AcquireWrapperLease(Image, Operation)")
        resume = confirmed.index("if Handoff and not UninstallSilent then")
        self.assertLess(prepare, discovery)
        self.assertLess(discovery, fresh)
        projected = confirmed.index("Locations := InstalledLocationSnapshot(Image, Operation)")
        accepted = confirmed.index(r"Operation := WriteOperationAt(ProbeFolder + '\operation.json'")
        self.assertLess(fresh, projected)
        self.assertLess(projected, accepted)
        self.assertLess(accepted, lease)
        self.assertLess(lease, resume)
        self.assertRegex(
            confirmed[fresh:lease],
            r"if not ChooseUninstallData\(Purge\) then begin\s+Cancelled := True;\s+Abort;\s+end;",
        )
        self.assertRegex(
            confirmed[resume:],
            r"if Handoff and not UninstallSilent then\s+"
            r"if not ConfirmSavedUninstall\(Image, Operation\) then begin\s+Cancelled := True;\s+Abort;\s+end;",
        )
        actions = [confirmed.index(action) for action in (
            "CheckOwnedUserPathRemoval;", "RunSetup(Image, Operation, '')",
            "RemoveAgentHooks;", "RemoveOwnedUserPath;", "'--finish-inno-removal'",
        )]
        self.assertEqual(actions, sorted(actions))
        self.assertLess(resume, actions[0])

        failure = confirmed[confirmed.index("if Cancelled then begin"):confirmed.index("if CurUninstallStep = usDone")]
        self.assertRegex(failure, r"if Cancelled then begin\s+Failure := DiscardCancelledUninstallFolder;\s+if Failure <> '' then Log\(Failure\);\s+Abort;\s+end;")
        self.assertLess(failure.index("MsgBox(RecoveryDialogText(Failure)"), failure.rindex("Abort;"))

    def test_path_dedup_does_not_expand_untyped_registry_values(self):
        script = windows.SERVICE_SCRIPT.read_text()
        compare = script[script.index("function ComparablePathEntry"):script.index("function HasPathEntry")]
        self.assertNotIn("GetEnv(", compare)
        self.assertNotIn("ExpandEnvironmentStrings", compare)
        self.assertIn("Result := Trim(Value);", compare)

    def test_prepare_exposes_unsigned_uninstaller_and_never_a_publish_success(self):
        with tempfile.TemporaryDirectory() as temporary:
            output, _, _, _ = self.prepared(Path(temporary))
            prepared = json.loads((output / "prepared.json").read_text())
            self.assertEqual(prepared["phase"], "unsigned_uninstaller")
            self.assertEqual(prepared["unsigned_sha256"], windows.signer.digest(output / "uninstaller.exe"))
            self.assertFalse((output / "publish").exists())

    def test_wrong_first_compiler_result_or_missing_uninstaller_is_not_prepared(self):
        for result in (0, 2):
            with self.subTest(result=result), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                runtime, native, iscc, compiler = self.fixture(root)
                output = root / "installer"
                with patch.object(windows.sys, "platform", "win32"), \
                        patch.object(windows, "native_inputs", return_value=(runtime, native)), \
                        patch.object(windows, "compiler_identity", return_value=compiler), \
                        patch.object(windows, "compile_installer", return_value=result):
                    with self.assertRaisesRegex(ValueError, "single unsigned-uninstaller"):
                        windows.prepare(runtime, root / "signed", output, iscc)
                self.assertFalse((output / "prepared.json").exists())

    def test_build_refuses_unsigned_or_untrusted_uninstaller_without_compiling(self):
        for trusted in (False, True):
            with self.subTest(trusted=trusted), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                output, runtime, native, compiler = self.prepared(root)
                p1, p2 = self.context_patches(runtime, native, compiler)
                verifier = dict(side_effect=self.signature) if trusted else dict(side_effect=RuntimeError("native trust failed"))
                with p1, p2, patch.object(windows, "verified_signature", **verifier), \
                        patch.object(windows, "compile_installer") as compile:
                    with self.assertRaises((ValueError, RuntimeError)):
                        windows.build(output)
                    compile.assert_not_called()
                self.assertFalse((output / "built.json").exists())

    def test_signed_uninstaller_and_outer_exe_are_both_required_for_public_receipt(self):
        with tempfile.TemporaryDirectory() as temporary:
            output, runtime, native, compiler = self.built(Path(temporary))
            context = json.loads((output / "inputs.json").read_text())
            p1, p2 = self.context_patches(runtime, native, compiler)
            with p1, p2, patch.object(windows, "verified_signature", side_effect=self.signature):
                with self.assertRaisesRegex(ValueError, "outer signature"):
                    windows.record(output)
            self.assertFalse((output / "publish").exists())
            with (output / context["artifact"]).open("ab") as stream:
                stream.write(b" fictional outer signature")
            p1, p2 = self.context_patches(runtime, native, compiler)
            with p1, p2, patch.object(windows, "verified_signature", side_effect=self.signature), \
                    patch.object(windows, "verify_compiled_payload") as verify:
                windows.record(output)
            self.assertEqual(verify.call_args.kwargs["expected"], context["layout_files"])
            receipt = json.loads((output / "publish/installer.json").read_text())
            self.assertEqual(receipt["installer_kind"], "windows_inno")
            self.assertEqual(receipt["runtime_install_sha256"], native["runtime_install_sha256"])
            self.assertTrue(receipt["signing"]["verification"]["timestamp_present"])
            self.assertTrue(receipt["uninstaller"]["verification"]["timestamp_present"])
            self.assertIn("payload/notices/inno-setup/LICENSE.txt", receipt["payload"])
            self.assertEqual(set(path.name for path in (output / "publish").iterdir()),
                             {context["artifact"], "installer.json", "SHA256SUMS"})

    def test_changed_runtime_or_compiler_refuses_before_second_compile(self):
        for changed in ("runtime", "compiler"):
            with self.subTest(changed=changed), tempfile.TemporaryDirectory() as temporary:
                output, runtime, native, compiler = self.prepared(Path(temporary))
                if changed == "runtime":
                    native = dict(native, runtime_install_sha256="f" * 64)
                else:
                    compiler = dict(compiler, sha256="f" * 64)
                p1, p2 = self.context_patches(runtime, native, compiler)
                with p1, p2, patch.object(windows, "verified_signature") as verifier, \
                        patch.object(windows, "compile_installer") as compile:
                    with self.assertRaisesRegex(ValueError, "changed"):
                        windows.build(output)
                    verifier.assert_not_called()
                    compile.assert_not_called()

    def test_workflow_signs_exact_installer_files_before_verification_and_azure_cleanup(self):
        workflow = (windows.ROOT / ".github/workflows/github-release.yml").read_text()
        prepare = workflow.index("Prepare the standalone Windows uninstaller")
        uninstaller = workflow.index("Sign the standalone Windows uninstaller", prepare)
        build = workflow.index("Verify and embed the signed Windows uninstaller", uninstaller)
        installer = workflow.index("Sign the standalone Windows installer", build)
        record = workflow.index("Verify the standalone Windows installer and uninstaller", installer)
        logout = workflow.index("Clear Azure login", record)
        self.assertTrue(prepare < uninstaller < build < installer < record < logout)
        self.assertIn("files: ${{ github.workspace }}/artifacts/standalone/${{ matrix.target }}/uninstaller.exe", workflow)
        # artifact-signing-action requires rooted paths (rehearsal 49062902005).
        self.assertIn("files: ${{ github.workspace }}/artifacts/standalone/${{ matrix.target }}/airk-${{ needs.preflight.outputs.version }}-${{ matrix.target }}-installer.exe", workflow)
        profile = "certificate-profile-name: WritingForgePro"
        self.assertEqual(workflow[uninstaller:build].count(profile), 1)
        self.assertEqual(workflow[installer:record].count(profile), 1)
        # The native pair and the two Inno Authenticode steps are the complete roster.
        self.assertEqual(workflow.count(profile), 3)
        self.assertNotIn("scoring-windows-sign", workflow)

    def test_attestations_bind_final_validated_bytes_without_changing_release_asset_inventory(self):
        workflow = (windows.ROOT / ".github/workflows/github-release.yml").read_text(encoding="utf-8")
        assemble = workflow.split("\n  assemble:\n", 1)[1].split("\n  publish_qualified:\n", 1)[0]
        header, *steps = assemble.split("\n      - ")
        permissions = header.split("\n    permissions:\n", 1)[1].split("\n    steps:", 1)[0]
        self.assertCountEqual(permissions.splitlines(), [
            "      contents: read",
            "      actions: read",
            "      id-token: write",
            "      attestations: write",
        ])
        self.assertEqual(workflow.count("attestations: write"), 1)

        names = [step.splitlines()[0] for step in steps]
        verify = names.index("name: Verify complete signed platform set and stage public downloads")
        vsix = names.index("name: Attest the final GitHub-hosted VSIX bytes")
        installers = names.index("name: Attest the final standalone installer bytes")
        portable = names.index("name: Attest the final portable archives and manifests")
        bundles = names.index("name: Retain the verification bundles separately from the immutable release asset set")
        assets = len(steps) - 1
        self.assertTrue(verify < vsix < installers < portable < bundles < assets)

        attest = "actions/attest@59d89421af93a897026c735860bf21b6eb4f7b26"
        self.assertEqual(workflow.count("uses: actions/attest@"), 3)
        for index, step_id, subject in (
            (vsix, "vsix_attestation", ["          subject-path: artifacts/github-release/*.vsix"]),
            # The packages only: the extension checks each manifest by its digest in release.json.
            (installers, "installer_attestation", ["          subject-path: |", *(
                "            artifacts/github-release/airk-${{ needs.preflight.outputs.version }}-" + name for name in (
                    "x86_64-pc-windows-msvc-installer.exe",
                    "aarch64-apple-darwin-installer.dmg",
                    "x86_64-apple-darwin-installer.dmg",
                    "x86_64-unknown-linux-gnu-installer.tar.gz",
                ))]),
            (portable, "portable_attestation", ["          subject-path: artifacts/github-release/*-portable.*"]),
        ):
            with self.subTest(attestation=step_id):
                action, inputs = steps[index].split("\n        with:\n", 1)
                self.assertIn(f"        uses: {attest}", [line.partition(" #")[0] for line in action.splitlines()])
                self.assertIn(f"        id: {step_id}", action.splitlines())
                self.assertEqual(inputs.splitlines(), [
                    *subject,
                    "          create-storage-record: false",
                ])

        upload = "actions/upload-artifact@ea165f8d65b6e75b540449e92b4886f43607fa02"
        retention, bundle_inputs = steps[bundles].split("\n        with:\n", 1)
        self.assertIn(f"        uses: {upload}", [line.partition(" #")[0] for line in retention.splitlines()])
        self.assertEqual(bundle_inputs.splitlines(), [
            "          name: airk-release-attestations-${{ needs.preflight.outputs.source_commit }}-${{ github.run_id }}",
            "          path: |",
            "            ${{ steps.vsix_attestation.outputs.bundle-path }}",
            "            ${{ steps.installer_attestation.outputs.bundle-path }}",
            "            ${{ steps.portable_attestation.outputs.bundle-path }}",
            "          if-no-files-found: error",
            "          retention-days: 90",
        ])

        asset_upload, asset_inputs = steps[assets].split("\n        with:\n", 1)
        self.assertEqual(asset_upload.partition(" #")[0], f"uses: {upload}")
        self.assertEqual([line for line in asset_inputs.splitlines() if line.lstrip().startswith("path:")],
                         ["          path: artifacts/github-release/"])
        self.assertNotIn(".outputs.bundle-path", asset_inputs)
        self.assertNotIn("artifacts/github-release/attestation", workflow)
        self.assertNotIn("Attest only the exact native qualification proof", workflow)
        self.assertNotIn("scoring-qualification.json", workflow)
        self.assertNotIn("scoring-qualification.sigstore.json", workflow)
        for retired in ("windows_candidate.py", "scoring_qualification.rs", "--workbench-scoring-qualification"):
            self.assertNotIn(retired, workflow)


    def test_release_checks_the_portable_runtime_before_retaining_artifacts(self):
        workflow = (windows.ROOT / ".github/workflows/github-release.yml").read_text(encoding="utf-8")
        for label, target in (("Windows or Mac", "${{ matrix.target }}"),
                              ("Linux", "x86_64-unknown-linux-gnu")):
            with self.subTest(target=target):
                start = workflow.index(f"- name: Verify cold client startup on the packaged {label} runtime")
                end = workflow.index("- name: Retain the same-run", start)
                step = workflow[start:end]
                self.assertNotIn("if:", step)
                self.assertIn(f"run: python -B scripts/check-service-clients.py --runtime-dir artifacts/portable/{target}/stage/runtime --cold-clients-only --preserve-pair-metadata", step)
                self.assertIn(f"--output artifacts/portable/{target}", workflow[:start])


class SplitWindowsInstaller(unittest.TestCase):
    """Split versions stage the §9.5 layout from the signed pair and compile airk-service.iss."""
    # Reviewed, checked-in expectations (split plan §9.5; scripts/signing-identity.json).
    LAYOUT = {"bin/airk.exe", "service/airksvc.exe", "notices/LICENSE", "notices/NOTICE",
              "notices/THIRD_PARTY_NOTICES.md", "notices/inventory.json", "notices/dep-1.0/LICENSE",
              "notices/inno-setup/LICENSE.txt", "payload-inventory.json",
              "airk-install.json", "airk-runtime.json", "airk-build.json"}
    SIGNING = {"platform": "windows", "publisher": "CN=Ioka LLC, O=Ioka LLC, L=Mapleton, S=Utah, C=US",
               "identity_eku": "1.3.6.1.4.1.311.97.88309284.513035131.587831003.613935669"}
    ADMIN = SERVICE_ADMIN

    fixture = staticmethod(service_fixture)
    prepared = WindowsInstallerContracts.prepared
    built = WindowsInstallerContracts.built
    signature = WindowsInstallerContracts.signature
    context_patches = WindowsInstallerContracts.context_patches

    def test_pre_split_input_is_refused_before_staging(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            runtime, _, _, _ = self.fixture(root)
            (runtime / "airk-install.json").write_text('{"version":"1.8.23"}')
            (runtime / "airk-build.json").write_text('{"schema":1}')
            with patch.object(windows.signer, "read_verified_pair", return_value=(runtime, {})), \
                    patch.object(windows.package, "validate_runtime") as validate:
                with self.assertRaisesRegex(ValueError, "current AIRK Service pair"):
                    windows.native_inputs(runtime, root / "signed")
                validate.assert_not_called()

    def test_old_prepared_receipt_cannot_resume_compilation(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            output, _, _, _ = self.prepared(root)
            inputs = output / "inputs.json"
            context = json.loads(inputs.read_text())
            del context["layout"], context["layout_files"]
            inputs.write_text(json.dumps(context))
            receipt = output / "prepared.json"
            prepared = json.loads(receipt.read_text())
            prepared["inputs_sha256"] = windows.signer.digest(inputs)
            receipt.write_text(json.dumps(prepared))
            with patch.object(windows, "native_inputs") as read_native:
                with self.assertRaisesRegex(ValueError, "preparation ownership"):
                    windows.load_context(output)
                read_native.assert_not_called()


    def test_prepare_stages_the_service_layout_and_its_inventory_from_the_signed_pair(self):
        with tempfile.TemporaryDirectory() as temporary:
            output, runtime, native, _ = self.prepared(Path(temporary))
            context = json.loads((output / "inputs.json").read_text())
            layout = Path(context["layout"])
            self.assertEqual(set(windows.package.inventory(layout)), self.LAYOUT)
            self.assertEqual((layout / "service/airksvc.exe").read_bytes(), (runtime / "airksvc.exe").read_bytes())
            self.assertEqual((layout / "bin/airk.exe").read_bytes(), (runtime / "airk.exe").read_bytes())
            self.assertEqual((layout / "notices/inno-setup/LICENSE.txt").read_text(), "Fictional compiler license")
            self.assertEqual(context["installer_source_sha256"],
                             windows.signer.digest(windows.ROOT / "installers/windows/airk-service.iss"))
            inventory = json.loads((layout / "payload-inventory.json").read_bytes())
            self.assertEqual({key: value for key, value in inventory.items() if key != "files"},
                             {"schema": "airk-service-payload/1", "version": "1.8.24", "channel": "stable",
                              "target": "x86_64-pc-windows-msvc",
                              "executables": {"airkctl": "bin/airk.exe", "airk": "service/airksvc.exe"},
                              "admin_assets": self.ADMIN, "signing": self.SIGNING})
            self.assertEqual(set(inventory["files"]), self.LAYOUT - {"payload-inventory.json"})
            self.assertEqual(inventory["files"]["service/airksvc.exe"]["sha256"], native["payload"]["airksvc.exe"])
            self.assertNotIn(b"\r\n", (layout / "payload-inventory.json").read_bytes())

    def test_compiler_receives_the_layout_and_pinned_digests_of_the_service_script(self):
        with tempfile.TemporaryDirectory() as temporary:
            output, _, _, _ = self.prepared(Path(temporary))
            context = json.loads((output / "inputs.json").read_text())
            files = context["layout_files"]
            completed = windows.subprocess.CompletedProcess([], 2, "", "")
            with patch.object(windows.subprocess, "run", return_value=completed) as execute:
                self.assertEqual(windows.compile_installer(context, output / "work", first=True), 2)
            command = execute.call_args.args[0]
            self.assertEqual(command[1], "/Qp")
            self.assertEqual(Path(command[-1]).name, "airk-service.iss")
            shown = (output / "work/guide.txt").read_text(encoding="ascii")
            self.assertIn("AIRK 1.8.24", shown)
            self.assertIn("If you already installed the VS Code extension", shown)
            self.assertEqual(set(command[2:-1]), {
                "/DAirkVersion=1.8.24", "/DAirkBuildMetadata=1", f"/DAirkGuide={output / 'work/guide.txt'}",
                f"/DAirkOutput={output / 'work/compiled'}",
                "/DAirkArtifact=airk-1.8.24-x86_64-pc-windows-msvc-installer",
                f"/DAirkUninstallers={output / 'work/uninstallers'}", f"/DAirkPayload={context['layout']}",
                f"/DAirkInventorySHA={files['payload-inventory.json']}",
                f"/DAirkBinarySHA={files['service/airksvc.exe']}", f"/DAirkCtlBinarySHA={files['bin/airk.exe']}"})

    def test_compiled_installer_requires_exact_staged_files(self):
        payload = {"service/airksvc.exe": b"service fixture", "bin/airk.exe": b"client fixture"}
        expected = {name: hashlib.sha256(body).hexdigest() for name, body in payload.items()}
        with tempfile.TemporaryDirectory() as directory:
            base = Path(directory)
            artifact = base / "installer.exe"
            artifact.write_bytes(b"MZ compiled fixture")
            iscc = base / "toolchain/ISCC.exe"
            iscc.parent.mkdir()
            iscc.touch()
            for mutation in ("none", "missing", "changed", "extra"):
                with self.subTest(mutation=mutation):
                    def extract(command, *, cwd, **options):
                        self.assertEqual(command[-2:], [artifact, "{app}\\*"])
                        actual = dict(payload)
                        if mutation == "missing":
                            del actual["service/airksvc.exe"]
                        elif mutation == "changed":
                            actual["service/airksvc.exe"] = b"other"
                        elif mutation == "extra":
                            actual["model.fp16.safetensors"] = b"unexpected"
                        for name, body in actual.items():
                            path = cwd / "{app}" / name
                            path.parent.mkdir(parents=True, exist_ok=True)
                            path.write_bytes(body)

                    with (patch.object(windows.inno, "read_exact") as verified_extractor,
                          patch.object(windows.subprocess, "run", side_effect=extract),
                          patch.object(windows, "verify_compiled_build") as observe):
                        if mutation == "none":
                            windows.verify_compiled_payload(artifact, iscc, "1.9.0", expected=expected)
                            observe.assert_called_once()
                        else:
                            with self.assertRaisesRegex(ValueError, "inventory differs"):
                                windows.verify_compiled_payload(artifact, iscc, "1.9.0", expected=expected)
                            observe.assert_not_called()
                    verified_extractor.assert_called_once_with(
                        base / "innounp.exe", windows.inno.EXTRACTOR_BYTES, windows.inno.EXTRACTOR_SHA256)

    def test_compiled_installer_refuses_absent_or_mismatched_native_build_health(self):
        with tempfile.TemporaryDirectory() as temporary:
            base = Path(temporary)
            artifact = base / "installer.exe"
            artifact.write_bytes(b"MZ fixture")
            iscc = base / "toolchain/ISCC.exe"
            iscc.parent.mkdir()
            iscc.touch()
            receipt = {"source": {"sha256": "a" * 64, "files": 7}, "profile": "release", "rustc": "rustc fixture"}
            service = "service/airksvc.exe"
            payload = {"payload-inventory.json": b"{}", "airk-install.json": b"{}", "airk-runtime.json": b"{}",
                       "airk-build.json": json.dumps(receipt).encode(), service: b"MZ service", "bin/airk.exe": b"MZ CLI"}
            expected = {name: hashlib.sha256(data).hexdigest() for name, data in payload.items()}
            build = {"source_sha256": "a" * 64, "source_files": 7, "profile": "release", "rustc": "rustc fixture"}
            healthy = {"version": "1.8.24", "executable_sha256": expected[service],
                       "payload_sha256": expected["airk-install.json"], "metadata_error": None, "build": build}

            for mutation in (None, "lost_receipt", "null_build", "wrong_inventory", "wrong_source"):
                with self.subTest(mutation=mutation):
                    def run(command, *, cwd, **options):
                        self.assertTrue(options["check"])
                        if command[0] == base / "innounp.exe":
                            for name, data in payload.items():
                                self.assertEqual(command[-1], "{app}\\*")
                                if mutation != "lost_receipt" or name != "airk-build.json":
                                    path = cwd / "{app}" / name
                                    path.parent.mkdir(parents=True, exist_ok=True)
                                    path.write_bytes(data)
                            return
                        self.assertEqual(command, [cwd / service, "__airk_role", "observe-runtime-build"])
                        observed = dict(healthy)
                        if mutation == "null_build":
                            observed["build"] = None
                        elif mutation == "wrong_inventory":
                            observed["payload_sha256"] = "0" * 64
                        elif mutation == "wrong_source":
                            observed["build"] = {**build, "source_files": 99}
                        return windows.subprocess.CompletedProcess(command, 0, stdout=json.dumps(observed).encode())

                    with patch.object(windows.inno, "read_exact"), patch.object(windows.subprocess, "run", side_effect=run):
                        if mutation == "lost_receipt":
                            with self.assertRaisesRegex(ValueError, "inventory differs"):
                                windows.verify_compiled_payload(artifact, iscc, "1.8.24", expected=expected)
                        elif mutation:
                            with self.assertRaisesRegex(ValueError, "service build health differs"):
                                windows.verify_compiled_payload(artifact, iscc, "1.8.24", expected=expected)
                        else:
                            windows.verify_compiled_payload(artifact, iscc, "1.8.24", expected=expected)

    @unittest.skipUnless(os.environ.get("AIRK_TEST_ISCC"), "reviewed Inno compiler fixture is unavailable")
    def test_real_iss_compiles_and_extracts_the_sealed_service_payload(self):
        iscc = Path(os.environ["AIRK_TEST_ISCC"]).resolve(strict=True)
        windows.compiler_identity(iscc)
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            runtime, native, _, _ = self.fixture(root)
            layout = root / "payload"
            files = windows.stage_service(runtime, native, root / "license.txt", layout)
            (root / "guide.txt").write_bytes(windows.guide.plain("1.8.213").encode("ascii"))
            command = [iscc, "/Qp", "/DAirkVersion=1.8.213", "/DAirkBuildMetadata=1", f"/DAirkPayload={layout}",
                       f"/DAirkGuide={root / 'guide.txt'}",
                       f"/DAirkOutput={root}", f"/DAirkInventorySHA={files['payload-inventory.json']}",
                       f"/DAirkBinarySHA={files['service/airksvc.exe']}",
                       f"/DAirkCtlBinarySHA={files['bin/airk.exe']}"]
            artifact = root / "model-fixture.exe"
            result = windows.subprocess.run(
                [*command, "/DAirkArtifact=model-fixture", windows.SERVICE_SCRIPT],
                capture_output=True, text=True, timeout=120,
            )
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            with patch.object(windows, "verify_compiled_build") as observe:
                windows.verify_compiled_payload(artifact, iscc, "1.8.213", expected=files)
            observe.assert_called_once()

    def test_record_publishes_the_payload_roster_and_refuses_a_changed_layout(self):
        with tempfile.TemporaryDirectory() as temporary:
            output, runtime, native, compiler = self.built(Path(temporary))
            context = json.loads((output / "inputs.json").read_text())
            with (output / context["artifact"]).open("ab") as stream:
                stream.write(b" fictional outer signature")
            p1, p2 = self.context_patches(runtime, native, compiler)
            with p1, p2, patch.object(windows, "verified_signature", side_effect=self.signature), \
                    patch.object(windows, "verify_compiled_payload") as verify:
                windows.record(output)
            self.assertEqual(verify.call_args.kwargs["expected"], context["layout_files"])
            receipt = json.loads((output / "publish/installer.json").read_text())
            self.assertEqual(set(receipt["payload"]), {"payload/" + name for name in self.LAYOUT})
            self.assertEqual(receipt["payload_schema"], "airk-service-payload/1")
            self.assertEqual(receipt["payload_inventory_sha256"],
                             windows.signer.digest(Path(context["layout"]) / "payload-inventory.json"))
            self.assertEqual(receipt["artifact"], "airk-1.8.24-x86_64-pc-windows-msvc-installer.exe")
            (Path(context["layout"]) / "notices/NOTICE").write_bytes(b"changed")
            p1, p2 = self.context_patches(runtime, native, compiler)
            with p1, p2, self.assertRaisesRegex(ValueError, "layout changed"):
                windows.load_context(output)


if __name__ == "__main__":
    unittest.main()
