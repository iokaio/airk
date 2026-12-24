# SPDX-License-Identifier: Apache-2.0
"""Static checks of installers/windows/airk-service.iss that ISCC would otherwise
report only during a full local build."""
import importlib.util
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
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
        self.assertLess(wizard.index("Result := LoadPlan(Text);"), wizard.index("if NeedsAcknowledgement then begin"))
        self.assertIn("DisclosurePage.Caption := 'Earlier AIRK installations';", wizard)
        self.assertIn("DisclosurePage.Caption := 'Review the installation plan';", wizard)
        self.assertIn("Setup has not changed anything yet. Read what it will do, then click Next.", wizard)
        self.assertIn("AcknowledgeBox.Visible := NeedsAcknowledgement;", wizard)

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
        self.assertIn("Your indexes and settings were kept.", text)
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
        read = post.index("if IndexesAgain then ReadIndexOutcome(RecoveryField(SetupOperation, 'keeps-indexes'));")
        self.assertLess(post.index("CompleteSetup(PreflightImage(SetupOperation), SetupOperation)"), read)
        self.assertLess(read, post.index("FinalizationSucceeded := True;"))

    def test_a_changed_storage_choice_needs_a_new_review(self):
        text = SCRIPT.read_text(encoding="utf-8")
        prepare = text[text.index("function PrepareToInstall"):text.index("function InstalledBinary")]
        self.assertIn("(PlanScalar('storage') <> ReviewedStorage) or", prepare)
        self.assertEqual(prepare.count("QuoteArgument(ReviewedLogsBase) + ReviewedUnchosen"), 2)

    def test_finish_only_claims_service_start_and_path_when_confirmed(self):
        text = SCRIPT.read_text(encoding="utf-8")
        post = text[text.index("procedure CurStepChanged"):text.index("function GetCustomSetupExitCode")]
        self.assertLess(post.index("CompleteSetup(PreflightImage"), post.index("StartConfirmed := StartAfterSetup and not StaysStopped;"))
        self.assertIn("StaysStopped := FileExists(ExtractFileDir(SetupOperation) + '\\stays-stopped.txt');", post)
        self.assertRegex(post, r"\n      end;\n      \{[^\n]*\}\n      StaysStopped := FileExists")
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
        self.assertLess(fresh.index("admit_removal("), fresh.index("custody::inno("))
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
        self.assertNotIn("RecoveryUninstallRequest", cancellation)
        disposal = text[text.index("procedure DiscardCancelledUninstallFolder"):text.index("procedure CurUninstallStepChanged")]
        self.assertIn("if PrivateFolder = '' then Exit;", disposal)
        self.assertNotIn("SetupPrivateFolder", disposal)
        self.assertNotIn("RetainedUninstallInventory", disposal)

    def test_same_package_setup_discovers_original_operation_before_placement(self):
        text = SCRIPT.read_text(encoding="utf-8")
        plan = text[text.index("function LoadPlan"):text.index("function UserPathEntry")]
        self.assertLess(plan.index("--recovery-field matching-inno-request"),
                        plan.index("RecoveryOperation := ReadText"))
        self.assertIn("Setup will continue the previous AIRK operation using ", plan)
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
        ordinary = prepare.index("if not (FreshInstall and (SettledPredecessor <> '')) and not PlacementRegistrationAllowed")
        settled = prepare.index("if (SettledPredecessor <> '') and OriginalUninstallRegistrationPresent")
        # Another installer's finished work is settled before its registration can refuse this run.
        self.assertLess(prepare.index("'--confirm-review'"), ordinary)
        self.assertLess(ordinary, prepare.index("Admitted := True;", ordinary))
        self.assertLess(ordinary, prepare.index("PrepareDefaultRoot;"))
        self.assertLess(prepare.index("'--retire-predecessor'"), settled)
        self.assertLess(settled, prepare.index("ReviewArguments + AliasArguments"))
        start = text.index("function PlacementRegistrationAllowed")
        registration = text[start:text.index("\nend;", start)]
        self.assertIn("if PlacementKind = 'install' then begin", registration)
        self.assertIn("Result := (not OriginalUninstallRegistrationPresent) or RetiredRegistrationMatches;", registration)
        retired = text[text.index("function RetiredRegistrationMatches"):start]
        for value in ("Inno Setup: App Path", "UninstallString", "QuietUninstallString"):
            self.assertIn(value, retired)
        self.assertIn("(GetArrayLength(Subkeys) <> 0) then Exit;", retired)
        match = prepare.index("if not RetiredRegistrationMatches")
        self.assertLess(prepare.index("AcquireWrapperLease(PreflightImage(SetupOperation)"), match)
        self.assertLess(prepare.index("ReviewOperation,\n        '--plan --managed-placement-review", ordinary), match)
        self.assertLess(match, prepare.index("if not DeleteRetiredRegistration"))
        self.assertIn("Result := RegDeleteKeyIncludingSubkeys(HKCU, AppKey);", retired)
        self.assertIn("'Inno Setup: App Path', RegisteredProgram", registration)
        # {app} has no value yet while an interrupted replacement is being resumed.
        self.assertIn("RemoveBackslashUnlessRoot(WizardDirValue)", registration)
        self.assertNotIn("{app}", registration)

    def test_removing_a_live_earlier_installation_needs_the_gui_choice_or_exact_silent_consent(self):
        text = SCRIPT.read_text(encoding="utf-8")
        plan = text[text.index("function LoadPlan"):text.index("function UserPathEntry")]
        self.assertIn(r"SettledPredecessor := ReadText(ExtractFileDir(Operation) + '\settled-predecessor.txt');", plan)
        self.assertIn("NeedsAcknowledgement := PlanFlag('needs-predecessor-acknowledgement');", plan)
        wizard = text[text.index("function NextButtonClick"):text.index("procedure CurPageChanged")]
        self.assertIn("Result := LoadPlan(Text);", wizard)
        self.assertIn("AcknowledgeBox.Checked := False;", wizard)
        self.assertIn("AcknowledgeBox.Visible := NeedsAcknowledgement;", wizard)
        self.assertIn("WizardForm.NextButton.Enabled := (not NeedsAcknowledgement) or AcknowledgeBox.Checked;", text)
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
        self.assertLess(gui.index("Result := LoadPlan(Text);"), gui.index("DisclosureMemo.Text := Text;"))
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
                        "/AIRKAPPROVE needs install, repair, upgrade, replace or resume.",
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
        self.assertRegex(post_install, r"if not WizardSilent then begin\s+try\s+ShowSetupLeftovers\(SetupOperation\);")
        self.assertNotIn("MsgBox(FinalizationError", post_install)
        self.assertIn("if IsUninstaller then NoticeParent := UninstallProgressForm.Handle", dialog)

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
        missing = text[text.index("function GetFileAttributesW"):text.index("procedure ReadRetiredRegistration")]
        registration = text[text.index("function RetiredRegistrationMatches"):text.index("function DeleteRetiredRegistration")]
        registration = registration.replace("RegQueryStringValue(HKCU, AppKey, ", "ProbeValue(")
        registration = registration.replace("RegGetSubkeyNames(HKCU, AppKey, Subkeys)", "ProbeSubkeys(Subkeys)")
        registration = registration.replace("ExpandConstant('{app}')", "FixtureProgram")
        with tempfile.TemporaryDirectory() as directory, self.harness.private_desktop() as desktop:
            root = Path(directory)
            script = root / "recovery-probe.iss"
            report = root / "result.txt"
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

