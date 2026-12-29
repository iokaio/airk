# SPDX-License-Identifier: Apache-2.0
"""Static checks of installers/windows/airk-service.iss that ISCC would otherwise
report only during a full local build."""
import contextlib
import ctypes
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
from types import SimpleNamespace
import unittest
from unittest import mock
import uuid

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "installers/windows/airk-service.iss"


def code_comment_problems(text):
    """Brace comments in [Code] end at the first `}`; an inner `{` (such as a
    `{tmp}` constant) ends the comment early and the rest parses as code."""
    start = text.index("[Code]")
    line = text.count("\n", 0, start) + 1
    problems = []
    index, quoted = start, False
    while index < len(text):
        char = text[index]
        if char == "\n":
            line += 1
            quoted = False
        elif char == "'":
            quoted = not quoted
        elif not quoted and text.startswith("//", index):
            index = text.index("\n", index) - 1
        elif not quoted and char == "{":
            end = text.index("}", index)
            if "{" in text[index + 1:end]:
                problems.append(line)
            line += text.count("\n", index, end)
            index = end
        index += 1
    return problems


class ServiceInstallerSource(unittest.TestCase):
    def test_registry_roster_is_owned_by_native_setup_on_both_uninstall_choices(self):
        text = SCRIPT.read_text(encoding="utf-8")
        removal = text[text.index("procedure CurUninstallStepChanged"):]
        self.assertIn("if Purge then Deletion := 'purge' else Deletion := 'keep';", removal)
        self.assertLess(removal.index("WriteOperationAt(ProbeFolder + '\\operation.json'"), removal.index("RunSetup(Image, Operation, '')"))
        self.assertIn("RunSetup(Image, Backup, '--finish-inno-removal')", removal)
        for name in ("service-1.4.sqlite3", "service-1.4.sqlite3-wal", "service-1.4.sqlite3-shm"):
            self.assertNotIn(name, text)
        self.assertNotIn("DelTree(", removal)

    def test_alias_selection_is_native_owned_and_recovery_does_not_reselect(self):
        text = SCRIPT.read_text(encoding="utf-8")
        self.assertIn("--probe-cli-alias ", text)
        self.assertIn("\\cli-alias-probe.txt", text)
        self.assertIn("AliasArguments := AliasFlags;", text)
        self.assertIn("ReviewArguments + AliasArguments", text)
        recovery=text[text.index("if RecoveryOperation <> '' then begin",text.index("function PrepareToInstall")):]
        recovery=recovery[:recovery.index("Exit;")]
        self.assertIn("'--prepare'",recovery)
        self.assertNotIn("AliasFlags",recovery)
        for flag in ("/CLIALIAS", "/NOCLIALIAS", "/AUTOCLIALIAS", "/SKIPPATHALIASCHECK"):
            self.assertIn("Pos('"+flag,text[text.index("procedure LoadRecovery"):text.index("function ShouldSkipPage")])
        self.assertIn("AliasOriginalPath := GetEnv('PATH')",text)
        self.assertNotIn("DestDir: \"{app}\\bin\"; DestName: \"rk.cmd",text)

    def test_silent_path_alias_opt_out_flows_to_the_original_native_operation(self):
        text = SCRIPT.read_text(encoding="utf-8")
        parse = text[text.index("function SkipAliasPathRequested"):text.index("procedure InitializeWizard")]
        self.assertIn("Uppercase(ParamStr(I))", parse)
        self.assertIn("if Arg = '/SKIPPATHALIASCHECK' then Result := True", parse)
        self.assertIn("Pos('/SKIPPATHALIASCHECK=', Arg)", parse)

        wizard = text[text.index("procedure InitializeWizard"):text.index("procedure RegisterPreviousData")]
        self.assertIn("SkipPathAliasCheck := SkipAliasPathRequested;", wizard)
        self.assertIn("if not SkipPathAliasCheck then AliasOriginalPath", wizard)
        self.assertIn("Use /SKIPPATHALIASCHECK by itself", wizard)

        writer = text[text.index("function WriteOperation"):text.index("function ReadText")]
        self.assertIn("if ((Kind = 'install') or (Kind = 'upgrade') or (Kind = 'repair')) and SkipPathAliasCheck then", writer)
        self.assertIn('AliasPathOption := \',"skip_path_alias_check":true\';', writer)
        self.assertRegex(writer, r'delete_indexes[^\n]+DeleteIndexes[^\n]+AliasPathOption')
        self.assertIn("SaveStringToFile(Result, Utf8Encode(Text), False)", writer)
        self.assertIn("if Retain then SaveOperationBackup(Result);", writer)
        self.assertIn("FileCopy(Operation, ExtractFileDir(Operation) + '\\operation-request.json', True)", text)

        flags = text[text.index("function AliasFlags"):text.index("function ProbeAlias")]
        self.assertLess(flags.index("if SkipPathAliasCheck then"), flags.index("if WizardSilent then"))
        self.assertIn("Result := '';\n    Exit;", flags)
        self.assertIn("(WizardSilent or SkipPathAliasCheck or (PlacementKind <> 'install')) and (PageID = AliasPage.ID)", text)
        self.assertLess(text.index("if SkipPathAliasCheck or (Trim"),
                        text.index("Text := ProbeAlias(AliasFlags);"))
        prepare = text[text.index("function PrepareToInstall"):text.index("function InstalledBinary")]
        self.assertLess(prepare.index("Usable := LoadPlan"), prepare.index("AliasArguments := AliasFlags;"))
        self.assertIn("AcquireWrapperLease(PreflightImage(SetupOperation), SetupOperation);", prepare)
        self.assertIn("ReviewArguments + AliasArguments", prepare)

    def test_uninstall_uses_the_native_hook_roster_once(self):
        text = SCRIPT.read_text(encoding="utf-8")
        self.assertEqual(re.findall(r"""['"]agents hooks [^'"]+['"]""", text),
                         ["'agents hooks remove-all --output json'"])
        self.assertEqual(text.count("RemoveAgentHooks;"), 2)  # declaration and call
        self.assertNotIn("MaintainHookEntries", text)
        self.assertNotIn("MaintainClientHookEntries", text)
        removal = text[text.index("procedure CurUninstallStepChanged"):]
        self.assertLess(removal.index("AcquireWrapperLease"), removal.index("RemoveAgentHooks;"))
        self.assertLess(removal.index("RunSetup(Image, Operation, '')"), removal.index("RemoveAgentHooks;"))
        self.assertLess(removal.index("RemoveAgentHooks;"), removal.index("RemoveOwnedUserPath;"))

    def test_inno_checks_path_before_fresh_removal_and_reports_late_conflicts(self):
        text = SCRIPT.read_text(encoding="utf-8")
        removal = text[text.index("procedure CurUninstallStepChanged"):]
        self.assertLess(removal.index("CheckOwnedUserPathRemoval;"),
                        removal.index("RunSetup(Image, Operation, '')"))
        late = removal[removal.index("RemoveAgentHooks;"):
                       removal.index("'--finish-inno-removal'")]
        self.assertRegex(late, r"try\s+RemoveOwnedUserPath;\s+except")
        self.assertIn("AIRK kept the user PATH after uninstall.", late)
        self.assertNotIn("RaiseException", late)

    def test_hook_cleanup_logs_one_fixed_notice_without_native_output(self):
        text = SCRIPT.read_text(encoding="utf-8")
        start = text.index("procedure RemoveAgentHooks")
        predicate = text[text.index("function HookRemovalComplete"):start]
        cleanup = text[start:text.index("function IsRecoveryFolder")]
        self.assertIn("ExecAndCaptureOutput(InstalledBinary(", cleanup)
        self.assertIn("if not HookRemovalComplete(Code, Output) then", cleanup)
        self.assertIn("(Code <> 0) or Output.Error or (GetArrayLength(Output.StdOut) <> 1)", predicate)
        self.assertIn("""Pos('{"action":"remove-all","clients":[', Report) = 1""", predicate)
        self.assertIn("""Pos('{"schema":1,"action":"remove-all","clients":[', Report) = 1""", predicate)
        self.assertIn("Copy(Report, Length(Report) - Length(Suffix) + 1, Length(Suffix)) = Suffix", predicate)
        self.assertIn("""Pos('"skipped":', Report) = 0""", predicate)
        self.assertEqual(re.findall(r"Log\(([^\n]*)\)", cleanup), [
            "'AIRK could not start agent hook removal.'",
            "'AIRK could not remove every agent hook entry (exit ' + IntToStr(Code) + ').'",
            "'AIRK could not capture the hook removal report.'",
        ])
        self.assertNotIn("HookJson", text)
        self.assertNotIn("HookRefusals", text)
        self.assertNotIn("Output.StdErr", cleanup)
        self.assertNotIn("GetExceptionMessage", cleanup)

    def test_plan_title_and_consent_stay_tied_to_the_native_plan(self):
        text = SCRIPT.read_text(encoding="utf-8")
        wizard = text[text.index("function NextButtonClick"):text.index("function SetupSucceeded")]
        self.assertLess(wizard.index("Result := LoadPlan(Text);"), wizard.index("SetDisclosure(Text);"))
        disclosure = text[text.index("procedure SetDisclosure"):text.index("function NextButtonClick")]
        self.assertIn("if NeedsSettingsConfirmation then begin", disclosure)
        self.assertIn("else if NeedsAcknowledgement then begin", disclosure)
        self.assertIn("DisclosurePage.Caption := 'Earlier AIRK installations';", disclosure)
        self.assertIn("DisclosurePage.Caption := 'Review the installation plan';", disclosure)
        self.assertIn("Setup has not changed anything yet. Read what it will do, then click Next.", disclosure)
        self.assertIn("AcknowledgeBox.Visible := NeedsAcknowledgement or NeedsSettingsConfirmation;", disclosure)

    def test_new_storage_finish_guides_the_first_folder(self):
        text = SCRIPT.read_text(encoding="utf-8")
        self.assertIn("Result := not KeepsIndexes and not IndexesAgain and (RecoveryOperation = '')", text)
        self.assertIn("((PlacementKind = 'install') or (ReviewedTransition = 'predecessor_replacement'))", text)
        self.assertIn("if (SettledPredecessor <> '') and (PlacementKind <> 'install') then", text)
        self.assertIn("else if FirstFolder and ServiceReady then", text)
        self.assertIn("Add a folder to index in AIRK Management, then search it in the Workbench.", text)
        self.assertIn("For VS Code, add the AIRK extension. It reuses this installation.", text)
        self.assertIn("Open AIRK Management to add your first folder", text)

    def test_only_retained_or_reused_storage_reports_kept_indexes(self):
        text = SCRIPT.read_text(encoding="utf-8")
        plan = text[text.index("function LoadPlan"):text.index("function UserPathEntry")]
        self.assertIn("PlacementKind := PlanScalar('kind');", plan)
        self.assertIn("KeepsIndexes := (ReviewedTransition = 'retain_trim') or (Storage = 'kept');", plan)
        self.assertIn("IndexesAgain := Storage = 'kept_reindex';", plan)
        self.assertIn("end else if Storage <> 'new' then\n      RaiseException(", plan)
        self.assertIn("if PreservedIndexes then", text)
        self.assertIn("Your indexes and saved service settings were kept.", text)
        self.assertIn("Result := 'Open AIRK Management';", text)

    def test_a_resumed_setup_reports_what_it_does_with_kept_indexes(self):
        text = SCRIPT.read_text(encoding="utf-8")
        recovery = text[text.index("procedure ReadIndexOutcome"):text.index("procedure LoadRecovery")]
        self.assertIn("(Value <> 'true') and (Value <> 'false') and (Value <> 'reindex')", recovery)
        self.assertIn("ReadIndexOutcome(Value);", recovery)
        self.assertIn("KeepsIndexes := Value = 'true';", recovery)
        self.assertIn("IndexRefused := Value = 'reindex_refused';", recovery)

    def test_the_finish_page_names_new_indexes_only_after_the_native_receipt(self):
        text = SCRIPT.read_text(encoding="utf-8")
        post = text[text.index("procedure CurStepChanged"):text.index("function GetCustomSetupExitCode")]
        read = post.index("if KeepsIndexes or IndexesAgain then ReadIndexOutcome(RecoveryField(Backup, 'keeps-indexes'));")
        retained = post.index(r"Backup := ExtractFileDir(SetupOperation) + '\operation-request.json';")
        self.assertLess(post.index("CompleteSetup(PreflightImage(SetupOperation), SetupOperation)"), retained)
        self.assertLess(retained, read)
        self.assertLess(read, post.index("FinalizationSucceeded := True;"))

    def test_a_changed_storage_choice_needs_a_new_review(self):
        text = SCRIPT.read_text(encoding="utf-8")
        prepare = text[text.index("function PrepareToInstall"):text.index("function InstalledBinary")]
        self.assertIn("(PlanScalar('storage') <> ReviewedStorage) or", prepare)
        self.assertEqual(prepare.count("QuoteArgument(ReviewedLogsBase) + ReviewedUnchosen"), 2)

    def test_finish_reads_only_the_three_native_index_outcomes(self):
        text = SCRIPT.read_text(encoding="utf-8")
        read = text[text.index("function ReadMissingIndexAdvice"):text.index("procedure GetNoticeBounds")]
        self.assertIn("if Pos('AIRK cannot rebuild the index', Summary) <> 1 then Exit;", read)
        self.assertIn("for I := 1 to 3 do begin", read)
        for prefix in ("AIRK queued these indexes for rebuilding.",
                       "AIRK has not indexed this folder yet:", "AIRK has not indexed these folders yet:"):
            self.assertIn(f"(Pos('{prefix}', Line) <> 1)", read)
        self.assertLess(read.index("then Exit;", read.index("if I > 1 then begin")),
                        read.index("Result := Result + Line;"))
        self.assertIn("MissingIndexAdvice := ReadMissingIndexAdvice(Backup);", text)

    def test_finish_only_claims_service_start_and_path_when_confirmed(self):
        text = SCRIPT.read_text(encoding="utf-8")
        post = text[text.index("procedure CurStepChanged"):text.index("function GetCustomSetupExitCode")]
        self.assertLess(post.index("CompleteSetup(PreflightImage"), post.index("StartConfirmed := StartAfterSetup and not StaysStopped;"))
        self.assertIn("StaysStopped := FileExists(ExtractFileDir(Backup) + '\\stays-stopped.txt');", post)
        self.assertLess(
            post.index(r"Backup := ExtractFileDir(SetupOperation) + '\operation-request.json';"),
            post.index("StaysStopped := FileExists"),
        )
        self.assertIn("'AIRK stays stopped, as you chose. To start it, run airk service start.'", text)
        self.assertIn("CommandPathAvailable := CommandOnUserPath;", post)
        self.assertIn("Result := HasPathEntry(ReadUserPath(PathExists), UserPathEntry);", text)
        self.assertIn("Result := 'AIRK Service is installed';", text)
        self.assertIn("if ServiceReady then Result := Result + ' and running';", text)
        self.assertRegex(text, r"if PathAvailable then begin\n[^\n]*'Open a new terminal to use airk';")
        self.assertIn("FinishText(StartConfirmed, KeepsIndexes,\n        IndexesAgain, IndexRefused, GuidesFirstFolder, CommandPathAvailable", text)

    def test_failed_and_silent_finishes_do_not_launch_management(self):
        text = SCRIPT.read_text(encoding="utf-8")
        self.assertIn("Result := FinalizationSucceeded and not FinalizationFailed and StartConfirmed;", text)
        # `airk service repair` compares these with the installed release.
        for line in ("VersionInfoVersion={#AirkVersion}", "VersionInfoProductName=AIRK Service",
                     "VersionInfoProductTextVersion={#AirkVersion}"):
            self.assertIn("\n" + line + "\n", text)
        self.assertIn("WizardForm.FinishedHeadingLabel.Caption := 'AIRK setup needs recovery';", text)
        self.assertIn("WizardForm.FinishedLabel.Caption := FinalizationError;", text)
        self.assertIn(
            r'Filename: "{app}\bin\airk.exe"; Parameters: "open"; '
            'Description: "{code:ManagementLaunchDescription}"; Flags: postinstall nowait skipifsilent runhidden; '
            'Check: SetupSucceeded', text,
        )
        self.assertIn(
            r'Name: "{userprograms}\AIRK Management"; Filename: "{app}\bin\airk.exe"; Parameters: "open";',
            text,
        )

    def test_setup_and_uninstall_retire_only_the_matching_old_shortcut(self):
        text = SCRIPT.read_text(encoding="utf-8")
        cleanup = text[text.index("procedure RetirePreviousManagementShortcut"):text.index("procedure CurStepChanged")]
        install = text[text.index("procedure CurStepChanged"):text.index("procedure CurUninstallStepChanged")]
        uninstall = text[text.index("procedure CurUninstallStepChanged"):]
        self.assertNotIn("PlacementKind", cleanup)
        self.assertNotIn("AIRK Management.lnk", cleanup)
        self.assertIn("RetirePreviousManagementShortcut;", install)
        self.assertIn("RetirePreviousManagementShortcut;", uninstall)
        self.assertIn(r"Previous := ExpandConstant('{userprograms}\AIRK Admin.lnk');", cleanup)
        self.assertIn(r"CompareText(Shortcut.TargetPath, ExpandConstant('{app}\bin\airk.exe')) = 0", cleanup)
        self.assertIn("Shortcut.Arguments = 'open'", cleanup)
        self.assertIn("Shortcut.Description = 'Open the AIRK admin pages in your browser'", cleanup)
        self.assertIn("if not DeleteFile(Previous) then", cleanup)

    def test_uninstall_confirmation_explains_the_data_choice(self):
        text = SCRIPT.read_text(encoding="utf-8")
        messages = text.split("[Messages]\n", 1)
        self.assertEqual(len(messages), 2, "override Inno's first uninstall question")
        override = messages[1].split("\n[", 1)[0]
        self.assertRegex(
            override,
            r"(?m)^ConfirmUninstall=Uninstall %1\?%n%n"
            r"The next window confirms what happens to your indexes and settings\.$",
        )

    def test_uninstall_choice_defaults_to_keep_and_precedes_native_setup(self):
        text = SCRIPT.read_text(encoding="utf-8")
        chooser = text[text.index("function ChooseUninstallData"):text.index("procedure CurUninstallStepChanged")]
        self.assertIn("Keep my indexes and settings (recommended)", chooser)
        self.assertIn("Remove everything", chooser)
        self.assertIn("KeepChoice.Checked := True;", chooser)
        self.assertIn("CancelButton.ModalResult := mrCancel;", chooser)
        self.assertIn("Purge := Result and PurgeChoice.Checked;", chooser)
        uninstall = text[text.index("procedure CurUninstallStepChanged"):]
        create = uninstall.index("Operation := WriteOperationAt(ProbeFolder + '\\operation-preview.json'")
        for guard in ("Purge := UninstallFlag('/PURGE')",
                      "if Purge <> UninstallFlag('/ACKNOWLEDGE-RESET')"):
            self.assertLess(uninstall.index(guard), create)
        self.assertLess(uninstall.index("ChooseUninstallData(Purge)"),
                        uninstall.index("RunSetup(Image, Operation, '')"))
        self.assertIn("if Purge then Deletion := 'purge' else Deletion := 'keep';", uninstall)
        self.assertIn("Locations, '{#AirkInventorySHA}', Deletion, UnixMillis, Purge, False, False, True);", uninstall)
        self.assertLess(uninstall.index("Field := 'matching-inno-request'"),
                        uninstall.index("WriteOperationAt(ProbeFolder + '\\operation.json'"))
        self.assertLess(uninstall.index("WriteOperationAt(ProbeFolder + '\\operation.json'"),
                        uninstall.index("AcquireWrapperLease(Image, Operation)"))
        flags = text[text.index("function UninstallFlag"):text.index("function ChooseUninstallData")]
        self.assertIn("if Result or (CompareText(Arg, Name + '=1') <> 0) then", flags)

    def test_cli_inno_admission_finishes_before_pair_custody(self):
        cli = (ROOT / "crates/airkctl/src/uninstall.rs").read_text(encoding="utf-8")
        fresh = cli[cli.index("pub fn launch("):cli.index("\nfn uses_inno")]
        # The first check opens the pair and closes it in the same statement.
        check, custody = (match.start() for match in re.finditer(r"custody::inno\(", fresh))
        self.assertRegex(fresh[:check], r"if runs_inno \{\s+$")
        self.assertLess(check, fresh.index("OwnFolder::create("))
        self.assertLess(fresh.index("admit(own, "), custody)
        self.assertRegex(fresh[:custody], r"let inno = $")
        self.assertIn("spawn_detached_releasing", cli)
        self.assertNotIn("drop(inno); // Inno opens", cli)

    def test_interactive_uninstall_confirms_the_saved_choice_before_offering_a_new_choice(self):
        text = SCRIPT.read_text(encoding="utf-8")
        uninstall = text[text.index("procedure CurUninstallStepChanged"):]
        self.assertIn("Field := 'matching-inno-removal'", uninstall)
        discovery = uninstall.index("'--recovery-field ' + Field")
        chooser = uninstall.index("ChooseUninstallData(Purge)")
        self.assertLess(discovery, chooser)
        self.assertIn("if Handoff and not UninstallSilent then", uninstall)
        self.assertIn("--recovery-field delete-indexes", text)
        self.assertIn("Continue the previous AIRK uninstall with its saved choice:", text)
        self.assertLess(uninstall.index("ConfirmSavedUninstall(Image, Operation)"),
                        uninstall.index("CheckOwnedUserPathRemoval"))

    def test_static_recovery_dialogs_explain_how_to_copy_the_command(self):
        text = SCRIPT.read_text(encoding="utf-8")
        self.assertIn("Press Ctrl+C to copy the whole dialog.", text)
        self.assertIn("MsgBox(RecoveryDialogText(Text", text)
        self.assertIn("MsgBox(RecoveryDialogText(Failure)", text)

    def test_uninstall_recovery_dialog_offers_the_powershell_form_and_plain_restart(self):
        text = SCRIPT.read_text(encoding="utf-8")
        uninstall = text[text.index("procedure CurUninstallStepChanged"):]
        failure = uninstall[uninstall.index("Failure := GetExceptionMessage;"):]
        self.assertIn("Start the AIRK uninstaller again to continue the saved removal.", failure)
        self.assertIn("UninstallRecoveryCommand(", failure)
        command = text[text.index("function UninstallRecoveryCommand"):text.index("procedure CurUninstallStepChanged")]
        self.assertIn("'& ' + PowerShellLiteral(Uninstaller)", command)
        self.assertIn("PowerShellLiteral('/AIRKOPERATION=' + Operation)", command)
        self.assertIn("PowerShellLiteral('/AIRKRECOVERYIMAGE=' + Image)", command)
        for codepoint in (8216, 8217, 8218, 8219):
            self.assertIn(f"#{codepoint}", text)

    def test_cancelled_uninstall_discards_only_its_own_private_folder(self):
        text = SCRIPT.read_text(encoding="utf-8")
        uninstall = text[text.index("procedure CurUninstallStepChanged"):]
        cancellation = uninstall[uninstall.index("if Cancelled then"):uninstall.index("Failure := GetExceptionMessage;")]
        self.assertIn("DiscardCancelledUninstallFolder;", cancellation)
        self.assertIn("Abort;", cancellation)
        self.assertNotIn("ExistingOperationRequest", cancellation)
        disposal = text[text.index("function DiscardCancelledUninstallFolder"):text.index("procedure CurUninstallStepChanged")]
        self.assertIn("if PrivateFolder = '' then Exit;", disposal)
        self.assertIn("if PrivateFolderHold <> 0 then", disposal)
        # What stands in the folder proves nothing. Only the recorded entries go.
        for by_name in ("FindFirst(", "DeleteFile(", "DelTree(", "RemoveDir("):
            self.assertNotIn(by_name, disposal)
        self.assertNotIn("You can delete it", text)
        self.assertNotIn("SetupPrivateFolder", disposal)
        self.assertNotIn("RetainedUninstallInventory", disposal)

    def test_refused_new_uninstall_discards_its_folder_unless_native_removal_was_called(self):
        text = SCRIPT.read_text(encoding="utf-8")
        uninstall = text[text.index("procedure CurUninstallStepChanged"):]
        called = uninstall.index("NativeCalled := True;")
        self.assertLess(called, uninstall.index("RunSetup(Image, Operation, '')"))
        self.assertLess(uninstall.index("CheckOwnedUserPathRemoval;"), called)
        # Only native setup's own statement takes that back.
        self.assertEqual(uninstall.count("NativeCalled := False;"), 2)
        self.assertRegex(uninstall, r"if Pos\('removal_not_started:', Failure\) = 1 then begin\s+"
                                    r"RemovalMayNeedResume := False;\s+NativeCalled := False;")
        refused = uninstall[uninstall.index("Failure := GetExceptionMessage;", uninstall.index("if Cancelled then")):]
        self.assertRegex(refused, r"^Failure := GetExceptionMessage;\s+"
                                  r"if not \(Handoff or DiscoverRemoval or NativeCalled\) then begin")
        discard = refused[:refused.index("Abort;")]
        self.assertIn("DiscardRefusedUninstall(Failure)", discard)
        self.assertNotIn("SetupPrivateFolder", discard)
        # A person continues a saved removal with the copy that native setup made here.
        self.assertIn("if FileExists(ProbeFolder + '\\operation-request.json') then Handoff := True;", uninstall)

    def test_same_package_setup_discovers_original_operation_before_placement(self):
        text = SCRIPT.read_text(encoding="utf-8")
        plan = text[text.index("function LoadPlan"):text.index("function UserPathEntry")]
        self.assertLess(plan.index("--recovery-field matching-inno-request"),
                        plan.index("RecoveryOperation := ReadText"))
        self.assertIn("AIRK had already begun this setup. It continues with the folders you chose the first time.", plan)
        start = text.index("function PrepareToInstall")
        prepare = text[start:text.index("\nend;", start)]
        self.assertLess(prepare.index("Usable := LoadPlan(Text);"),
                        prepare.index("SetupOperation := RecoveryOperation;"))
        self.assertLess(prepare.index("SetupOperation := RecoveryOperation;"),
                        prepare.index("SetupOperation := WriteOperationAt(ReviewFolder"))

    def test_missing_service_uses_retained_kit_and_the_original_removal(self):
        text = SCRIPT.read_text(encoding="utf-8")
        source = text[text.index("function UninstallSourceImage"):text.index("function ReadSetupNotice")]
        self.assertIn("FindRetainedUninstallSource", source)
        self.assertIn("RetainedUninstallInventory", source)
        self.assertIn("{#AirkBinarySHA}", source)
        self.assertIn("{#AirkInventorySHA}", source)
        uninstall = text[text.index("procedure CurUninstallStepChanged"):]
        recover = uninstall.index("--recovery-field inno-removal-request")
        self.assertLess(recover, uninstall.index("AcquireWrapperLease(Image, Operation)"))
        self.assertLess(recover, uninstall.index("RunSetup(Image, Operation, '')"))
        self.assertIn("Operation := Saved;", uninstall[recover:])

    def test_fresh_setup_waits_for_windows_registration_cleanup(self):
        text = SCRIPT.read_text(encoding="utf-8")
        self.assertIn("Result := RegKeyExists(HKCU, AppKey);", text)
        plan = text[text.index("function LoadPlan"):text.index("function UserPathEntry")]
        self.assertIn("if (SettledPredecessor <> '') and (PlacementKind <> 'install') then", plan)
        self.assertIn("if (SettledPredecessor = '') and not PlacementRegistrationAllowed then begin", plan)
        start = text.index("function PrepareToInstall")
        prepare = text[start:text.index("\nend;", start)]
        replan = prepare.index("ReviewOperation,\n        '--plan --managed-placement-review")
        ordinary = prepare.index("if not PlacementRegistrationAllowed then begin")
        settled = prepare.index("if (SettledPredecessor <> '') and OriginalUninstallRegistrationPresent")
        # Another installer's finished work is settled before its registration can refuse this run,
        # and the fresh-install second native plan runs before PlacementRegistrationAllowed so a
        # drive disconnect since review surfaces the fresh native refusal.
        self.assertLess(prepare.index("'--confirm-review'"), replan)
        self.assertLess(replan, ordinary)
        self.assertLess(ordinary, prepare.index("Admitted := True;", ordinary))
        self.assertLess(ordinary, prepare.index("PrepareDefaultRoot;"))
        self.assertLess(prepare.index("'--retire-predecessor'"), settled)
        self.assertLess(settled, prepare.index("ReviewArguments + AliasArguments"))
        start = text.index("function PlacementRegistrationAllowed")
        registration = text[start:text.index("\nend;", start)]
        self.assertIn("if PlacementKind = 'install' then begin", registration)
        self.assertIn("Result := (not OriginalUninstallRegistrationPresent) or RetiredRegistrationMatches or\n      OrphanedRegistrationMatches(OrphanProgram);", registration)
        retired = text[text.index("function RetiredRegistrationMatches"):start]
        for value in ("Inno Setup: App Path", "UninstallString", "QuietUninstallString"):
            self.assertIn(value, retired)
        self.assertIn("(GetArrayLength(Subkeys) <> 0) then Exit;", retired)
        match = prepare.index("if RetiredRegistrationMatches then begin")
        self.assertLess(prepare.index("AcquireWrapperLease(PreflightImage(SetupOperation)"), match)
        self.assertLess(replan, match)
        self.assertLess(match, prepare.index("if not DeleteRetiredRegistration"))
        self.assertIn("RetireOrphanRegistration(OrphanProgram);", prepare)
        self.assertIn("Result := RegDeleteKeyIncludingSubkeys(HKCU, AppKey);", retired)
        self.assertIn("'Inno Setup: App Path', RegisteredProgram", registration)
        # {app} has no value yet while an interrupted replacement is being resumed.
        self.assertIn("RemoveBackslashUnlessRoot(WizardDirValue)", registration)
        self.assertNotIn("{app}", registration)

    def test_missing_app_key_allows_repair_and_upgrade_contract(self):
        text = SCRIPT.read_text(encoding="utf-8")
        start = text.index("function PlacementRegistrationAllowed")
        registration = text[start:text.index("\nend;", start)]
        after_install = registration[registration.index("Exit;"):]
        self.assertIn("not OriginalUninstallRegistrationPresent", after_install)
        self.assertIn("RegQueryStringValue(HKCU, AppKey, 'Inno Setup: App Path', RegisteredProgram)", after_install)
        self.assertIn("CompareText(RemoveBackslashUnlessRoot(RegisteredProgram)", after_install)

    def test_removing_a_live_earlier_installation_needs_the_gui_choice_or_exact_silent_consent(self):
        text = SCRIPT.read_text(encoding="utf-8")
        plan = text[text.index("function LoadPlan"):text.index("function UserPathEntry")]
        self.assertIn(r"SettledPredecessor := ReadText(ExtractFileDir(Operation) + '\settled-predecessor.txt');", plan)
        self.assertIn("NeedsAcknowledgement := PlanFlag('needs-predecessor-acknowledgement');", plan)
        wizard = text[text.index("function NextButtonClick"):text.index("procedure CurPageChanged")]
        self.assertIn("Result := LoadPlan(Text);", wizard)
        self.assertIn("SetDisclosure(Text);", wizard)
        disclosure = text[text.index("procedure SetDisclosure"):text.index("function NextButtonClick")]
        self.assertIn("AcknowledgeBox.Checked := False;", disclosure)
        self.assertIn("AcknowledgeBox.Visible := NeedsAcknowledgement or NeedsSettingsConfirmation;", disclosure)
        self.assertIn("WizardForm.NextButton.Enabled := (not (NeedsAcknowledgement or NeedsSettingsConfirmation)) or AcknowledgeBox.Checked;", text)
        acknowledgement = text[text.index("function Acknowledged"):text.index("function PrepareToInstall")]
        self.assertIn("ExpandConstant('{param:ACKNOWLEDGE-RESET|0}') = '1'", acknowledgement)
        self.assertIn("Result := (not NeedsAcknowledgement) or AcknowledgeBox.Checked;", acknowledgement)
        prepare = text[text.index("function PrepareToInstall"):text.index("function InstalledBinary")]
        consent = prepare.index("if NeedsAcknowledgement and not Acknowledged")
        retirement = prepare.index("'--retire-predecessor'")
        self.assertLess(prepare.index("Usable := LoadPlan(Text);"), consent)
        self.assertLess(consent, retirement)
        # Only the native plan asks for consent. A settled uninstall never does.
        self.assertNotIn("SettledPredecessor", prepare[:prepare.index("FreshInstall := ")])
        self.assertNotIn("reset", prepare[prepare.index("Admitted := True;", consent):].lower())
        self.assertIn("predecessor_acknowledgement_required:", prepare)
        self.assertIn("FreshInstall and Acknowledged, False, True", prepare)
        self.assertIn("if FreshInstall and (SettledPredecessor <> '') then begin", prepare)
        lease = prepare.index("AcquireWrapperLease(PreflightImage(SetupOperation), SetupOperation);\n    if RunSetup")
        self.assertLess(consent, lease)
        self.assertLess(lease, prepare.index("'--confirm-review'"))
        self.assertLess(prepare.index("'--confirm-review'"), retirement)
        self.assertLess(retirement, prepare.index("ReviewArguments + AliasArguments"))
        self.assertIn("SetupFailure(SetupOperation);\n        Exit;", prepare)

    def test_live_predecessor_plan_refusal_reaches_gui_and_silent_setup(self):
        text = SCRIPT.read_text(encoding="utf-8")
        plan = text[text.index("function LoadPlan"):text.index("function UserPathEntry")]
        self.assertIn("Flags := '--plan --managed-placement-review --review-program-explicit';", plan)
        self.assertRegex(plan, r"Operation, Flags\) <> 0 then\s+RaiseException\(SetupFailure\(Operation\)\);")
        gui = text[text.index("function NextButtonClick"):text.index("procedure CurPageChanged")]
        loaded = gui.index("Result := LoadPlan(Text);")
        refusal = gui.index("if not Result then begin", loaded)
        self.assertLess(loaded, refusal)
        self.assertLess(refusal, gui.index("SetDisclosure(Text);", refusal))
        disclosure = text[text.index("procedure SetDisclosure"):text.index("function NextButtonClick")]
        self.assertIn("DisclosureMemo.Text := Text;", disclosure)
        self.assertRegex(gui, r"except\s+MsgBox\(GetExceptionMessage, mbError, MB_OK\);\s+Result := False;")
        silent = text[text.index("function PrepareToInstall"):text.index("function InstalledBinary")]
        self.assertLess(silent.index("Usable := LoadPlan(Text);"), silent.index("if NeedsAcknowledgement and not Acknowledged"))
        self.assertRegex(silent, r"except\s+Result := GetExceptionMessage;")

    def test_both_modes_show_the_native_refusal_and_uninstall_requires_native_cleanup(self):
        text = SCRIPT.read_text(encoding="utf-8")
        plan = text[text.index("function LoadPlan"):text.index("{ ---------- User PATH")]
        self.assertIn(r"Text := ReadText(ExtractFileDir(Operation) + '\plan.txt');", plan)
        gui = text[text.index("function NextButtonClick"):text.index("procedure CurPageChanged")]
        self.assertRegex(gui, r"if not Result then begin\s+MsgBox\(RecoveryDialogText\(Text")
        silent = text[text.index("function PrepareToInstall"):text.index("function InstalledBinary")]
        self.assertRegex(silent, r"Result := UnattendedRefusal\(Usable\);\s+if \(Result = ''\) and not Usable then Result := Text;\s+if Result <> '' then Exit;")
        uninstall = text[text.index("procedure CurUninstallStepChanged"):]
        cleanup = uninstall.index("if RunSetup(Image, Backup, '--finish-inno-removal') <> 0 then")
        failure = uninstall.index("RaiseException('AIRK Service program cleanup did not complete.", cleanup)
        self.assertLess(failure, uninstall.index("native-complete-wrapper-removal-pending"))
        self.assertLess(uninstall.index("Abort;", uninstall.index("except", failure)),
                        uninstall.index("if CurUninstallStep = usDone"))
        self.assertNotIn("usPostUninstall", uninstall)
        self.assertIn('Name: "{app}"; Flags: uninsalwaysuninstall', text)

    def test_silent_upgrade_and_repair_use_the_native_plan_with_keep(self):
        text = SCRIPT.read_text(encoding="utf-8")
        plan = text[text.index("function LoadPlan"):text.index("{ ---------- User PATH")]
        self.assertIn("PlacementKind := PlanScalar('kind');", plan)
        self.assertLess(plan.index("if not Result then Exit"), plan.index("PlacementKind := PlanScalar"))
        self.assertIn("ReviewedLocations := FullLocationsJson(ProgramDir, Data, State, Cache, Logs);", plan)
        self.assertNotIn("plan.json", plan)
        prepare = text[text.index("function PrepareToInstall"):text.index("function InstalledBinary")]
        self.assertLess(prepare.index("Usable := LoadPlan(Text);"), prepare.index("WriteOperationAt(ReviewFolder"))
        self.assertIn("if NeedsAcknowledgement and not Acknowledged then", prepare)
        self.assertIn("SetupOperation := WriteOperationAt(ReviewFolder + '\\operation.json', ReviewId,", prepare)
        self.assertIn("PlacementKind, ReviewedLocations, '{#AirkInventorySHA}', 'keep', ReviewCreated,", prepare)
        self.assertIn("FreshInstall and Acknowledged, False, True, True);", prepare)
        self.assertLess(prepare.index("AcquireWrapperLease", prepare.index("WriteOperationAt(ReviewFolder")),
                        prepare.index("ReviewArguments + AliasArguments"))

    def test_unattended_choices_are_checked_before_setup_writes_an_operation(self):
        text = SCRIPT.read_text(encoding="utf-8")
        self.assertIn("InfoBeforeFile={#AirkGuide}", text)
        plan = text[text.index("function LoadPlan"):text.index("function UserPathEntry")]
        self.assertLess(plan.index("PlanAction := PlanScalar('action');"),
                        plan.index("Result := not PlanFlag('has-location-problems')"))
        prepare = text[text.index("function PrepareToInstall"):text.index("function InstalledBinary")]
        self.assertLess(prepare.index("Result := UnattendedRefusal(Usable);"), prepare.index("ConfigureRecovery;"))
        self.assertLess(prepare.index("Result := UnattendedRefusal(Usable);"), prepare.index("WriteOperationAt("))
        choices = text[text.index("procedure LoadUnattendedChoices"):text.index("procedure DeinitializeSetup")]
        for refusal in ("Use /AIRKREVIEW and /AIRKAPPROVE with --silent.",
                        "Choose /AIRKREVIEW=1 or /AIRKAPPROVE.",
                        "/AIRKAPPROVE needs install, repair, upgrade, replace, resume or new-settings.",
                        "/AIRKRESULT needs an absolute path in an existing folder that is not a link.",
                        "/AIRKRESULT needs a new file name. That name is already in use."):
            self.assertIn("RaiseException('" + refusal + "')", choices)
        recovery = text[text.index("procedure LoadRecovery"):text.index("function ShouldSkipPage")]
        for name in ("/AIRKREVIEW", "/AIRKAPPROVE"):
            self.assertIn("Pos('" + name, recovery)

    def test_an_unchanged_run_removes_only_its_own_copies(self):
        text = SCRIPT.read_text(encoding="utf-8")
        finish = text[text.index("procedure FinishUnchanged"):text.index("function InstalledAlreadyText")]
        own = text[text.index("procedure DeletePrivateFolder"):text.index("procedure FinishUnchanged")]
        self.assertEqual(re.findall(r"DelTree\(([^,]+),", own), ["'\\\\?\\' + PrivateFolder", "PrivateFolder"])
        self.assertEqual(re.findall(r"DelTree\(([^,]+),", finish), ["ExpandConstant('{tmp}')"])
        self.assertLess(finish.index("if not DeliverResult then"), finish.index("DeletePrivateFolder;"))
        self.assertLess(finish.index("DeletePrivateFolder;"), finish.index("DelTree("))
        self.assertLess(finish.index("DelTree(ExpandConstant"), finish.index("ExitProcess(Code);"))
        reuse = text[text.index("function NextButtonClick"):text.index("procedure CurPageChanged")]
        self.assertRegex(reuse, r"if Result and \(RecoveryOperation = ''\) and \(PlanAction = 'reuse'\) and ChooseReuse then begin\s+LeaveUnchanged := True;")

    def test_silent_setup_leaves_interactive_plan_dialogs_to_interactive_runs(self):
        text = SCRIPT.read_text(encoding="utf-8")
        start = text.index("function NextButtonClick")
        page = text[start:text.index("\nend;", start)]
        self.assertLess(page.index("if WizardSilent then Exit;"), page.index("MsgBox("))
        start = text.index("function PrepareToInstall")
        prepare = text[start:text.index("\nend;", start)]
        self.assertRegex(prepare, r"if WizardSilent and \(RecoveryOperation = ''\) then begin\s+Usable := LoadPlan\(Text\);")

    def test_shortcut_probe_displays_the_same_waiting_page_until_both_checks_finish(self):
        source = SCRIPT.read_text(encoding="utf-8")
        page = source.split("function NextButtonClick", 1)[1].split("if CurPageID = DataPage.ID", 1)[0]
        self.assertIn("PlanProgressPage.Show;", page)
        self.assertIn("PlanProgressPage.Animate;", page)
        self.assertIn("PlanProgressPage.Hide;", page)
        self.assertLess(page.index("PlanProgressPage.Show;"), page.index("ProbeAlias(AliasFlags)"))
        self.assertLess(page.index("ProbeAlias('--auto-cli-alias"), page.index("PlanProgressPage.Hide;"))
        self.assertLess(page.index("PlanProgressPage.Hide;"), page.index("MsgBox("))
        self.assertRegex(page, r"finally\s+PlanProgressPage.Hide;")
    def test_finished_windows_wrappers_retire_recovery_after_finalization(self):
        text = SCRIPT.read_text(encoding="utf-8")
        start = text.index("procedure CurStepChanged")
        install = text[start:text.index("\nend;", start)]
        self.assertLess(install.index("DeliverResult"), install.index("RetireFinishedSetup("))
        self.assertLess(install.index("RetireFinishedSetup("), install.index("ShowCompletedSetupLeftovers("))
        start = text.index("procedure CurUninstallStepChanged")
        uninstall = text[start:text.index("\nend;", start)].split("if CurUninstallStep = usDone", 1)[1]
        self.assertLess(uninstall.index("'complete'"), uninstall.index("RetireFinishedSetup("))

    def test_windows_cleanup_starts_the_verified_image_in_its_protected_folder(self):
        source = SCRIPT.read_text(encoding="utf-8")
        cleanup = source.split("function RetireFinishedSetup", 1)[1].split("procedure ShowCompletedSetupLeftovers", 1)[0]
        self.assertIn("PinCleanupParents(Parent, ParentHandles)", cleanup)
        self.assertIn("Parent := ExpandConstant('{localappdata}')", cleanup)
        self.assertIn("RestrictToUser(Stage)", cleanup)
        self.assertIn("CopyFileW(Source, Helper, True)", cleanup)
        self.assertIn("OpenOwnedRelayWithSharing(Helper, False, False, 1)", cleanup)
        self.assertIn("ExecAndCaptureOutput(Helper, Arguments, Stage,", cleanup)
        self.assertLess(cleanup.index("RestrictToUser(Stage)"), cleanup.index("CopyFileW(Source, Helper, True)"))
        self.assertLess(cleanup.index("GetSHA256OfFile(Helper)"), cleanup.index("ExecAndCaptureOutput("))
        self.assertLess(cleanup.index("ewWaitUntilTerminated"), cleanup.index("DeleteFile(Helper)"))
        self.assertIn("RemoveDir(Stage)", cleanup)
        for caller, boundary in (
            ("procedure CurStepChanged", "if CurStep = ssPostInstall"),
            ("procedure CurUninstallStepChanged", "if CurUninstallStep = usDone"),
        ):
            with self.subTest(caller=caller):
                invocation = source.split(caller, 1)[1].split("\nend;", 1)[0]
                self.assertIn("RetireFinishedSetup(", invocation.split(boundary, 1)[1])

    def test_missing_private_cleanup_folder_preserves_the_completed_result(self):
        source = SCRIPT.read_text(encoding="utf-8")
        cleanup = source.split("function RetireFinishedSetup", 1)[1].split("procedure ShowCompletedSetupLeftovers", 1)[0]
        stage_failure = re.search(
            r"if not CreateDir\(Candidate\) then\s*RaiseException\('[^']+'\);",
            cleanup,
        )
        self.assertIsNotNone(stage_failure)
        self.assertLess(stage_failure.end(), cleanup.index("CopyFileW(Source, Helper, True)"))
        self.assertLess(cleanup.index("CopyFileW(Source, Helper, True)"), cleanup.index("ReleaseWrapperLease;"))
        self.assertLess(cleanup.index("ReleaseWrapperLease;"), cleanup.index("ExecAndCaptureOutput("))
        self.assertIn("Setup finished and kept the recovery files in ", cleanup)
        self.assertIn("Diagnostic := Text;", cleanup)
        self.assertNotRegex(cleanup, r"\b(?:FinalizationFailed|ResultUndelivered|FinalizationSucceeded)\s*:=")
        self.assertNotIn("ReportFailure(", cleanup)

    def test_finished_unix_wrappers_retire_after_publishing_result(self):
        finish = (ROOT / "installers/unix-finish.sh.in").read_text(encoding="utf-8")
        start = finish.index("finish_run()")
        trap = finish[start:finish.index("\n}", start)]
        self.assertLess(trap.index("publish_result"), trap.index("retire_finished_setup"))
        self.assertIn("--retire-finished-setup", finish)
        for path in ("linux/install.sh.in", "macos/Install AIRK.command.in"):
            with self.subTest(wrapper=path):
                text = (ROOT / "installers" / path).read_text(encoding="utf-8")
                self.assertIn("trap finish_run EXIT", text)
                self.assertIn("report_complete", text)

    def test_cli_final_cleanup_waits_for_receipt_check_and_delivery(self):
        cli = (ROOT / "crates/airkctl/src/uninstall.rs").read_text(encoding="utf-8")
        setup = (ROOT / "crates/airk-service/src/setup_role/mod.rs").read_text(encoding="utf-8")
        finish = cli.split("impl RemovalProcess", 1)[1].split("fn confirm_removal_receipt", 1)[0]
        self.assertIn("confirm_removal_receipt(", finish)
        self.assertNotIn("retire_finished_setup(", finish)
        delivery = (ROOT / "crates/airkctl/src/cli/private.rs").read_text(encoding="utf-8")
        report = delivery.split("fn report_uninstall(", 1)[1].split("fn record_error(", 1)[0]
        self.assertIn("result.retire(cx.io.stderr)", report)
        self.assertLess(report.index("json_line(cx, value)"), report.index("result.retire(cx.io.stderr)"))
        self.assertNotIn("after_native_removal(", setup)

    def test_records_use_setup_keep_selection_and_leave_the_current_owner_until_last(self):
        source = (ROOT / "crates/airk-service/src/setup_role/recovery_cleanup/records.rs").read_text(encoding="utf-8")
        self.assertIn("kept::newest_by_storage(", source)
        self.assertIn("retire_removal_operations(", source)
        self.assertLess(source.index("retire_removal_operations("), source.index("remove_private_at(&authority, transaction::ACTIVE_FILE"))

    def test_removal_kit_requires_settled_cli_proof_and_checks_owned_files(self):
        source = (ROOT / "crates/airk-service/src/setup_role/recovery_cleanup/records.rs").read_text(encoding="utf-8")
        self.assertIn("fn check_kit(", source)
        check = source.split("fn check_kit(", 1)[1].split("fn inventory_items(", 1)[0]
        self.assertIn('record.stage == Stage::Settled && record.operation.requested_by == "airkctl"', check)
        self.assertIn("let Target::Remove", check)
        self.assertIn("open_regular_file", check)
        self.assertIn("require_owned", check)

    def test_inner_unix_finish_never_retires_records(self):
        source = (ROOT / "crates/airk-service/src/setup_role/recovery_cleanup.rs").read_text(encoding="utf-8")
        sweep = source.split("fn sweep(", 1)[1].split("fn sweep_one(", 1)[0]
        self.assertRegex(sweep, r"if final_cleanup\s*&&\s*super::plan::purges")
        self.assertLess(sweep.index("if final_cleanup"), sweep.index("retire_records("))

    def test_failed_headless_run_drops_only_its_verified_image(self):
        source = SCRIPT.read_text(encoding="utf-8")
        relay = source.split("procedure RetireHeadlessRelay", 1)[1].split("function InitializeSetup", 1)[0]
        self.assertIn("OpenOwnedRelay", relay)
        self.assertIn("SameRelayObject(Image, ExpectedImage)", relay)
        self.assertIn("SameRelayObject(Root, ExpectedRoot)", relay)
        self.assertIn("RetireHeadlessRelay(Relay, HeadlessLog, Code = 0, RelayRoot, RelayImage);", source)
        self.assertIn("if not Succeeded then begin", relay)
        failure = relay.index("if not Succeeded then begin")
        self.assertLess(relay.index("RemoveOwnedRelayFile(Image)"), failure)
        self.assertLess(failure, relay.index("RemoveOwnedRelayFile(LogFile)"))
        self.assertIn("if ExternalLog and not RemoveOwnedRelayFile(Root)", relay[failure:])
        caller = source.split("function RetireFinishedSetup", 1)[1].split("procedure ShowCompletedSetupLeftovers", 1)[0]
        self.assertIn("ExpandConstant('{srcexe}')", caller)
        self.assertIn("SetCleanupEnvironment('AIRK_SETUP_RUNNING_RELAY', RelaySource)", caller)
        self.assertIn("if Succeeded then begin", relay)
        self.assertNotRegex(relay, r"\bDeleteFile\(")
        proof = source.split("function OpenOwnedRelay", 1)[1].split("function RemoveOwnedRelayFile", 1)[0]
        self.assertIn("$02200000", proof)
        self.assertIn("Info.Links = 1", proof)
        self.assertIn("OwnedByRelayUser(Handle)", proof)
        owner = source.split("function OwnedByRelayUser", 1)[1].split("function OpenOwnedRelay", 1)[0]
        self.assertIn("RelayTokenUser(Token, 1, User", owner)
        self.assertIn("RelayTokenUser(Token, 4, DefaultOwner", owner)
        self.assertIn("RelayEqualSid(Owner, User.SID) or RelayEqualSid(Owner, DefaultOwner.SID)", owner)

    def test_uninstall_paths_guard_setup_only_constants(self):
        source = (ROOT / "installers/windows/airk-service.iss").read_text(encoding="utf-8")
        pascal = source.split("[Code]", 1)[1]
        literals_or_comments = re.compile(r"'(?:''|[^'\n])*'|\{[^}]*\}|\(\*.*?\*\)|//[^\n]*", re.S)
        code = literals_or_comments.sub(lambda token: token[0] if token[0].startswith("'") else "", pascal)
        routines = {
            name.lower(): body
            for name, body in re.findall(
                r"^(?:function|procedure)\s+(\w+)\b((?:(?!^(?:function|procedure)\s).)*?^end;)",
                code,
                re.I | re.M | re.S,
            )
        }
        # Inno 6.7.1's NoUninstallConsts in Setup.MainFunc.pas.
        forbidden = re.compile(
            r"\bExpandConstant\s*\(\s*'\{(?:src|srcexe|userinfoname|userinfoorg|userinfoserial|hwnd|wizardhwnd)\}",
            re.I,
        )
        setup_relay = re.compile(
            r"^\s*if not IsUninstaller then RelaySource := ExpandConstant\('\{srcexe\}'\);$",
            re.I | re.M,
        )
        todo = ["initializeuninstall", "curuninstallstepchanged", "deinitializeuninstall"]
        seen = set()
        while todo:
            name = todo.pop()
            if name in seen:
                continue
            seen.add(name)
            body = setup_relay.sub("", routines[name])
            self.assertNotRegex(body, forbidden, f"setup-only constant reachable through {name}")
            calls = set(re.findall(r"\b\w+\b", literals_or_comments.sub("", body).lower()))
            todo.extend(calls & routines.keys() - seen)
        self.assertIn("retirefinishedsetup", seen)

    def test_windows_cleanup_collects_diagnostics_before_showing_one_notice(self):
        source = SCRIPT.read_text(encoding="utf-8")
        cleanup, display = source.split("function RetireFinishedSetup", 1)[1].split("procedure ShowCompletedSetupLeftovers", 1)
        display = display.split("function SetupCompletionFailure", 1)[0]
        self.assertNotIn("ShowSetupNotice", cleanup)
        self.assertIn("Diagnostic := Text", cleanup)
        self.assertIn("Diagnostic + Summary", display)
        native = (ROOT / "crates/airk-service/src/setup_role/recovery_cleanup.rs").read_text(encoding="utf-8")
        self.assertIn("The full list is available while this window is open.", native)

    def test_packaged_mac_bundle_inventory_is_shared_with_cleanup(self):
        source = (ROOT / "scripts/build-service-runtime.py").read_text(encoding="utf-8")
        cleanup = (ROOT / "crates/airk-service/src/setup_role/recovery_cleanup/names.rs").read_text(encoding="utf-8")
        self.assertIn('"installers/macos/bundle-files.txt"', source)
        self.assertIn('installers/macos/bundle-files.txt")', cleanup)
        manifest = (ROOT / "installers/macos/bundle-files.txt").read_text(encoding="utf-8")
        self.assertIn("Contents/Library/LaunchAgents/io.iokaio.airk.service.stable.plist", manifest)
        self.assertIn("Contents/Library/LaunchAgents/io.iokaio.airk.service.preview.plist", manifest)

    def test_finished_recovery_inventory_covers_wrapper_and_native_names(self):
        setup = ROOT / "crates/airk-service/src/setup_role"
        name_rules = (setup / "recovery_cleanup/names.rs").read_text(encoding="utf-8")
        cleanup = (setup / "recovery_cleanup.rs").read_text(encoding="utf-8")
        fields = (setup / "recovery.rs").read_text(encoding="utf-8")
        names = set(re.findall(r'"([^"\n]+)"', name_rules + cleanup))
        names.update(
            "recovery-" + field + ".txt"
            for field in re.findall(r'"([a-z-]+)" => Self::', fields)
        )
        windows = set(re.findall(
            r"(?:SetupPrivateFolder|PrivateFolder|ProbeFolder|"
            r"ExtractFileDir\((?:Operation|SetupOperation|Backup|SavedRequest)\))"
            r" \+ '\\([a-z][a-z0-9.-]*)",
            SCRIPT.read_text(encoding="utf-8"),
        ))
        windows = {name.rstrip(".") for name in windows} - {"airk-setup-", "recovery-"}
        unix = set()
        for path in ("unix-finish.sh.in", "linux/install.sh.in", "macos/Install AIRK.command.in"):
            shell = (ROOT / "installers" / path).read_text(encoding="utf-8")
            unix.update(re.findall(r"\$(?:work|folder)/([A-Za-z][A-Za-z0-9.-]*)", shell))
        unix -= {"operation-", "plan-"}
        native = set()
        for filename in ("in_place.rs", "leftovers.rs", "mod.rs", "reuse.rs", "recovery.rs"):
            text = (setup / filename).read_text(encoding="utf-8")
            constants = dict(re.findall(r'const (\w+): &str = "([^"]+)";', text))
            for token in re.findall(r'write_(?:scalar|owner_file)\(\s*folder,\s*("[^"]+"|[A-Z][A-Z_]+)\s*,', text):
                native.add(token.strip('"') if token.startswith('"') else constants[token])
        self.assertEqual((windows | unix | native) - names, set())

    def test_leftovers_use_a_scrollable_summary_and_reachable_ok(self):
        text = SCRIPT.read_text(encoding="utf-8")
        start = text.index("function ShowSetupNotice")
        dialog = text[start:text.index("\nend;", start)]
        self.assertIn("Form.BorderStyle := bsSizeable;", dialog)
        self.assertIn("Form.CenterOnShow := False;", dialog)
        self.assertIn("GetNoticeBounds(Info.Work, Form.Width, Form.Height", dialog)
        self.assertIn("Form.SetBounds(Left, Top, Width, Height);", dialog)
        self.assertIn("Memo.ReadOnly := True;", dialog)
        self.assertIn("Memo.ScrollBars := ssVertical;", dialog)
        self.assertIn("Memo.Text := Copy(Notice, 1, SetupNoticeTextLimit);", dialog)
        self.assertIn("if Reviewing then Memo.Text := Notice else", dialog)
        self.assertIn("OKButton.Anchors := [akRight, akBottom];", dialog)
        self.assertIn("OKButton.ModalResult := mrOk;", dialog)
        self.assertIn("ReportButton.Anchors := [akLeft, akBottom];", dialog)
        self.assertIn("ReportButton.OnClick := @OpenLeftoverReport;", dialog)
        self.assertNotIn("MsgBox(", dialog)
        start = text.index("procedure ShowSetupLeftovers")
        caller = text[start:text.index("\nend;", start)]
        self.assertIn(r"SummaryPath := Folder + '\leftovers-summary.txt';", caller)
        self.assertIn(r"ReportPath := Folder + '\leftovers.txt';", caller)
        self.assertIn("Summary := ReadSetupNotice(SummaryPath);", caller)
        self.assertIn("The AIRK leftover summary is unavailable.", caller)
        start = text.index("procedure CurStepChanged")
        post_install = text[start:text.index("\nend;", start)]
        self.assertRegex(post_install, r"if not WizardSilent then begin\s+try\s+ShowCompletedSetupLeftovers\(ReportOperation, NoticeFolder, CleanupDiagnostic\);")
        self.assertNotIn("MsgBox(FinalizationError", post_install)
        self.assertIn("if IsUninstaller then NoticeParent := GetDesktopWindow", dialog)
        self.assertNotIn("UninstallProgressForm", dialog)

    def test_partial_uninstall_error_describes_saved_removal(self):
        text = SCRIPT.read_text(encoding="utf-8")
        step = text[text.index("procedure CurUninstallStepChanged"):]
        self.assertIn("AIRK Service uninstall stopped partway.", step)
        self.assertNotIn("its files were preserved", step)
        self.assertIn("Start the AIRK uninstaller again to continue the saved removal.", step)

    def test_failed_unix_install_prints_the_placed_status_command(self):
        wrappers = (
            ("installers/linux/install.sh.in", "$program/bin/airk"),
            ("installers/macos/Install AIRK.command.in", "$program/$airkctl_relative"),
        )
        for path, cli in wrappers:
            with self.subTest(path=path):
                text = (ROOT / path).read_text(encoding="utf-8")
                failure = next(line for line in text.splitlines() if "AIRK Service files are installed, but setup did not complete" in line)
                self.assertIn(f'$(airk_shell_quote "{cli}") service status', failure)

    def test_unix_wrappers_display_the_native_summary_on_completion(self):
        for path in ("installers/linux/install.sh.in", "installers/macos/Install AIRK.command.in"):
            with self.subTest(path=path):
                text = (ROOT / path).read_text(encoding="utf-8")
                self.assertIn('cat "$1/leftovers-summary.txt" >&2', text)
                self.assertIn('if [ "$2" = true ] && [ ! -t 1 ]; then cat "$work/setup.out"; fi', text)
                self.assertIn('show_completion "$folder" "$completion_required"', text)
                self.assertIn('show_completion "${resume%/*}" "$completion_required"', text)

    def test_no_line_starts_with_a_preprocessor_hash_except_directives(self):
        # ISPP reads any line whose first non-blank character is `#` as a
        # directive, so a Pascal character code (#13#10) cannot start a line.
        text = SCRIPT.read_text(encoding="utf-8")
        bad = [number for number, line in enumerate(text.splitlines(), 1)
               if re.match(r"\s*#[0-9$]", line)]
        self.assertEqual(bad, [])

    def test_code_brace_comments_do_not_contain_braces(self):
        self.assertEqual(code_comment_problems(SCRIPT.read_text(encoding="utf-8")), [])

    def test_setup_operations_and_image_live_in_the_owner_private_folder(self):
        # {tmp} inherits the user's Temp ACL, which can grant other accounts
        # access (a sandbox group did); setup refuses such an operation file.
        text = SCRIPT.read_text(encoding="utf-8")
        self.assertIn("Result := SetupPrivateFolder + '\\airk-setup-' + Id;", text)
        self.assertIn("Result := SetupPrivateFolder + '\\airk-setup.exe';", text)
        self.assertNotIn("ExpandConstant('{tmp}\\airk-setup-'", text)
        restrict = re.search(r"icacls\.exe'\), '\"' \+ Folder \+\s+'\" /inheritance:r /grant:r ", text)
        self.assertIsNotNone(restrict)
        self.assertIn("or (Code <> 0) then", text)
        self.assertIn("RestrictToUser(PrivateFolder);", text)

    def test_default_locations_use_a_new_private_root(self):
        # Separate from the pre-split %LOCALAPPDATA%\AIRK root and created
        # private, so inherited grants to other accounts do not apply.
        text = SCRIPT.read_text(encoding="utf-8")
        self.assertIn("DefaultDirName={localappdata}\\AIRK Service\\program\n", text)
        self.assertIn("DefaultRootName = 'AIRK Service';", text)
        self.assertIn("GetPreviousData('DataRoot', DefaultRoot)", text)
        self.assertIn("GetPreviousData('CacheRoot', DefaultRoot)", text)
        self.assertNotIn("{localappdata}\\AIRK')", text)
        start = text.index("procedure PrepareDefaultRoot;")
        body = text[start:text.index("\nend;", start)]
        self.assertIn("RestrictToUser(DefaultRoot);", body)

    def test_an_old_extension_blocks_the_data_page_and_is_warned_about(self):
        # Setup's plan reports a running pre-split extension as a blocker;
        # the data page must not advance past it, and the page says to update
        # the extension or close VS Code first: an up-to-date extension releases
        # AIRK during setup (replacement notice, 1.8.30); an older one does not.
        text = SCRIPT.read_text(encoding="utf-8")
        self.assertIn("not PlanFlag('has-location-problems') and not PlanFlag('has-blockers')", text)
        self.assertIn("update the AIRK extension to {#AirkVersion} or later first, or close ' +\n    'VS Code.", text)

    def test_the_checks_catch_the_defects_they_name(self):
        self.assertEqual(code_comment_problems("[Code]\n{ below {tmp} and }\nbegin end;\n"), [2])
        self.assertEqual(code_comment_problems("[Code]\nx := '{'; { fine }\n// {a{b}\n"), [])



