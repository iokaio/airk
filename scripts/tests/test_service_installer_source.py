# SPDX-License-Identifier: Apache-2.0
"""Static checks of installers/windows/airk-service.iss that ISCC would otherwise
report only during a full local build."""
from pathlib import Path
import re
import unittest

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
    def test_alias_selection_is_native_owned_and_recovery_does_not_reselect(self):
        text = SCRIPT.read_text(encoding="utf-8")
        self.assertIn("--probe-cli-alias ", text)
        self.assertIn("\\cli-alias-probe.txt", text)
        self.assertIn("AliasArguments := AliasFlags;", text)
        self.assertIn("'--prepare' + AliasArguments", text)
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
        self.assertIn("if (Kind = 'install') and SkipPathAliasCheck then", writer)
        self.assertIn('AliasPathOption := \',"skip_path_alias_check":true\';', writer)
        self.assertRegex(writer, r'delete_indexes[^\n]+DeleteIndexes[^\n]+AliasPathOption')
        self.assertIn("SaveStringToFile(Result, Utf8Encode(Text), False)", writer)
        self.assertIn("operation-request.json', Utf8Encode(Text), False)", writer)

        flags = text[text.index("function AliasFlags"):text.index("function ProbeAlias")]
        self.assertLess(flags.index("if SkipPathAliasCheck then"), flags.index("if WizardSilent then"))
        self.assertIn("Result := '';\n    Exit;", flags)
        self.assertIn("(WizardSilent or SkipPathAliasCheck) and (PageID = AliasPage.ID)", text)
        self.assertLess(text.index("if WizardSilent or SkipPathAliasCheck or (Trim"),
                        text.index("Text := ProbeAlias(AliasFlags);"))
        prepare = text[text.index("function PrepareToInstall"):text.index("function InstalledBinary")]
        self.assertLess(prepare.index("if not LoadPlan"), prepare.index("AliasArguments := AliasFlags;"))
        self.assertIn("AcquireWrapperLease(PreflightImage(SetupOperation), SetupOperation);", prepare)
        self.assertIn("SetupOperation, '--prepare' + AliasArguments", prepare)

    def test_setup_maintains_each_clients_hooks_and_logs_refusals(self):
        text = SCRIPT.read_text(encoding="utf-8")
        start = text.index("procedure MaintainClientHookEntries")
        maintenance = text[start:text.index("\nend;", text.index("procedure MaintainHookEntries", start))]
        self.assertIn("'agents hooks ' + Action + ' --client ' + Client", maintenance)
        self.assertIn("Log('airkctl ' + Args + ' could not start')", maintenance)
        self.assertIn("else if Code <> 0 then\n    Log('airkctl ' + Args", maintenance)
        self.assertEqual(
            re.findall(r"MaintainClientHookEntries\(Action, '([^']+)'\);", maintenance),
            ["claude", "codex", "copilot"],
        )
        for action in ("repair", "remove"):
            self.assertIn(f"MaintainHookEntries('{action}');", text)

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
        self.assertIn("Folder := SetupPrivateFolder + '\\airk-setup-' + Id;", text)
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
        self.assertIn("(Pos('\"location_problems\":[]', Json) > 0) and (Pos('\"blockers\":[]', Json) > 0)", text)
        self.assertIn("update the AIRK extension to {#AirkVersion} or later first, or close ' +\n    'VS Code.", text)

    def test_the_checks_catch_the_defects_they_name(self):
        self.assertEqual(code_comment_problems("[Code]\n{ below {tmp} and }\nbegin end;\n"), [2])
        self.assertEqual(code_comment_problems("[Code]\nx := '{'; { fine }\n// {a{b}\n"), [])


if __name__ == "__main__":
    unittest.main()