function SourceRefused: Boolean;
var
  Source: String;
begin
  Result := False;
  try
    Source := UninstallSourceImage;
  except
    Result := True;
  end;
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
  if not SaveStringToFile('{installed_image}', 'changed', False) then Exit;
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
            self.assertTrue(report.is_file(), "compiled recovery or registration check failed")
            self.assertEqual(report.read_text(encoding="utf-8"), "passed")

    @unittest.skipUnless(sys.platform == "win32" and os.environ.get("AIRK_TEST_ISCC"),
                         "requires the pinned Windows fixture compiler")
    def test_compiled_cancelled_removal_cleanup_and_powershell_command(self):
        iscc = Path(os.environ["AIRK_TEST_ISCC"]).resolve(strict=True)
        self.harness.inno_setup.compiler_identity(iscc)
        text = SCRIPT.read_text(encoding="utf-8")
        helpers = text[text.index("function PowerShellLiteral"):text.index("procedure CurUninstallStepChanged")]
        attributes = text[text.index("function GetFileAttributesW"):text.index("function ", text.index("function GetFileAttributesW") + 1)]
        match_folder = text[text.index("function IsRecoveryFolder"):text.index("function MatchesUninstallDigest")]
        with tempfile.TemporaryDirectory() as directory, self.harness.private_desktop() as desktop:
            root = Path(directory)
            scratch = root / ("airk-setup-recovery-" + "1" * 32)
            original = root / ("airk-setup-recovery-" + "2" * 32)
            operation = scratch / ("airk-setup-" + "3" * 32)
            projection = scratch / "recovery-projection"
            operation.mkdir(parents=True)
            projection.mkdir()
            original.mkdir()
            for path in [scratch / "airk-setup.exe", operation / "operation.json",
                         projection / "operation-request.json", original / "airk-setup.exe"]:
                path.write_bytes(b"fixture")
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
var
  PrivateFolder: String;
{attributes}
{match_folder}
procedure ReleaseWrapperLease;
begin
end;
{helpers}
function InitializeSetup: Boolean;
var
  Command: String;
begin
  Result := False;
  PrivateFolder := '{scratch}';
  DiscardCancelledUninstallFolder;
  if DirExists('{scratch}') or not FileExists('{original / "airk-setup.exe"}') then Exit;
  Command := UninstallRecoveryCommand('C:\\room' + #39 + 's\\unins000.exe',
    'C:\\left' + #8216 + #8217 + 'hand\\operation.json',
    'C:\\image' + #8218 + #8219 + 'path\\airk-setup.exe');
  SaveStringToFile('{report}', Utf8Encode(Command), False);
end;
""", encoding="utf-8-sig")
            compiled = subprocess.run([iscc, "/Qp", script], capture_output=True, timeout=60)
            self.assertEqual(compiled.returncode, 0, (compiled.stdout + compiled.stderr).decode(errors="replace"))
            image = root / "cancel-probe.exe"
            command = self.harness.fixture_command(root, image, [])
            environment = {**os.environ, "TEMP": str(root), "TMP": str(root)}
            result = self.harness.run_on_desktop(command, desktop, root, 20, environment)
            self.assertNotEqual(result.returncode, 0, "probe should stop before setup")
            self.assertEqual(
                report.read_text(encoding="utf-8"),
                r"& 'C:\room''s\unins000.exe' /VERYSILENT /SUPPRESSMSGBOXES /NORESTART"
                r" '/AIRKOPERATION=C:\left‘‘’’hand\operation.json'"
                r" '/AIRKRECOVERYIMAGE=C:\image‚‚‛‛path\airk-setup.exe'",
            )
            self.assertFalse(scratch.exists())
            self.assertEqual((original / "airk-setup.exe").read_bytes(), b"fixture")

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


if __name__ == "__main__":
    unittest.main()