VISIBLE_FIXTURE = r"""
using System;
using System.Diagnostics;
using System.IO;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Web.Script.Serialization;

class VisibleFixture {
    [DllImport("kernel32.dll")] static extern uint GetCurrentThreadId();
    [DllImport("kernel32.dll")]
    static extern bool QueryInformationJobObject(IntPtr job, int informationClass, out uint flags,
                                                  uint size, out uint returned);

    static uint JobUiRestrictions() {
        uint flags, returned;
        if (!QueryInformationJobObject(IntPtr.Zero, 4, out flags, sizeof(uint), out returned))
            throw new Exception("cannot observe fixture job UI restrictions");
        return flags;
    }
    [DllImport("user32.dll")] static extern IntPtr GetThreadDesktop(uint id);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)]
    static extern bool GetUserObjectInformationW(IntPtr handle, int index, StringBuilder name,
                                                 int capacity, out int needed);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)]
    static extern IntPtr CreateWindowExW(uint extra, string kind, string title, uint style,
                                        int x, int y, int width, int height, IntPtr parent,
                                        IntPtr menu, IntPtr instance, IntPtr parameter);
    [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr window, IntPtr after, int x, int y,
                                                               int width, int height, uint flags);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] static extern bool DestroyWindow(IntPtr window);

    static string Desktop() {
        var name = new StringBuilder(256);
        int needed;
        if (!GetUserObjectInformationW(GetThreadDesktop(GetCurrentThreadId()), 2, name, 512, out needed))
            throw new Exception("cannot observe the fixture desktop");
        return name.ToString();
    }

    static int Main(string[] args) {
        try { return Dispatch(args); }
        catch (Exception error) { Console.Error.WriteLine(error.Message); return 90; }
    }

    static int Dispatch(string[] args) {
        if (args[0] == "--hold") {
            using (var stop = EventWaitHandle.OpenExisting(args[1]))
            using (var ready = EventWaitHandle.OpenExisting(args[1] + "-ready")) {
                File.WriteAllText(args[2], Desktop());
                ready.Set();
                return stop.WaitOne(30000) ? 0 : 92;
            }
        }
        if (args[0] == "--observe") {
            try {
                using (var process = Process.GetProcessById(Int32.Parse(args[1]))) {
                    return process.StartTime.ToFileTimeUtc().ToString() != args[2] || process.WaitForExit(500)
                        ? 0 : 93;
                }
            } catch (ArgumentException) { return 0; }
        }
        if (args[0] == "--release") {
            try {
                using (var stop = EventWaitHandle.OpenExisting(args[1])) { stop.Set(); }
            } catch (WaitHandleCannotBeOpenedException) { }
            return 0;
        }

        string report = Array.Find(args, value => value.StartsWith("/LOG=")).Substring(5);
        string[] probes = Directory.GetFiles(Path.GetDirectoryName(report), "AirkInstallerFixture-*.txt");
        string desktop = Desktop();
        // A mistaken launch on the input desktop must never display the test window.
        if (probes.Length != 1 || !desktop.StartsWith("AirkInstallerFixture-") ||
            File.ReadAllText(probes[0]) != desktop)
            return 94;
        IntPtr window = CreateWindowExW(0, "Static", "AIRK isolation test", 0x10CF0000,
                                       0, 0, 100, 80, IntPtr.Zero, IntPtr.Zero,
                                       IntPtr.Zero, IntPtr.Zero);
        if (window == IntPtr.Zero) return 95;
        try {
            // The launcher starts hidden. Explicitly show without activating,
            // and only after the thread proves the private desktop above.
            if (!SetWindowPos(window, IntPtr.Zero, 0, 0, 0, 0, 0x57)) return 97;
            string stopName = @"Local\" + Path.GetFileNameWithoutExtension(report);
            string childDesktop = report + ".child";
            var info = new ProcessStartInfo(Assembly.GetExecutingAssembly().Location,
                       "--hold \"" + stopName + "\" \"" + childDesktop + "\"");
            info.UseShellExecute = false;
            info.CreateNoWindow = true;
            using (var stop = new EventWaitHandle(false, EventResetMode.ManualReset, stopName))
            using (var ready = new EventWaitHandle(false, EventResetMode.ManualReset, stopName + "-ready"))
            using (var child = Process.Start(info)) {
                if (!ready.WaitOne(5000)) { stop.Set(); return 96; }
                var evidence = new {
                    desktop, childDesktop = File.ReadAllText(childDesktop),
                    visible = IsWindowVisible(window), switches = args,
                    uiRestrictions = JobUiRestrictions(),
                    pid = child.Id, started = child.StartTime.ToFileTimeUtc().ToString(),
                    stopName,
                };
                File.WriteAllText(report, new JavaScriptSerializer().Serialize(evidence));
                return 0;
            }
        } finally {
            DestroyWindow(window);
        }
    }
}
"""


class WindowsInstallerFixtureIsolation(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        spec = importlib.util.spec_from_file_location(
            "scripts._windows_installer_fixture", ROOT / "scripts/check-windows-installer-wrapper.py"
        )
        cls.harness = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(cls.harness)

    @unittest.skipUnless(sys.platform == "win32" and os.environ.get("AIRK_TEST_ISCC"),
                         "requires the pinned Windows fixture compiler")
    def test_notice_geometry_and_text_limits_in_compiled_pascal(self):
        iscc = Path(os.environ["AIRK_TEST_ISCC"]).resolve(strict=True)
        self.harness.inno_setup.compiler_identity(iscc)
        text = SCRIPT.read_text(encoding="utf-8")
        limits = "\n".join(line for line in text.splitlines() if re.match(r"  SetupNotice\w+Limit =", line))
        types = text[text.index("  TNoticeRect = record"):text.index("  TNoticeMonitorInfo = record")]
        helpers = text[text.index("function ReadSetupNotice"):text.index("procedure OpenLeftoverReport")]
        with tempfile.TemporaryDirectory() as directory, self.harness.private_desktop() as desktop:
            root = Path(directory)
            script = root / "notice-probe.iss"
            report = root / "result.txt"
            (root / "valid.txt").write_bytes("folder é\n".encode())
            (root / "oversized.txt").write_bytes(b"x" * 16385)
            (root / "wide.txt").write_bytes(b"x" * 8193)
            (root / "wrap.txt").write_bytes(b"\n" * 4097)
            script.write_text(f"""
[Setup]
AppName=AIRK inert notice probe
AppVersion=1
CreateAppDir=no
Uninstallable=no
CreateUninstallRegKey=no
PrivilegesRequired=lowest
OutputDir={root}
OutputBaseFilename=notice-probe
[Code]
const
{limits}
type
{types}
{helpers}
function InitializeSetup: Boolean;
var
  Work: TNoticeRect;
  Dpi, Left, Top, Width, Height: Integer;
begin
  Result := False;
  Work.Left := -1920;
  Work.Top := 48;
  Work.Right := -80;
  Work.Bottom := 1040;
  for Dpi := 4 to 7 do begin
    GetNoticeBounds(Work, 480 * Dpi div 4 + 32, 300 * Dpi div 4 + 64,
      Left, Top, Width, Height);
    if (Left < Work.Left) or (Top < Work.Top) or (Left + Width > Work.Right) or
      (Top + Height > Work.Bottom) or (Width < 300 * Dpi div 4 + 32) or
      (Height < 140 * Dpi div 4 + 64) then Exit;
  end;
  GetNoticeBounds(Work, 5000, 5000, Left, Top, Width, Height);
  if (Left <> -1920) or (Top <> 48) or (Width <> 1840) or (Height <> 992) then Exit;

  if ReadSetupNotice('{root}\\valid.txt') <> 'folder é' + #13#10 then Exit;
  if ReadSetupNotice('{root}\\oversized.txt') <> '' then Exit;
  if ReadSetupNotice('{root}\\wide.txt') <> '' then Exit;
  if ReadSetupNotice('{root}\\wrap.txt') <> '' then Exit;
  if ReadSetupNotice('{root}\\missing.txt') <> '' then Exit;
  SaveStringToFile('{report}', 'passed', False);
end;
""", encoding="utf-8-sig")
            compiled = subprocess.run([iscc, "/Qp", script], capture_output=True, timeout=60)
            self.assertEqual(compiled.returncode, 0, (compiled.stdout + compiled.stderr).decode(errors="replace"))
            image = root / "notice-probe.exe"
            environment = {**os.environ, "TEMP": str(root), "TMP": str(root)}
            command = self.harness.fixture_command(root, image, [])
            result = self.harness.run_on_desktop(command, desktop, root, 20, environment)
            self.assertNotEqual(result.returncode, 0, "probe should stop before setup")
            self.assertTrue(report.is_file(), "compiled geometry or text check failed")
            self.assertEqual(report.read_text(encoding="utf-8"), "passed")

    @unittest.skipUnless(sys.platform == "win32" and os.environ.get("AIRK_TEST_ISCC"),
                         "requires the pinned Windows fixture compiler")
    def test_compiled_recovery_scan_and_registry_only_matching(self):
        import hashlib

        iscc = Path(os.environ["AIRK_TEST_ISCC"]).resolve(strict=True)
        self.harness.inno_setup.compiler_identity(iscc)
        text = SCRIPT.read_text(encoding="utf-8")
        scan = text[text.index("function IsRecoveryFolder"):text.index("{ Uninstall cannot extract")]
        scan = (scan.replace("ExpandConstant('{param:AIRKOPERATION|}')", "OperationParameter")
                    .replace("ExpandConstant('{param:AIRKRECOVERYIMAGE|}')", "ImageParameter")
                    .replace(r"ExpandConstant('{app}\service\airksvc.exe')", r"FixtureProgram + '\service\airksvc.exe'"))
        installed = text[text.index("function InstalledBinary"):text.index("{ Recognize the compact native hook report")]
        installed = installed.replace(r"ExpandConstant('{app}\' + Relative)", r"FixtureProgram + '\' + Relative")
        get_attr = text[text.index("function GetFileAttributesW"):text.index("function ReadScalar")]
        missing = get_attr + "\n" + text[text.index("function DefinitelyMissing"):text.index("procedure ReadRetiredRegistration")]
        registration = text[text.index("function RetiredRegistrationMatches"):text.index("function DriveConnected")]
        registration = registration.replace("RegQueryStringValue(HKCU, AppKey, ", "ProbeValue(")
        registration = registration.replace("RegGetSubkeyNames(HKCU, AppKey, Subkeys)", "ProbeSubkeys(Subkeys)")
        registration = registration.replace("ExpandConstant('{app}')", "FixtureProgram")
        with tempfile.TemporaryDirectory() as directory, self.harness.private_desktop() as desktop:
            root = Path(directory)
            script = root / "recovery-probe.iss"
            report = root / "result.txt"
            refusals = root / "refusals.txt"
            program = root / "program"
            program.mkdir()
            uninstaller = program / "unins000.exe"
            installed_image = program / "service/airksvc.exe"
            installed_image.parent.mkdir()
            installed_image.write_bytes(b"verified image bytes")
            outer = root / ("airk-setup-recovery-" + "1" * 32)
            operation = outer / ("airk-setup-" + "2" * 32)
            operation.mkdir(parents=True)
            service = outer / "airk-setup.exe"
            inventory = operation / "payload-inventory.json"
            service.write_bytes(b"verified image bytes")
            inventory.write_bytes(b"verified inventory bytes")
            scan = scan.replace("ExpandConstant('{localappdata}')", "FixtureRoot")
            scan = scan.replace("{#AirkVersion}", "1.2.3")
            for placeholder, path in (("{#AirkBinarySHA}", service), ("{#AirkInventorySHA}", inventory)):
                scan = scan.replace(placeholder, hashlib.sha256(path.read_bytes()).hexdigest())
            script.write_text(f"""
[Setup]
AppName=AIRK inert recovery probe
AppVersion=1
CreateAppDir=no
Uninstallable=no
CreateUninstallRegKey=no
PrivilegesRequired=lowest
OutputDir={root}
OutputBaseFilename=recovery-probe
[Code]
const
  FixtureRoot = '{root}';
  FixtureProgram = '{program}';
var
  RetiredRegistrationProgram, RetiredUninstaller, RetainedUninstallInventory, Command: String;
  OperationParameter, ImageParameter: String;
  HasSubkey: Boolean;

function ProbeValue(const Name: String; var Value: String): Boolean;
begin
  Result := True;
  if Name = 'Inno Setup: App Path' then Value := FixtureProgram
  else if Name = 'UninstallString' then Value := Command
  else if Name = 'QuietUninstallString' then Value := Command + ' /SILENT'
  else Result := False;
end;

function ProbeSubkeys(var Subkeys: TArrayOfString): Boolean;
begin
  if HasSubkey then SetArrayLength(Subkeys, 1) else SetArrayLength(Subkeys, 0);
  Result := True;
end;

{missing}
{installed}
{scan}
{registration}

function SourceRefusal: String;
var
  Source: String;
begin
  Result := '';
  try
    Source := UninstallSourceImage;
  except
    Result := GetExceptionMessage;
  end;
end;

function SourceRefused: Boolean;
begin
  Result := SourceRefusal <> '';
end;

{{ The installed image is there, and another program has it open. }}
function InUseAsksToTryAgain: Boolean;
var
  Held: TFileStream;
  Text, First, Last: String;
begin
  First := 'AIRK was not removed and nothing was changed. AIRK could not read this program file: {installed_image} (';
  Last := '). Close any program using the file and check that you can read it. Then try removing AIRK again.';
  Held := TFileStream.Create('{installed_image}', fmOpenRead or fmShareExclusive);
  try
    Text := SourceRefusal;
  finally
    Held.Free;
  end;
  SaveStringToFile('{refusals}', Utf8Encode(Text + #10), True);
  Result := (Copy(Text, 1, Length(First)) = First) and (Length(Text) > Length(First) + Length(Last)) and
    (Copy(Text, Length(Text) - Length(Last) + 1, Length(Last)) = Last);
end;

function DamageAsksToRepair: Boolean;
var
  Text: String;
begin
  Text := SourceRefusal;
  SaveStringToFile('{refusals}', Utf8Encode(Text + #10), True);
  Result := Text = 'AIRK was not removed and nothing was changed. This program file is missing or changed: {installed_image}' +
    '. Repair AIRK first, then uninstall it again. To repair it, run the AIRK 1.2.3 installer and choose Repair. ' +
    'If the file is still there, move it to another folder before the repair.';
end;

function InitializeSetup: Boolean;
begin
  Result := False;
  OperationParameter := 'saved-request';
  if UninstallSourceImage <> '{installed_image}' then Exit;
  ImageParameter := '{service}';
  if UninstallSourceImage <> '{service}' then Exit;
  OperationParameter := '';
  if UninstallSourceImage <> '{installed_image}' then Exit;
  if not InUseAsksToTryAgain then Exit;
  if not SaveStringToFile('{installed_image}', 'changed', False) then Exit;
  if not InUseAsksToTryAgain then Exit;
  if not DamageAsksToRepair then Exit;
  OperationParameter := 'saved-request';
  ImageParameter := '';
  if not SourceRefused then Exit;
  if not DeleteFile('{installed_image}') then Exit;
  if not SourceRefused then Exit;
  OperationParameter := '';
  if UninstallSourceImage <> '{service}' then Exit;
  if RetainedUninstallInventory <> '{inventory}' then Exit;
  if not SaveStringToFile('{service}', 'changed', False) then Exit;
  if FindRetainedUninstallSource <> '' then Exit;
  if not DamageAsksToRepair then Exit;
  OperationParameter := 'saved-request';
  ImageParameter := '{service}';
  if not SourceRefused then Exit;

  Command := '"{uninstaller}"';
  if RetiredRegistrationMatches then Exit;
  RetiredRegistrationProgram := FixtureProgram;
  if not RetiredRegistrationMatches then Exit;
  HasSubkey := True;
  if RetiredRegistrationMatches then Exit;
  HasSubkey := False;
  if not SaveStringToFile('{uninstaller}', 'foreign', False) then Exit;
  if RetiredRegistrationMatches then Exit;
  SaveStringToFile('{report}', 'passed', False);
end;
""", encoding="utf-8-sig")
            compiled = subprocess.run([iscc, "/Qp", script], capture_output=True, timeout=60)
            self.assertEqual(compiled.returncode, 0, (compiled.stdout + compiled.stderr).decode(errors="replace"))
            image = root / "recovery-probe.exe"
            environment = {**os.environ, "TEMP": str(root), "TMP": str(root)}
            command = self.harness.fixture_command(root, image, [])
            result = self.harness.run_on_desktop(command, desktop, root, 20, environment)
            self.assertNotEqual(result.returncode, 0, "probe should stop before setup")
            self.assertTrue(report.is_file(), "compiled recovery or registration check failed: "
                            + (refusals.read_text(encoding="utf-8") if refusals.is_file() else "no refusal"))
            self.assertEqual(report.read_text(encoding="utf-8"), "passed")

    @unittest.skipUnless(sys.platform == "win32" and os.environ.get("AIRK_TEST_ISCC"),
                         "requires the pinned Windows fixture compiler")
    def test_compiled_cancelled_removal_cleanup_and_powershell_command(self):
        iscc = Path(os.environ["AIRK_TEST_ISCC"]).resolve(strict=True)
        self.harness.inno_setup.compiler_identity(iscc)
        text = SCRIPT.read_text(encoding="utf-8")
        helpers = text[text.index("function PowerShellLiteral"):text.index("procedure CurUninstallStepChanged")]
        types = text[text.index("  TRelayTokenUser = record"):text.index("procedure GetSystemTimeAsFileTime")]
        handles = text[text.index("function CloseHandle"):text.index("function MoveFileW")]
        copy = text[text.index("function CopyFileW"):text.index("procedure ExitProcess")]
        relay = text[text.index("function RelayCurrentProcess"):text.index("function RelayIdentity")]
        relay += text[text.index("function SameRelayObject"):text.index("procedure RetireHeadlessRelay")]
        hold = "PrivateFolderHold := CreateFileW(PrivateFolder, $00020081, 3, 0, 3, $02200000, 0);"
        self.assertIn(hold, text)
        with tempfile.TemporaryDirectory() as directory, self.harness.private_desktop() as desktop:
            root = Path(directory)
            original = root / ("airk-setup-recovery-" + "0" * 32)
            original.mkdir()
            for name in ("airk-setup.exe", "operation.json", "payload-inventory.json"):
                (original / name).write_bytes(b"fixture")
            cases = ("intact", "partial", "unknown", "linked", "replaced", "same bytes", "changed",
                     "junction", "new folder", "stream", "changed stream", "folder stream", "own folder stream",
                     "unproven", "another folder", "long path")
            folders = {case: root / f"airk-setup-recovery-{index:032x}" for index, case in enumerate(cases, 1)}
            # Windows limits a folder's path to 247 characters and a file's to 259.
            deep = root
            while len(str(deep)) < 140:
                deep /= "d" * 6
            deep.mkdir(parents=True, exist_ok=True)
            folders["long path"] = deep / ("airk-setup-recovery-" + "f" * 32)
            report = root / "result.txt"
            script = root / "cancel-probe.iss"
            script.write_text(f"""
[Setup]
AppName=AIRK inert cancellation probe
AppVersion=1
CreateAppDir=no
Uninstallable=no
CreateUninstallRegKey=no
PrivilegesRequired=lowest
OutputDir={root}
OutputBaseFilename=cancel-probe
[Code]
type
{types}
var
  PrivateFolder: String;
  PrivateFolderMade: Boolean;
  PrivateFolderHold: THandle;
  OwnEntries: array of TOwnEntry;
{handles}
{copy}
function CreateHardLinkW(Link, Existing: String; Security: THandle): Boolean;
  external 'CreateHardLinkW@kernel32.dll stdcall';
{relay}
procedure ReleaseWrapperLease;
begin
end;
{helpers}
function Child: String;
begin
  Result := PrivateFolder + '\\airk-setup-' + StringOfChar('8', 32);
end;
procedure Make(const Path: String; Directory: Boolean);
begin
  if Directory then begin
    if not CreateDir(Path) then RaiseException('folder ' + Path);
  end else if not CopyFileW('{original}\\operation.json', LongPath(Path), True) then
    RaiseException('file ' + Path);
  RecordOwnEntry(Path, Directory);
end;
procedure Start(const Folder: String);
begin
  PrivateFolder := Folder;
  if not CreateDir(PrivateFolder) then RaiseException('folder ' + PrivateFolder);
  PrivateFolderMade := True;
  {hold}
  if RenameFile(PrivateFolder, PrivateFolder + '-moved') then RaiseException('the folder was not held');
  Make(PrivateFolder + '\\airk-setup.exe', False);
  Make(Child, True);
end;
procedure Complete;
begin
  Make(Child + '\\operation.json', False);
  Make(Child + '\\payload-inventory.json', False);
  Make(PrivateFolder + '\\recovery-projection', True);
  Make(PrivateFolder + '\\recovery-projection\\operation-request.json', False);
end;
procedure Foreign(const Path: String);
begin
  if not SaveStringToFile(Path, 'not from AIRK', False) then RaiseException('foreign ' + Path);
end;
procedure Finish(const Name: String);
var
  Refusal: String;
begin
  Refusal := DiscardRefusedUninstall('Close VS Code first.');
  StringChangeEx(Refusal, PrivateFolder, '<folder>', True);
  SaveStringToFile('{report}', Utf8Encode(Name + '|' + Refusal + #13#10), True);
end;
function InitializeSetup: Boolean;
var
  Code: Integer;
begin
  Result := False;
  Start('{folders["intact"]}'); Complete; Finish('intact');
  Start('{folders["partial"]}'); Finish('partial');

  Start('{folders["unknown"]}'); Complete;
  Foreign(PrivateFolder + '\\notes.txt');
  Foreign(Child + '\\recovery-kind.txt');
  if not CreateDir(PrivateFolder + '\\mine') then Exit;
  Finish('unknown');

  Start('{folders["linked"]}'); Complete;
  if not CreateHardLinkW(PrivateFolder + '\\second', Child + '\\operation.json', 0) then Exit;
  if not DeleteFile(Child + '\\payload-inventory.json') then Exit;
  if not CreateHardLinkW(Child + '\\payload-inventory.json', '{original}\\payload-inventory.json', 0) then Exit;
  Finish('linked');

  Start('{folders["replaced"]}'); Complete;
  if not DeleteFile(Child + '\\operation.json') then Exit;
  Foreign(Child + '\\operation.json');
  Finish('replaced');

  Start('{folders["same bytes"]}'); Complete;
  if not RenameFile(Child + '\\operation.json', '{root}\\first') then Exit;
  if not CopyFileW('{original}\\operation.json', Child + '\\operation.json', True) then Exit;
  Finish('same bytes');

  Start('{folders["changed"]}'); Complete;
  if not SaveStringToFile(Child + '\\operation.json', 'altered', False) then Exit;
  Finish('changed');

  Start('{folders["junction"]}'); Complete;
  if not RenameFile(Child, '{root}\\moved') then Exit;
  if not Exec(ExpandConstant('{{cmd}}'), '/d /c mklink /J "' + Child + '" "{original}"', '', SW_HIDE,
    ewWaitUntilTerminated, Code) or (Code <> 0) then Exit;
  Finish('junction');

  Start('{folders["new folder"]}');
  if not RenameFile(Child, '{root}\\emptied') or not CreateDir(Child) then Exit;
  Finish('new folder');

  Start('{folders["stream"]}'); Complete;
  Foreign(Child + '\\operation.json:note');
  Finish('stream');

  Start('{folders["changed stream"]}'); Complete;
  Foreign(Child + '\\operation.json:note');
  RecordOwnEntry(Child + '\\operation.json', False);
  if not SaveStringToFile(Child + '\\operation.json:note', 'NOT FROM AIRK', False) then Exit;
  Finish('changed stream');

  Start('{folders["folder stream"]}'); Complete;
  Foreign(Child + ':note');
  Finish('folder stream');

  Start('{folders["own folder stream"]}'); Complete;
  Foreign(PrivateFolder + ':note');
  // Without an answer, and when the streams do not fit, nothing is clean.
  if HasNoOtherStream(0, True) or HasNoOtherStream(0, False) then Exit;
  Foreign(LongPath(PrivateFolder + ':' + StringOfChar('a', 200)));
  Foreign(LongPath(PrivateFolder + ':' + StringOfChar('b', 200)));
  if HasNoOtherStream(PrivateFolderHold, True) then Exit;
  Finish('own folder stream');

  Start('{folders["unproven"]}'); Complete;
  ReleasePrivateFolderHold;
  Finish('unproven');

  Start('{folders["another folder"]}-made'); Complete;
  PrivateFolder := '{folders["another folder"]}';
  if not CreateDir(PrivateFolder) then Exit;
  Foreign(PrivateFolder + '\\airk-setup.exe');
  Finish('another folder');

  Start('{folders["long path"]}');
  Make(Child + '\\installed-location-program.txt', False);
  Finish('long path');

  Start('{root}\\named');
  Foreign(PrivateFolder + '\\notes.txt');
  if Pos('AIRK was not removed and nothing was changed. AIRK could not prepare the removal. AIRK could not identify',
    DiscardRefusedUninstall('See ' + PrivateFolder + '\\error.txt.')) <> 1 then Exit;
  SaveStringToFile('{report}', Utf8Encode(UninstallRecoveryCommand('C:\\room' + #39 + 's\\unins000.exe',
    'C:\\left' + #8216 + #8217 + 'hand\\operation.json',
    'C:\\image' + #8218 + #8219 + 'path\\airk-setup.exe')), True);
end;
""", encoding="utf-8-sig")
            compiled = subprocess.run([iscc, "/Qp", script], capture_output=True, timeout=60)
            self.assertEqual(compiled.returncode, 0, (compiled.stdout + compiled.stderr).decode(errors="replace"))
            image = root / "cancel-probe.exe"
            log = root / "probe.log"
            command = self.harness.fixture_command(root, image, [f"/LOG={log}"])
            environment = {**os.environ, "TEMP": str(root), "TMP": str(root)}
            result = self.harness.run_on_desktop(command, desktop, root, 20, environment)
            self.assertNotEqual(result.returncode, 0, "probe should stop before setup")
            *lines, recovery = report.read_text(encoding="utf-8").splitlines()
            self.assertEqual(
                recovery,
                r"& 'C:\room''s\unins000.exe' /VERYSILENT /SUPPRESSMSGBOXES /NORESTART"
                r" '/AIRKOPERATION=C:\left‘‘’’hand\operation.json'"
                r" '/AIRKRECOVERYIMAGE=C:\image‚‚‛‛path\airk-setup.exe'",
            )
            kept = ("Close VS Code first. AIRK could not identify or delete everything in its temporary folder "
                    "<folder>, so it kept the folder. Check what is in it before you delete it.")
            unproven = ("Close VS Code first. AIRK could not confirm that the folder <folder> is its own temporary "
                        "folder, so it did not delete it. Do not delete it unless you know what is in it.")
            gone = "Close VS Code first."
            self.assertEqual(dict(line.split("|") for line in lines), {
                "intact": gone, "partial": gone, "long path": gone,
                "unproven": unproven, "another folder": unproven,
                **{case: kept for case in ("unknown", "linked", "replaced", "same bytes", "changed", "junction",
                                         "new folder", "stream", "changed stream", "folder stream",
                                         "own folder stream")},
            })

            def remaining(folder):
                return {path.relative_to(folder).as_posix(): path.read_bytes()
                        for path in folder.rglob("*") if path.is_file()}

            child, own, foreign = "airk-setup-" + "8" * 32, b"fixture", b"not from AIRK"
            for case in ("intact", "partial", "long path"):
                self.assertFalse(folders[case].exists(), case)
            self.assertEqual({case: remaining(folders[case]) for case in cases[2:7]}, {
                "unknown": {"notes.txt": foreign, f"{child}/recovery-kind.txt": foreign},
                "linked": {"second": own, f"{child}/operation.json": own, f"{child}/payload-inventory.json": own},
                "replaced": {f"{child}/operation.json": foreign},
                "same bytes": {f"{child}/operation.json": own},
                "changed": {f"{child}/operation.json": b"altered"},
            })
            self.assertTrue((folders["unknown"] / "mine").is_dir())
            self.assertTrue((folders["new folder"] / child).is_dir())
            self.assertEqual(len(remaining(original)), 3, "a deletion followed the junction")
            self.assertEqual(remaining(root / "moved"), {"operation.json": own, "payload-inventory.json": own})
            self.assertEqual({case: Path(f"{folders[case] / owner}:note").read_bytes() for case, owner in (
                ("stream", f"{child}/operation.json"), ("changed stream", f"{child}/operation.json"),
                ("folder stream", child), ("own folder stream", ""))},
                {"stream": foreign, "changed stream": foreign.upper(), "folder stream": foreign,
                 "own folder stream": foreign})
            self.assertEqual([path.name for path in folders["folder stream"].iterdir()], [child])
            self.assertEqual(list(folders["own folder stream"].iterdir()), [])
            self.assertEqual(len(remaining(folders["unproven"])), 4)
            self.assertEqual(remaining(folders["another folder"]), {"airk-setup.exe": foreign})

    @unittest.skipUnless(sys.platform == "win32" and os.environ.get("AIRK_TEST_ISCC"),
                         "requires the pinned Windows fixture compiler")
    def test_compiled_cleanup_staging_refusal_keeps_the_success(self):
        iscc = Path(os.environ["AIRK_TEST_ISCC"]).resolve(strict=True)
        self.harness.inno_setup.compiler_identity(iscc)
        text = SCRIPT.read_text(encoding="utf-8")

        def routines(first, following):
            return text[text.index(first):text.index(following, text.index(first))]

        types = routines("  TRelayTokenUser = record", "procedure GetSystemTimeAsFileTime")
        declarations = routines("function CloseHandle", "function MoveFileW")
        files = routines("function CopyFileW", "procedure ExitProcess")
        security = routines("function RelayCurrentProcess", "function RemoveOwnedRelayFile")
        restrict = routines("procedure RestrictToUser", "// The setup temporary folder")
        cleanup = routines("type\n  TCleanupHandles", "procedure ShowCompletedSetupLeftovers")
        cleanup = cleanup.replace("ExpandConstant('{localappdata}')", "FixtureRoot")
        cleanup = cleanup.replace("AddBackslash(Parent) + 'airk-setup-cleanup-' + NewOperationId",
                                  "FixtureStage")
        cleanup = cleanup.replace("ExecAndCaptureOutput(", "ObserveLaunch(")

        with tempfile.TemporaryDirectory() as directory, self.harness.private_desktop() as desktop:
            root = Path(directory)
            recovery = root / "recovery"
            request = recovery / "operation" / "operation-request.json"
            request.parent.mkdir(parents=True)
            request.write_bytes(b"untouched fake request")
            image = recovery / "airk-setup.exe"
            shutil.copyfile(Path(os.environ["SystemRoot"]) / "System32/whoami.exe", image)
            digest = hashlib.sha256(image.read_bytes()).hexdigest()
            blocked = root / "blocked"
            blocked.write_text("occupied", encoding="utf-8")
            allowed = root / "staging"
            script = root / "cleanup-stage-probe.iss"
            report = root / "result.txt"
            script.write_text(f"""
#define AirkBinarySHA "{digest}"
[Setup]
AppName=AIRK inert cleanup staging probe
AppVersion=1
CreateAppDir=no
Uninstallable=no
CreateUninstallRegKey=no
PrivilegesRequired=lowest
OutputDir={root}
OutputBaseFilename=cleanup-stage-probe
[Code]
const
  FixtureRoot = '{root}';
  SetupNoticeTextLimit = 8192;
type
{types}
var
  FixtureStage: String;
  Launches, Releases: Integer;
{declarations}
{files}
{security}
{restrict}
function SetupPrivateFolder: String;
begin
  Result := '{recovery}';
end;
function PrivateProjectionOperation(Operation: String): String;
begin
  RaiseException('unexpected projection');
end;
function QuoteArgument(Argument: String): String;
begin
  Result := '"' + Argument + '"';
end;
procedure ReleaseWrapperLease;
begin
  Releases := Releases + 1;
end;
function SetCleanupEnvironment(Name, Value: String): Boolean;
begin
  Result := True;
end;
function ParseFixtureDescriptor(Source: String; Revision: Cardinal; var Descriptor: THandle;
  var Size: Cardinal): Boolean;
  external 'ConvertStringSecurityDescriptorToSecurityDescriptorW@advapi32.dll stdcall';
function ReadFixtureOwner(Descriptor: THandle; var Owner: THandle; var Defaulted: Cardinal): Boolean;
  external 'GetSecurityDescriptorOwner@advapi32.dll stdcall';
function ReadFixtureDacl(Descriptor: THandle; var Present: Cardinal; var Dacl: THandle;
  var Defaulted: Cardinal): Boolean;
  external 'GetSecurityDescriptorDacl@advapi32.dll stdcall';
function ObserveLaunch(Helper, Arguments, WorkingFolder: String; Show: Integer;
  Wait: TExecWait; var Code: Integer; var Output: TExecOutput): Boolean;
begin
  Launches := Launches + 1;
  Result := False;
  if (WorkingFolder <> FixtureStage) or
    (Helper <> AddBackslash(FixtureStage) + 'airk-setup.exe') or
    (GetSHA256OfFile(Helper) <> '{digest}') or (Wait <> ewWaitUntilTerminated) then Exit;
  Result := ExecAndCaptureOutput(Helper, '', WorkingFolder, Show, Wait, Code, Output);
  if Result then Result := (Code = 0) and (GetArrayLength(Output.StdOut) > 0);
end;
{cleanup}
function ProbeDescriptor(Source: String; DirectParent, VolumeRoot: Boolean): Boolean;
var
  Token, Descriptor, Owner, Dacl: THandle;
  User: TRelayTokenUser;
  Written, Present, Defaulted: Cardinal;
begin
  Result := False;
  if not RelayOpenToken(RelayCurrentProcess, $0008, Token) then Exit;
  try
    if not RelayTokenUser(Token, 1, User, 100, Written) then Exit;
    if not ParseFixtureDescriptor(Source, 1, Descriptor, Written) then Exit;
    try
      if not ReadFixtureOwner(Descriptor, Owner, Defaulted) then Exit;
      if not ReadFixtureDacl(Descriptor, Present, Dacl, Defaulted) or (Present = 0) then Exit;
      Result := CleanupProtectedAcl(Dacl, Owner, User.SID, 0, DirectParent, VolumeRoot);
    finally
      RelayFree(Descriptor);
    end;
  finally
    CloseHandle(Token);
  end;
end;
function InitializeSetup: Boolean;
var
  Notice, Operation, Diagnostic, Modify: String;
begin
  Result := False;
  Modify := 'O:SYD:(A;OICI;0x001301BF;;;AU)(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)';
  if not ProbeDescriptor(Modify, False, True) or ProbeDescriptor(Modify, False, False) or
    ProbeDescriptor(Modify, True, True) or ProbeDescriptor('O:SYD:(A;OICI;FA;;;WD)', False, True) then begin
    Log('The volume root ACL boundary did not hold.');
    Exit;
  end;
  FixtureStage := '{blocked}';
  Notice := RetireFinishedSetup('{request}', Operation, Diagnostic);
  if (Notice <> '') or (Launches <> 0) or (Releases <> 0) or
    (Operation <> '{request}') or not FileExists('{request}') or
    (Pos('Setup finished and kept the recovery files in ', Diagnostic) <> 1) or
    (Pos('could not create its private cleanup program folder.', Diagnostic) = 0) then Exit;
  FixtureStage := '{allowed}';
  Notice := RetireFinishedSetup('{request}', Operation, Diagnostic);
  if (Launches <> 1) or (Releases <> 1) or (Diagnostic <> '') or
    DirExists(FixtureStage) then Exit;
  SaveStringToFile('{report}', 'passed', False);
end;
""", encoding="utf-8-sig")
            compiled = subprocess.run([iscc, "/Qp", script], capture_output=True, timeout=60)
            self.assertEqual(compiled.returncode, 0, (compiled.stdout + compiled.stderr).decode(errors="replace"))
            environment = {**os.environ, "TEMP": str(root), "TMP": str(root)}
            log = root / "probe.log"
            command = self.harness.fixture_command(root, root / "cleanup-stage-probe.exe", [f"/LOG={log}"])
            result = self.harness.run_on_desktop(command, desktop, root, 20, environment)
            detail = log.read_text(encoding="utf-8-sig", errors="replace") if log.is_file() else ""
            self.assertNotEqual(result.returncode, 0, detail)
            self.assertTrue(report.is_file(), detail)
            self.assertEqual(report.read_text(encoding="utf-8"), "passed", detail)
            self.assertEqual(request.read_bytes(), b"untouched fake request")
            self.assertEqual(blocked.read_text(encoding="utf-8"), "occupied")
            self.assertFalse(allowed.exists())

    def test_fresh_and_recovery_launches_require_silent_flags_and_refuse_ambient_paths(self):
        with tempfile.TemporaryDirectory() as directory:
            parent = Path(directory)
            scenario = parent / "fixture"
            scenario.mkdir()
            image = scenario / "fixture.exe"
            command = self.harness.fixture_command(scenario, image, [f"/DIR={scenario / 'program'}"])
            self.assertEqual(command[1:4], ["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"])
            outside = parent / "fixture-other" / "AIRK Service"
            for option in self.harness.PATH_ARGUMENTS:
                with self.subTest(option=option), mock.patch.object(Path, "lstat") as observe:
                    with self.assertRaisesRegex(ValueError, "outside its own root"):
                        self.harness.fixture_command(scenario, image, [f"/{option}={outside}"])
                    observe.assert_not_called()
            with self.assertRaisesRegex(ValueError, "unexpected"):
                self.harness.fixture_command(scenario, image, ["--silent"])
            with self.assertRaisesRegex(ValueError, "outside its own root"):
                self.harness.fixture_command(scenario, outside / "fixture.exe", [])

    def test_fixture_install_step_probes_preserve_optional_local_variables(self):
        header = "procedure CurStepChanged(CurStep: TSetupStep);\n"
        body = "begin\n  if CurStep = ssPostInstall then begin\n    Log('fixture');\n  end;\nend;\n"
        for previous in ("", "var\n  CleanupDiagnostic: String;\n"):
            with self.subTest(previous=previous):
                source = self.harness.add_hook_report_checks(header + previous + body)
                source = self.harness.add_install_step_probe(
                    source, "  PairEvent := 'fixture';\n", variables="  PairEvent: String;\n",
                )
                event = source.split(header, 1)[1]
                declarations = previous or "var\n"
                self.assertEqual(
                    event,
                    declarations + "  PairEvent: String;\nbegin\n"
                    "  PairEvent := 'fixture';\n"
                    "  if CurStep = ssInstall then CheckHookRemovalReports;\n" + body[len("begin\n"):],
                )
        for invalid in (body, header + "begin\nend;\n", header + body + header + body):
            with self.subTest(invalid=invalid):
                with self.assertRaisesRegex(ValueError, "fixture lost .*CurStepChanged"):
                    self.harness.add_hook_report_checks(invalid)

    def test_compiled_source_has_no_ambient_registry_or_default_location(self):
        with tempfile.TemporaryDirectory() as directory:
            scenario = Path(directory)
            source = self.harness.isolate_source(SCRIPT.read_text(encoding="utf-8"), scenario, "uninstall-resume")
            self.assertIn("CreateUninstallRegKey=no", source)
            self.assertIn("UsePreviousAppDir=no", source)
            self.assertIn("ChangesEnvironment=no", source)
            self.assertIn("DefaultDirName=" + str(scenario / "private"), source)
            program_path = scenario / "private/fixture-uninstall-app-path"
            self.assertIn(f"RegisteredProgram := ReadText('{program_path}');", source)
            self.assertIn("Result := (RegisteredProgram <> '') and", source)
            self.assertIn("CompareText(RemoveBackslashUnlessRoot(RegisteredProgram)", source)
            self.assertNotRegex(source, r"\b(?:HKCU|HKLM|GetPreviousData|SetPreviousData)\b")
            self.assertNotIn("1A421FBD-1C33-47AD-9770-AE490F2737CF", source)
            self.assertNotIn("{localappdata}", source.lower())
            self.assertNotIn("{userprograms}", source.lower())
            self.assertNotIn("[Run]", source)
            self.assertNotIn("WScript.Shell", source)
            self.assertNotIn("agents hooks remove-all --output json", source)
            self.assertIn("if CurStep = ssInstall then CheckHookRemovalReports;", source)
            self.assertIn("if HookRemovalComplete(1, Output) then", source)
            self.assertIn("Unrelated hook output accepted", source)

    def load_script(self, name):
        with mock.patch.object(sys, "path", [str(ROOT / "scripts"), *sys.path]):
            spec = importlib.util.spec_from_file_location("_fixture_" + Path(name).stem.replace("-", "_"),
                                                          ROOT / "scripts" / name)
            module = importlib.util.module_from_spec(spec)
            spec.loader.exec_module(module)
        return module

    @staticmethod
    def page_line(page, form=501):
        """A page event as Setup logs it. License is page 2, Ready 9, Preparing 10, the review 101."""
        numbers = [page, 100, form, form + 1, form + 2, form + 3, form + 4, 2, 10, 9, 101, form + 5, form + 6, form + 7]
        return "2026-12-28 10:00:00.000   fixture wizard page: " + " ".join(map(str, numbers)) + "\n"

    @contextlib.contextmanager
    def wizard_driver(self, *, case="", windows=(501,), observe=None):
        """Run the real driver against a stand-in for the Windows calls. Handles 5xx are children of 501."""
        with tempfile.TemporaryDirectory() as directory:
            work = Path(directory)
            (work / "private").mkdir()
            (work / "private/fixture-retry-case").write_text(case)
            attempts = work / "attempts.jsonl"
            attempts.touch()
            screen = SimpleNamespace(work=work, windows=set(windows), shown=set(), disabled=set(), clicks=[])

            def log(text):
                with (work / "setup.log").open("a", encoding="utf-8") as output:
                    output.write(text)

            def press(button, *_):
                screen.clicks.append(button)
                return True

            user = mock.MagicMock()
            user.EnumDesktopWindows.side_effect = lambda _, visit, __: [visit(item, 0) for item in screen.windows]
            user.IsChild.side_effect = lambda form, item: item // 100 == form // 100
            user.IsWindowVisible.side_effect = lambda item: item in screen.windows | screen.shown
            user.IsWindowEnabled.side_effect = lambda item: item not in screen.disabled
            user.PostMessageW.side_effect = press
            screen.log = log
            with mock.patch.object(ctypes, "WinDLL", create=True, return_value=user), \
                    mock.patch.object(ctypes, "WINFUNCTYPE", lambda *_: lambda visit: visit, create=True), \
                    self.harness.drive_retry_wizard(work, "private", attempts, observe_page=observe) as (drive, _):
                screen.drive = drive
                yield screen

    def test_wizard_driver_follows_setup_from_welcome_to_license(self):
        with self.wizard_driver() as screen:
            screen.drive()  # Setup has no log yet.
            screen.log(self.page_line(1))
            screen.drive()
            self.assertEqual(screen.clicks, [], "Welcome is reported but never shown")
            screen.shown, screen.disabled = {502, 504}, {502}
            license_page = self.page_line(2)
            screen.log(license_page[:-3])
            screen.drive()
            self.assertEqual(screen.clicks, [], "an unfinished event caused a click")
            screen.log(license_page[-3:])
            screen.drive()
            screen.drive()
            self.assertEqual(screen.clicks, [504], "the license must be accepted once")
            screen.disabled = set()
            screen.drive()
            screen.drive()
            self.assertEqual(screen.clicks, [504, 502])
            self.assertEqual((screen.work / "wizard-steps.txt").read_text().splitlines(), [
                "page=2 count=0 action='accept' checkpoint=''", "page=2 count=0 action='next' checkpoint=''",
            ])

    def test_wizard_driver_does_not_replace_a_damaged_event_with_an_older_page(self):
        prefix = "2026-12-28 10:00:01.000   fixture wizard page: "
        whole = self.page_line(9)
        for newest in ("", prefix + "9 100 501\n", whole.replace(" 502 ", " x "), whole[:-1] + " 1\n", prefix + "\n"):
            with self.subTest(newest=newest), self.wizard_driver() as screen:
                screen.shown = {502}
                screen.log(whole + newest)
                screen.drive()
                self.assertEqual(screen.clicks, [] if newest else [502])

    def test_wizard_driver_hands_over_matching_controls_and_drops_a_page_setup_left(self):
        seen = []

        def observe(event):
            seen.append(event)
            if event.page == 9:
                screen.log(self.page_line(10, form=701))

        with self.wizard_driver(windows=(501, 701), observe=observe) as screen:
            screen.shown = {502, 703}
            screen.log(self.page_line(9))
            screen.drive()
            self.assertEqual(screen.clicks, [], "a page that Setup had left caused a click")
            screen.log("2026-12-28 10:00:02.000   PrepareToInstall failed: fixture\n")
            screen.drive()
            self.assertEqual(screen.clicks, [703])
        self.assertEqual([(event.form, event.ready, event.disclosure, event.ready_memo, event.disclosure_memo,
                           event.acknowledgement) for event in seen],
                         [(501, 9, 101, 506, 507, 508), (701, 9, 101, 706, 707, 708)])

    def test_wizard_driver_answers_each_consent_dialog_once_from_its_own_event(self):
        first = "2026-12-28 10:00:03.000   fixture consent dialog: 601 602 603\n"
        with self.wizard_driver(case="setup-retry-expired", windows=(501, 601)) as screen:
            screen.shown, screen.disabled = {602, 603}, {501}
            screen.log(self.page_line(10) + first[:-2])
            screen.drive()
            self.assertEqual(screen.clicks, [], "an unfinished consent event caused a click")
            screen.log(first[-2:])
            screen.drive()
            screen.drive()
            self.assertEqual(screen.clicks, [603], "the first review is cancelled once")
            screen.windows, screen.shown = {501, 701}, {702, 703}
            screen.drive()
            self.assertEqual(screen.clicks, [603], "the first dialog's event answered the second")
            screen.log("2026-12-28 10:00:04.000   fixture consent dialog: 701 702 703\n")
            screen.drive()
            self.assertEqual(screen.clicks, [603, 702])
            self.assertEqual((screen.work / "retry-decisions.txt").read_text().splitlines(), ["cancel", "install"])

    def test_compiled_fixture_reports_page_controls_and_consent_in_the_setup_log(self):
        source = SCRIPT.read_text(encoding="utf-8")
        event = self.harness.track_retry_wizard(source).partition("procedure CurPageChanged")[2].partition("\nend;\n")[0]
        self.assertNotIn("SaveStringToFile", event)
        label, reported = event.rpartition("  Log('fixture wizard page:'")[1:]
        self.assertTrue(label and reported.endswith(");"), "the page event must be the last statement")
        self.assertEqual(dict(zip(self.harness.WizardPage._fields, re.findall(r"IntToStr\(([\w.\[\]]+)\)", reported),
                                  strict=True)), {
            "page": "CurPageID", "form": "WizardForm.Handle", "next_button": "WizardForm.NextButton.Handle",
            "back": "WizardForm.BackButton.Handle", "accept": "WizardForm.LicenseAcceptedRadio.Handle",
            "data_page": "DataPage.ID", "data_edit": "DataPage.Edits[0].Handle", "license_page": "wpLicense",
            "preparing": "wpPreparing", "ready": "wpReady", "ready_memo": "WizardForm.ReadyMemo.Handle",
            "disclosure": "DisclosurePage.ID", "disclosure_memo": "DisclosureMemo.Handle",
            "acknowledgement": "AcknowledgeBox.Handle",
        })
        consent = self.harness.track_retry_consent(source).partition("    if Reviewing then Log('fixture consent dialog:'")[2]
        reported, shown, _ = consent.partition("\n    if Reviewing then Result := Form.ShowModal = mrOk")
        self.assertTrue(shown and reported.endswith(");"))
        self.assertEqual(re.findall(r"IntToStr\(([\w.]+)\)", reported),
                         ["Form.Handle", "OKButton.Handle", "CancelButton.Handle"])

    def test_settings_preview_captures_only_the_review_page(self):
        preview = self.load_script("check-windows-settings-preview.py")

        def scenario(output, case, native_exit, path_failure, compiler, source, *, compile_only):
            self.assertEqual(source.read_text(encoding="utf-8").count("fixture wizard page:"), 1)
            (output / case).mkdir()

        def run_installer(*_, observe_page, **__):
            observe_page(self.harness.wizard_page(self.page_line(9)))
            screenshot.assert_not_called()
            observe_page(self.harness.wizard_page(self.page_line(101)))

        with tempfile.TemporaryDirectory() as directory, \
                mock.patch.dict(preview.WRAPPER, scenario=scenario, run_installer=run_installer), \
                mock.patch.object(preview, "screenshot") as screenshot:
            output = Path(directory)
            preview.capture(output, Path("ISCC.exe"), "missing", *preview.CASES["missing"])
            screenshot.assert_called_once_with(501, output / "missing.png")

    def test_settings_recovery_reads_each_review_from_the_controls_of_its_event(self):
        recovery = self.load_script("check-windows-settings-recovery.py")
        event = lambda *numbers: self.harness.wizard_page(self.page_line(*numbers))
        healthy = "Setup keeps its indexes, state, cache and logs."
        missing = ("The AIRK settings database is missing.\n"
                   "Setup keeps the earlier folders under these new names:")
        reviews = {(501, 507): healthy}

        def run_installer(work, image, *_, retry_wizard=None, observe_page=None):
            result = {"state": "complete", "action": "install"}
            if observe_page is not None:
                log = work / "setup.log"
                log.write_text(self.page_line(9), encoding="utf-8")
                self.assertIsNone(observe_page(event(101)))
                self.assertIsNone(observe_page(event(9)))
                log.write_text("PrepareToInstall failed: fixture\n" + self.page_line(9, 701), encoding="utf-8")
                reviews[501, 506] = missing
                self.assertIs(observe_page(event(9, 701)), False, "the old window answered for the new one")
                reviews[701, 706] = missing
                self.assertIsNone(observe_page(event(9, 701)))
                (work / "wizard-steps.txt").write_text(
                    "page=9 count=0 action='next'\npage=10 count=0 action='back'\npage=9 count=1 action='next'\n",
                    encoding="utf-8")
                result = {"state": "complete", "action": "repair",
                          "summary": "Setup kept the earlier folders under these new names:"}
            label = "fresh" if observe_page is None else "setup"
            (work / f"{label}.json").write_text(json.dumps(result), encoding="utf-8")
            return SimpleNamespace(returncode=0)

        wrapper = SimpleNamespace(
            STUB="", isolate_source=None, scenario=mock.Mock(), run_installer=run_installer,
            visible_wizard_control=lambda form, control: reviews.get((form, control)),
            wizard_page=self.harness.wizard_page,
        )
        with tempfile.TemporaryDirectory() as directory, mock.patch.object(recovery, "native") as native:
            output = Path(directory)
            notices = output / "window/uninstall-discover/program/notices"
            notices.mkdir(parents=True)
            (notices / "LICENSE").write_text("fixture", encoding="utf-8")
            recovery.run_case(wrapper, "interactive-missing", output, Path("ISCC.exe"), Path("test.exe"), output)
        self.assertEqual([call.kwargs["AIRK_TEST_COMPILED_SETTINGS_STEP"] for call in native.call_args_list],
                         ["first-index", "missing", "second-index"])

    @unittest.skipUnless(sys.platform == "win32", "requires a Windows desktop")
    def test_noninstaller_child_inherits_the_private_desktop(self):
        command = [sys.executable, "-B", "-c", self.harness.DESKTOP_PROBE]
        options = {"creationflags": subprocess.CREATE_NO_WINDOW, "text": True, "timeout": 10}
        before = subprocess.check_output(command, **options).strip()
        with tempfile.TemporaryDirectory() as directory, self.harness.private_desktop() as private:
            root = Path(directory)
            observed = root / "desktop.txt"
            self.assertNotEqual(before, private)
            environment = {**os.environ, "TEMP": str(root), "TMP": str(root)}
            child = self.harness.run_on_desktop([*command, observed], private, root, 10, environment)
            self.assertEqual(child.returncode, 0)
            self.assertEqual(observed.read_text(encoding="utf-8"), private)
        self.assertEqual(subprocess.check_output(command, **options).strip(), before)

    @unittest.skipUnless(sys.platform == "win32", "requires a Windows job")
    def test_private_job_waits_for_child_cleanup_after_outer_exit(self):
        grandchild = """
import ctypes
from ctypes import wintypes
from pathlib import Path
import sys

api = ctypes.WinDLL("kernel32")
api.OpenProcess.argtypes = [wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]
api.OpenProcess.restype = wintypes.HANDLE
api.WaitForSingleObject.argtypes = [wintypes.HANDLE, wintypes.DWORD]
api.WaitForSingleObject.restype = wintypes.DWORD
parent = api.OpenProcess(0x00100000, False, int(sys.argv[1]))
if not parent:
    raise RuntimeError("cannot observe the exact parent exit")
print("ready", flush=True)
if api.WaitForSingleObject(parent, 5000) != 0:
    raise RuntimeError("parent did not exit")
Path(sys.argv[2]).write_text("finalized", encoding="utf-8")
"""
        parent = """
import os
import subprocess
import sys

child = subprocess.Popen(
    [sys.executable, "-B", "-c", sys.argv[1], str(os.getpid()), sys.argv[2]], stdout=subprocess.PIPE
)
if child.stdout.readline().strip() != b"ready":
    raise RuntimeError("cleanup child did not start")
"""
        with tempfile.TemporaryDirectory() as directory, self.harness.private_desktop() as desktop:
            root = Path(directory)
            result_file = root / "cleanup-complete"
            result = self.harness.run_on_desktop(
                [sys.executable, "-B", "-c", parent, grandchild, result_file], desktop, root, 10,
            )
            self.assertEqual(result.returncode, 0)
            self.assertEqual(result_file.read_text(encoding="utf-8"), "finalized")

    def compile_visible_fixture(self, root):
        source = root / "visible-stub.cs"
        image = root / "visible-stub.exe"
        source.write_text(VISIBLE_FIXTURE, encoding="utf-8")
        result = subprocess.run(
            [self.harness.CSC, "/nologo", "/r:System.Web.Extensions.dll",
             "/target:exe", f"/out:{image}", source],
            capture_output=True, creationflags=subprocess.CREATE_NO_WINDOW, timeout=30,
        )
        self.assertEqual(result.returncode, 0, result.stdout.decode(errors="replace"))
        return image

    def assert_job_closes_visible_fixture(self, root, image):
        report = root / ("AirkIsolation-" + uuid.uuid4().hex + ".json")
        run_on_desktop = self.harness.run_on_desktop

        def short_fixture_deadline(command, desktop, cwd, timeout, environment=None):
            return run_on_desktop(command, desktop, cwd, 6 if command[0] == image else timeout, environment)

        def control(*args):
            # These two stub modes observe or signal the exact disposable
            # child. They have no UI path and never launch another process.
            return subprocess.run(
                [image, *args], capture_output=True, creationflags=subprocess.CREATE_NO_WINDOW, timeout=10,
            )

        evidence = None
        try:
            with mock.patch.object(self.harness, "run_on_desktop", side_effect=short_fixture_deadline):
                with self.assertRaises(subprocess.TimeoutExpired):
                    self.harness.run_installer(root, image, f"/LOG={report}")
            evidence = json.loads(report.read_bytes())
            desktop, = root.glob("AirkInstallerFixture-*.txt")
            self.assertEqual(evidence["desktop"], desktop.read_text(encoding="utf-8"))
            self.assertEqual(evidence["childDesktop"], evidence["desktop"])
            self.assertTrue(evidence["visible"])
            self.assertEqual(evidence["uiRestrictions"], 0xE9, "fixture job UI restrictions differ")
            self.assertEqual(evidence["switches"][:3], ["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"])
            self.assertEqual(
                control("--observe", str(evidence["pid"]), evidence["started"]).returncode,
                0, "fixture grandchild survived job close",
            )
        finally:
            if evidence is not None:
                self.assertEqual(control("--release", evidence["stopName"]).returncode, 0)
                self.assertEqual(control("--observe", str(evidence["pid"]), evidence["started"]).returncode, 0)

    @unittest.skipUnless(sys.platform == "win32", "requires a Windows desktop and job")
    def test_launcher_keeps_the_visible_stub_private_and_kills_the_grandchild(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            self.assert_job_closes_visible_fixture(root, self.compile_visible_fixture(root))

    @unittest.skipUnless(sys.platform == "win32", "requires a Windows desktop and job")
    def test_launcher_control_detects_missing_kill_on_close(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            image = self.compile_visible_fixture(root)
            with mock.patch.object(self.harness, "JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE", 0):
                with self.assertRaisesRegex(AssertionError, "fixture grandchild survived job close"):
                    self.assert_job_closes_visible_fixture(root, image)

    @unittest.skipUnless(sys.platform == "win32", "requires a Windows desktop and job")
    def test_launcher_control_detects_missing_job_ui_restrictions(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            image = self.compile_visible_fixture(root)
            with mock.patch.object(self.harness, "JOB_OBJECT_UI_RESTRICTIONS", 0):
                with self.assertRaisesRegex(AssertionError, "fixture job UI restrictions differ"):
                    self.assert_job_closes_visible_fixture(root, image)

    @unittest.skipUnless(sys.platform == "win32", "requires a Windows desktop")
    def test_launcher_control_refuses_when_private_desktop_is_removed(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            image = self.compile_visible_fixture(root)
            run_on_desktop = self.harness.run_on_desktop

            def remove_private_desktop(command, desktop, cwd, timeout, environment=None):
                # Only the harmless name probe may see the input desktop.
                self.assertNotEqual(command[0], image, "launcher admitted the fixture on the input desktop")
                return run_on_desktop(command, None, cwd, timeout, environment)

            with mock.patch.object(self.harness, "run_on_desktop", side_effect=remove_private_desktop):
                with self.assertRaisesRegex(RuntimeError, "did not enter the private fixture desktop"):
                    self.harness.run_installer(root, image, f"/LOG={root / 'unexpected.json'}")
            self.assertFalse((root / "unexpected.json").exists())

    @unittest.skipUnless(sys.platform == "win32", "requires the Windows fixture compiler")
    def test_inert_probe_cannot_detect_a_predecessor_in_another_scenario(self):
        with tempfile.TemporaryDirectory() as directory:
            parent = Path(directory)
            scenario = parent / "fixture"
            private = scenario / "private"
            outside = parent / "fixture-other"
            data = scenario / "data"
            for path in (private, outside, data):
                path.mkdir(parents=True)
            (outside / "old-index").write_text("predecessor index", encoding="utf-8")
            source = private / "probe.cs"
            image = private / "probe.exe"
            stub = self.harness.STUB
            for key, value in {
                "SCENARIO_ROOT": json.dumps(str(scenario)), "FIXTURE_ROOT": json.dumps(str(private)),
                "MARK_PLACED": "false", "FINAL_EXIT": "0", "SEAL_EXIT": "0", "MUTEX_NAME": "inert",
                "SAY_STARTER_ADVISORY": "false",
            }.items():
                stub = stub.replace(key, value)
            source.write_text(stub, encoding="utf-8")
            compiler = subprocess.run(
                [self.harness.CSC, "/nologo", "/r:System.Web.Extensions.dll",
                 "/target:exe", f"/out:{image}", source],
                capture_output=True, creationflags=subprocess.CREATE_NO_WINDOW, timeout=30,
            )
            self.assertEqual(compiler.returncode, 0, compiler.stdout.decode(errors="replace"))
            request = private / "operation.json"
            locations = {role: str(scenario / role) for role in ("program", "data", "state", "cache", "logs")}

            def probe():
                request.write_text(json.dumps({"operation_id": "fixture", "locations": locations}), encoding="utf-8")
                return subprocess.run(
                    [image, "__airk_role", "setup", "--operation", request, "--plan"],
                    capture_output=True, creationflags=subprocess.CREATE_NO_WINDOW, timeout=10,
                )

            locations["data"] = str(outside)
            self.assertNotEqual(probe().returncode, 0)
            self.assertFalse((private / "plan.json").exists())
            locations["data"] = str(data)
            self.assertEqual(probe().returncode, 0)
            self.assertEqual(json.loads((private / "plan.json").read_bytes())["blockers"], [])
            (data / "old-index").write_text("predecessor index", encoding="utf-8")
            self.assertEqual(probe().returncode, 0)
            self.assertRegex(json.loads((private / "plan.json").read_bytes())["blockers"][0],
                             "^clean_break_uninstall_required:")

    def test_orphaned_uninstall_entry_path_and_shortcut_recovery_contract(self):
        text = SCRIPT.read_text(encoding="utf-8")
        self.assertIn("function GetDriveTypeW", text)
        self.assertIn("function CreateFileW", text)
        self.assertIn("function DriveConnected(", text)
        self.assertIn("function DirectoryReadable(", text)
        self.assertIn("function PathDefinitelyMissingOnConnectedDrive(", text)
        self.assertIn("function OrphanedRegistrationMatches(", text)
        self.assertIn("function RemoveSinglePathEntry(", text)
        self.assertIn("procedure RemoveOrphanUserPath(", text)
        self.assertIn("function MatchesManagementShortcut(", text)
        self.assertIn("procedure RetireOrphanManagementShortcut(", text)
        self.assertIn("procedure RetireOrphanRegistration(", text)
        self.assertIn("function RegisteredUninstallerPresent", text)

        # DirectoryReadable must handle both regular directories (FindFirst/FindClose)
        # and empty openable drive roots (CreateFileW with FILE_LIST_DIRECTORY).
        dir_readable = text[
            text.index("function DirectoryReadable(") : text.index(
                "function PathDefinitelyMissingOnConnectedDrive("
            )
        ]
        self.assertIn("FindFirst(", dir_readable)
        self.assertIn("FindClose(", dir_readable)
        self.assertIn("CreateFileW(", dir_readable)
        self.assertIn("CloseHandle(", dir_readable)
        path_check = text[
            text.index("function PathDefinitelyMissingOnConnectedDrive(") : text.index(
                "function StockInnoUninstallerPath("
            )
        ]
        self.assertIn("DirectoryReadable(Parent)", path_check)
        self.assertNotIn("Result := True;", path_check)

        orphan = text[text.index("function OrphanedRegistrationMatches("):text.index("function RegisteredUninstallerPresent")]
        for required in (
            "'DisplayName'",
            "'AIRK Service'",
            "'Publisher'",
            "'Ioka LLC'",
            "'Inno Setup: App Path'",
            "'UninstallString'",
            "'QuietUninstallString'",
            "PathDefinitelyMissingOnConnectedDrive(",
        ):
            self.assertIn(required, orphan)

        # Simplified design (Astra A4/A5, Fable d; round 3 points 2-3):
        # - No ClaimOrphan, no OrphanedRegistrationProgram.
        # - RemoveOrphanUserPath & RetireOrphanManagementShortcut raise if the old folder is no longer proved gone.
        # - RetireOrphanRegistration re-verifies OrphanedRegistrationMatches for the exact same folder
        #   directly before DeleteRetiredRegistration.
        # - Fresh-install second native --plan runs before PlacementRegistrationAllowed and surfaces
        #   plan.txt blockers directly; "Finish the original Windows uninstall" is guarded by RegisteredUninstallerPresent.
        self.assertNotIn("OrphanedRegistrationProgram", text)
        self.assertNotIn("ClaimOrphan", text)
        retire_orphan = text[text.index("procedure RetireOrphanRegistration("):text.index("procedure AddOwnedUserPath")]
        self.assertIn("RemoveOrphanUserPath(OrphanProgram);", retire_orphan)
        self.assertIn("RetireOrphanManagementShortcut(OrphanProgram);", retire_orphan)
        self.assertIn("CompareText(ConfirmedProgram, OrphanProgram) <> 0", retire_orphan)
        self.assertLess(
            retire_orphan.index("RemoveOrphanUserPath(OrphanProgram);"),
            retire_orphan.index("CompareText(ConfirmedProgram, OrphanProgram) <> 0"),
        )
        self.assertLess(
            retire_orphan.index("RetireOrphanManagementShortcut(OrphanProgram);"),
            retire_orphan.index("CompareText(ConfirmedProgram, OrphanProgram) <> 0"),
        )
        self.assertLess(
            retire_orphan.index("CompareText(ConfirmedProgram, OrphanProgram) <> 0"),
            retire_orphan.index("DeleteRetiredRegistration"),
        )
        remove_orphan_path = text[text.index("procedure RemoveOrphanUserPath("):text.index("function MatchesManagementShortcut(")]
        self.assertIn("RaiseException(", remove_orphan_path)
        retire_orphan_shortcut = text[text.index("procedure RetireOrphanManagementShortcut("):text.index("procedure RetireOrphanRegistration(")]
        self.assertIn("RaiseException(", retire_orphan_shortcut)

        prepare = text[text.index("function PrepareToInstall"):text.index("function InstalledBinary")]
        self.assertIn("RetireOrphanRegistration(OrphanProgram);", prepare)
        self.assertLess(
            prepare.index("AcquireWrapperLease(PreflightImage(SetupOperation)"),
            prepare.index("RetireOrphanRegistration(OrphanProgram);"),
        )
        self.assertIn("if RegisteredUninstallerPresent then", prepare)
        load_plan = text[text.index("function LoadPlan("):text.index("function UserPathEntry")]
        self.assertIn("if RegisteredUninstallerPresent then", load_plan)

        # No new scalar file retired-registration-kind.txt per Decision 198.
        self.assertNotIn("retired-registration-kind.txt", text)

    @unittest.skipUnless(sys.platform == "win32" and os.environ.get("AIRK_TEST_ISCC"),
                         "requires the pinned Windows fixture compiler")
    def test_compiled_orphaned_path_absence_and_cleanup_selection(self):
        iscc = Path(os.environ["AIRK_TEST_ISCC"]).resolve(strict=True)
        self.harness.inno_setup.compiler_identity(iscc)
        text = SCRIPT.read_text(encoding="utf-8")
        close_decl = "function CloseHandle(Handle: THandle): Boolean;\n  external 'CloseHandle@kernel32.dll stdcall';"
        self.assertIn(close_decl, text)
        drive_decl = text[text.index("function GetDriveTypeW"):text.index("procedure ExitProcess")]
        attr_decl = text[text.index("function GetFileAttributesW"):text.index("function ReadScalar")]
        definitely_missing = text[text.index("function DefinitelyMissing"):text.index("procedure ReadRetiredRegistration")]
        orphan_block = text[text.index("function DriveConnected"):text.index("function DeleteRetiredRegistration")]
        orphan_block = orphan_block.replace("RegQueryStringValue(HKCU, AppKey, ", "ProbeValue(")
        orphan_block = orphan_block.replace("RegGetSubkeyNames(HKCU, AppKey, Subkeys)", "ProbeSubkeys(Subkeys)")
        dir_readable_forced = text[
            text.index("function DirectoryReadable(") : text.index(
                "function PathDefinitelyMissingOnConnectedDrive("
            )
        ]
        dir_readable_forced = (
            dir_readable_forced
            .replace("function DirectoryReadable(", "function DirectoryReadable_ForceEmptyRoot(")
            .replace("FindFirst(", "ForceEmptyRootFindFirst(")
        )
        path_helpers = text[text.index("function PathParts("):text.index("function WithPathEntry(")]
        remove_single = text[text.index("function RemoveSinglePathEntry("):text.index("procedure RemoveOrphanUserPath(")]
        shortcut_match = text[text.index("function MatchesManagementShortcut("):text.index("procedure RetireOrphanManagementShortcut(")]
        retire_orphan = text[text.index("procedure RetireOrphanRegistration("):text.index("procedure AddOwnedUserPath")]
        retire_orphan_probe = (
            retire_orphan
            .replace("procedure RetireOrphanRegistration(", "procedure RetireOrphanRegistration_Probe(")
            .replace("OrphanedRegistrationMatches(", "RaceOrphanedMatches(")
            .replace("RemoveOrphanUserPath(", "RaceRemoveOrphanPath(")
            .replace("RetireOrphanManagementShortcut(", "RaceRetireOrphanShortcut(")
            .replace("DeleteRetiredRegistration", "RaceDeleteRetiredRegistration")
        )
        reg_allowed_start = text.index("function PlacementRegistrationAllowed")
        reg_allowed_block = text[reg_allowed_start:text.index("\nend;", reg_allowed_start) + 5]
        reg_allowed_probe = (
            reg_allowed_block
            .replace("function PlacementRegistrationAllowed", "function PlacementRegistrationAllowed_Probe")
            .replace("PlacementKind", "ProbePlacementKind")
            .replace("OriginalUninstallRegistrationPresent", "ProbeRegPresent")
            .replace("RetiredRegistrationMatches", "False")
            .replace("OrphanedRegistrationMatches(OrphanProgram)", "False")
            .replace("RegQueryStringValue(HKCU, AppKey, 'Inno Setup: App Path', RegisteredProgram)", "ProbeQueryRegAppPath(RegisteredProgram)")
            .replace("WizardDirValue", "ProbeWizardDir")
        )

        with tempfile.TemporaryDirectory() as directory, self.harness.private_desktop() as desktop:
            root = Path(directory)
            present_dir = root / "present-program"
            present_dir.mkdir()
            present_unins = present_dir / "unins000.exe"
            present_unins.write_bytes(b"stub-uninstaller")
            empty_dir = root / "empty-parent"
            empty_dir.mkdir()
            junction_target = root / "junction-target"
            junction_target.mkdir()
            junction_parent = root / "junction-parent"
            mklink = subprocess.run(
                ["cmd", "/c", "mklink", "/J", str(junction_parent), str(junction_target)],
                capture_output=True, text=True, timeout=15,
            )
            self.assertEqual(mklink.returncode, 0, mklink.stdout + mklink.stderr)
            locked_parent = root / "locked-parent"
            locked_parent.mkdir()
            whoami = subprocess.run(["whoami", "/user"], capture_output=True, text=True, timeout=15)
            self.assertEqual(whoami.returncode, 0, whoami.stderr)
            user_sid = whoami.stdout.strip().splitlines()[-1].split()[-1]
            deny = subprocess.run(
                ["icacls", str(locked_parent), "/deny", f"*{user_sid}:(RD)"],
                capture_output=True, text=True, timeout=15,
            )
            self.assertEqual(deny.returncode, 0, deny.stdout + deny.stderr)
            try:
                unused_drive = ""
                for letter in "ZYXWVUTSRQPONMLKJIHGFEDCBA":
                    if not Path(f"{letter}:\\").exists():
                        unused_drive = f"{letter}:\\AIRK\\program"
                        break
                deleted_program = root / "deleted-program"
                deleted_unins = deleted_program / "unins000.exe"
                report = root / "orphan-probe-result.txt"
                script = root / "orphan-probe.iss"
                script.write_text(f"""
[Setup]
AppName=AIRK inert orphan probe
AppVersion=1
CreateAppDir=no
Uninstallable=no
CreateUninstallRegKey=no
PrivilegesRequired=lowest
OutputDir={root}
OutputBaseFilename=orphan-probe
[Code]
var
  ProbeAppPath, ProbeCommand: String;
  ProbePlacementKind, ProbeRegAppPath, ProbeWizardDir: String;
  ProbeRegPresent: Boolean;
  RaceMode, RaceMatchCalls, RaceDeleteCalls: Integer;

function ProbeQueryRegAppPath(var Value: String): Boolean;
begin
  Result := ProbeRegPresent and (ProbeRegAppPath <> '');
  if Result then Value := ProbeRegAppPath;
end;

function ProbeValue(const Name: String; var Value: String): Boolean;
begin
  Result := True;
  if Name = 'DisplayName' then Value := 'AIRK Service'
  else if Name = 'Publisher' then Value := 'Ioka LLC'
  else if Name = 'Inno Setup: App Path' then Value := ProbeAppPath
  else if Name = 'UninstallString' then Value := ProbeCommand
  else if Name = 'QuietUninstallString' then Value := ProbeCommand + ' /SILENT'
  else Result := False;
end;

function ProbeSubkeys(var Subkeys: TArrayOfString): Boolean;
begin
  SetArrayLength(Subkeys, 0);
  Result := True;
end;

function ForceEmptyRootFindFirst(const FileName: String; var FindRec: TFindRec): Boolean;
begin
  // Simulate an empty Windows drive root where FindFirst('E:\\*') returns False
  // because drive roots have no . or .. entries.
  Result := False;
end;

function RaceOrphanedMatches(var OrphanProgram: String): Boolean;
begin
  RaceMatchCalls := RaceMatchCalls + 1;
  OrphanProgram := 'C:\\Deleted\\AIRK';
  if (RaceMode = 3) and (RaceMatchCalls >= 2) then begin
    OrphanProgram := '';
    Result := False;
    Exit;
  end;
  if (RaceMode = 4) and (RaceMatchCalls >= 2) then begin
    OrphanProgram := 'C:\\Other\\AIRK';
    Result := True;
    Exit;
  end;
  Result := True;
end;

procedure RaceRemoveOrphanPath(const OrphanProgram: String);
begin
  if RaceMode = 1 then
    RaiseException('The deleted AIRK folder ' + OrphanProgram + ' changed during setup. Review the folder and run Setup again.');
end;

procedure RaceRetireOrphanShortcut(const OrphanProgram: String);
begin
  if RaceMode = 2 then
    RaiseException('The deleted AIRK folder ' + OrphanProgram + ' changed during setup. Review the folder and run Setup again.');
end;

function RaceDeleteRetiredRegistration: Boolean;
begin
  RaceDeleteCalls := RaceDeleteCalls + 1;
  Result := True;
end;

{close_decl}
{drive_decl}
{attr_decl}
{definitely_missing}
{orphan_block}
{dir_readable_forced}
{path_helpers}
{remove_single}
{shortcut_match}
{retire_orphan_probe}
{reg_allowed_probe}

function RunRaceCase(const Mode: Integer; var CaughtMessage: String): Boolean;
var
  Orphan: String;
begin
  RaceMode := Mode;
  RaceMatchCalls := 0;
  RaceDeleteCalls := 0;
  CaughtMessage := '';
  Orphan := '';
  Result := True;
  try
    RetireOrphanRegistration_Probe(Orphan);
  except
    CaughtMessage := GetExceptionMessage;
    Result := False;
  end;
end;

function InitializeSetup: Boolean;
var
  Orphan, Cleaned, Caught: String;
begin
  Result := False;
  // 1. Gone on connected readable parent
  if not PathDefinitelyMissingOnConnectedDrive('{deleted_program}') then Exit;
  if not PathDefinitelyMissingOnConnectedDrive('{deleted_unins}') then Exit;
  ProbeAppPath := '{deleted_program}\\';
  ProbeCommand := '"{deleted_unins}"';
  if not OrphanedRegistrationMatches(Orphan) then Exit;
  if CompareText(Orphan, '{deleted_program}') <> 0 then Exit;
  if RegisteredUninstallerPresent then Exit;

  // 2. Present folder and uninstaller are NOT gone; RegisteredUninstallerPresent is True
  if PathDefinitelyMissingOnConnectedDrive('{present_dir}') then Exit;
  ProbeAppPath := '{present_dir}\\';
  ProbeCommand := '"{present_unins}"';
  if OrphanedRegistrationMatches(Orphan) then Exit;
  if not RegisteredUninstallerPresent then Exit;

  // 3. Ordinary empty subdirectory is readable via FindFirst
  if not DirectoryReadable('{empty_dir}') then Exit;
  if not PathDefinitelyMissingOnConnectedDrive('{empty_dir}\\AIRK') then Exit;

  // 4. Empty drive root route: FindFirst forced to False proves the CreateFileW
  //    (FILE_LIST_DIRECTORY) fallback returns True for an openable empty dir and
  //    False for an ACL-denied or missing dir.
  if not DirectoryReadable_ForceEmptyRoot('{empty_dir}') then Exit;
  if DirectoryReadable_ForceEmptyRoot('{locked_parent}') then Exit;
  if DirectoryReadable_ForceEmptyRoot('{deleted_program}') then Exit;

  // 5. Junction parent is rejected
  if PathDefinitelyMissingOnConnectedDrive('{junction_parent}\\deleted\\program') then Exit;

  // 6. Unlistable (ACL-denied) parent is rejected
  if DirectoryReadable('{locked_parent}') then Exit;
  if PathDefinitelyMissingOnConnectedDrive('{locked_parent}\\deleted\\program') then Exit;

  // 7. Disconnected drive is rejected and RegisteredUninstallerPresent is False
  if ('{unused_drive}' <> '') then begin
    if PathDefinitelyMissingOnConnectedDrive('{unused_drive}') then Exit;
    ProbeAppPath := '{unused_drive}\\';
    ProbeCommand := '"{unused_drive}\\unins000.exe"';
    if RegisteredUninstallerPresent then Exit;
  end;

  // 8. RemoveSinglePathEntry: 0, 1 leading/middle/trailing/sole, and duplicate
  if RemoveSinglePathEntry('C:\\X;C:\\Y', 'C:\\Old\\bin', Cleaned) then Exit;
  if Cleaned <> 'C:\\X;C:\\Y' then Exit;
  if not RemoveSinglePathEntry('C:\\Old\\bin;C:\\X;C:\\Y', 'C:\\Old\\bin', Cleaned) then Exit;
  if Cleaned <> 'C:\\X;C:\\Y' then Exit;
  if not RemoveSinglePathEntry('C:\\X;c:\\old\\bin\\', 'C:\\Old\\bin', Cleaned) then Exit;
  if Cleaned <> 'C:\\X' then Exit;
  if not RemoveSinglePathEntry('"C:/Old/bin"', 'C:\\Old\\bin', Cleaned) then Exit;
  if Cleaned <> '' then Exit;
  if RemoveSinglePathEntry('C:\\Old\\bin;C:\\X;C:\\Old\\bin', 'C:\\Old\\bin', Cleaned) then Exit;
  if Cleaned <> 'C:\\Old\\bin;C:\\X;C:\\Old\\bin' then Exit;

  // 9. MatchesManagementShortcut
  if not MatchesManagementShortcut('C:\\Old\\bin\\airk.exe', 'c:\\old\\bin\\airk.exe', 'open', 'Open the AIRK admin pages in your browser') then Exit;
  if MatchesManagementShortcut('C:\\Other\\bin\\airk.exe', 'C:\\Old\\bin\\airk.exe', 'open', 'Open the AIRK admin pages in your browser') then Exit;
  if MatchesManagementShortcut('C:\\Old\\bin\\airk.exe', 'C:\\Old\\bin\\airk.exe', 'serve', 'Open the AIRK admin pages in your browser') then Exit;
  if MatchesManagementShortcut('C:\\Old\\bin\\airk.exe', 'C:\\Old\\bin\\airk.exe', 'open', 'Custom shortcut') then Exit;

  // 10. RetireOrphanRegistration changing probe during cleanup: zero delete calls
  //     and exception names the folder and asks the person to run Setup again.
  if RunRaceCase(1, Caught) then Exit;
  if (RaceDeleteCalls <> 0) or (Pos('C:\\Deleted\\AIRK', Caught) = 0) or (Pos('run Setup again', Caught) = 0) then Exit;
  if RunRaceCase(2, Caught) then Exit;
  if (RaceDeleteCalls <> 0) or (Pos('C:\\Deleted\\AIRK', Caught) = 0) or (Pos('run Setup again', Caught) = 0) then Exit;
  if RunRaceCase(3, Caught) then Exit;
  if (RaceDeleteCalls <> 0) or (RaceMatchCalls <> 2) or (Pos('C:\\Deleted\\AIRK', Caught) = 0) or (Pos('run Setup again', Caught) = 0) then Exit;
  if RunRaceCase(4, Caught) then Exit;
  if (RaceDeleteCalls <> 0) or (RaceMatchCalls <> 2) or (Pos('C:\\Deleted\\AIRK', Caught) = 0) or (Pos('run Setup again', Caught) = 0) then Exit;
  // Stable probe succeeds after two match checks and calls DeleteRetiredRegistration once.
  if not RunRaceCase(0, Caught) then Exit;
  if (RaceDeleteCalls <> 1) or (RaceMatchCalls <> 2) then Exit;

  // 11. Row 10: PlacementRegistrationAllowed for repair/upgrade with missing, matching, and foreign AppKey.
  ProbeWizardDir := 'C:\\Users\\alice\\AIRK\\program';
  ProbeRegPresent := False;
  ProbeRegAppPath := '';
  ProbePlacementKind := 'repair';
  if not PlacementRegistrationAllowed_Probe then Exit;
  ProbePlacementKind := 'upgrade';
  if not PlacementRegistrationAllowed_Probe then Exit;
  ProbeRegPresent := True;
  ProbeRegAppPath := 'C:\\Users\\alice\\AIRK\\program\\';
  ProbePlacementKind := 'repair';
  if not PlacementRegistrationAllowed_Probe then Exit;
  ProbeRegAppPath := 'C:\\Users\\alice\\OtherAIRK\\program\\';
  if PlacementRegistrationAllowed_Probe then Exit;

  SaveStringToFile('{report}', 'passed', False);
end;
""", encoding="utf-8-sig")
                compiled = subprocess.run([iscc, "/Qp", script], capture_output=True, timeout=60)
                self.assertEqual(compiled.returncode, 0, (compiled.stdout + compiled.stderr).decode(errors="replace"))
                image = root / "orphan-probe.exe"
                environment = {**os.environ, "TEMP": str(root), "TMP": str(root)}
                command = self.harness.fixture_command(root, image, [])
                result = self.harness.run_on_desktop(command, desktop, root, 20, environment)
                self.assertNotEqual(result.returncode, 0, "probe should stop before setup")
                self.assertTrue(report.is_file(), "compiled orphan path/cleanup check failed")
                self.assertEqual(report.read_text(encoding="utf-8"), "passed")
            finally:
                subprocess.run(
                    ["icacls", str(locked_parent), "/remove:d", f"*{user_sid}"],
                    capture_output=True, text=True, timeout=15,
                )


if __name__ == "__main__":
    unittest.main()
