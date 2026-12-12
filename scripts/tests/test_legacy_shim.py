# SPDX-License-Identifier: Apache-2.0
"""Windows setup/shim regressions using an isolated editor tree and a disposable registry key."""
import base64
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
import uuid


SCRIPT = Path(__file__).resolve().parents[2] / "crates/airk-service/src/setup_role/predecessor_roster/legacy_shim.ps1"


@unittest.skipUnless(os.name == "nt", "Windows command resolution")
class LegacyShimTests(unittest.TestCase):
    def setUp(self):
        import winreg

        self.root = Path(self.enterContext(tempfile.TemporaryDirectory(prefix="airk-shim-")))
        self.local = self.root / "Local"
        self.roaming = self.root / "Roaming"
        self.storage = self.roaming / "Code/User/globalStorage/iokaio.airk"
        self.bin = self.storage / "service-cli/bin"
        self.bin.mkdir(parents=True)
        self.wrapper = self.bin / "airk.cmd"
        self.installed = self.root / "installed"
        self.installed.mkdir()
        (self.installed / "airk.exe").write_bytes(b"disposable resolution fixture")
        self.ps = Path(os.environ["SystemRoot"]) / "System32/WindowsPowerShell/v1.0/powershell.exe"
        self.reg_path = rf"Software\AIRK-Shim-Test-{uuid.uuid4().hex}"
        key = winreg.CreateKey(winreg.HKEY_CURRENT_USER, self.reg_path)
        self.addCleanup(winreg.DeleteKey, winreg.HKEY_CURRENT_USER, self.reg_path)
        self.key = self.enterContext(key)
        self.before = f'{self.bin};{self.installed};;%OTHER%'
        winreg.SetValueEx(key, "Path", 0, winreg.REG_EXPAND_SZ, self.before)

    def marker(self, target=None):
        target = target or self.local / "AIRK/launcher/airk-launcher.exe"
        return f'@echo off\r\n"{target}" %*\r\nexit /b %errorlevel%\r\n'.encode()

    def cleanup_shim(self, *, extension=False, observed_owners=None):
        mode = ("Remove-AirkLegacyShim -Storage $env:AIRK_STORAGE" if extension
                else "Invoke-AirkLegacyShimSetup -RoamingData $env:AIRK_SHIM_TEST_BASE")
        setup = ""
        extra_env = {}
        if observed_owners:
            extra_env["AIRK_TEST_FILE_OWNER"], extra_env["AIRK_TEST_TOKEN_OWNER"] = observed_owners
            # Substitute SID observations without changing the actual token or fixture ACL.
            setup = """
$ownerPolicy = ${function:Test-AirkLegacyShimOwner}
function Test-AirkLegacyShimOwner($FileOwner, $TokenUser, $TokenDefaultOwner) {
    & $ownerPolicy ([Security.Principal.SecurityIdentifier]::new($env:AIRK_TEST_FILE_OWNER)) `
        $TokenUser ([Security.Principal.SecurityIdentifier]::new($env:AIRK_TEST_TOKEN_OWNER))
}
"""
        self.run_powershell(
            setup + "$k=[Microsoft.Win32.Registry]::CurrentUser.OpenSubKey($env:AIRK_TEST_KEY,$true); "
            "if ($null -eq $k) { throw 'missing fixture registry key' }; try { "
            + mode + " -LocalData $env:AIRK_LOCAL -EnvironmentKey $k } finally { $k.Dispose() }",
            **extra_env,
        )

    def run_powershell(self, code, **extra_env):
        code = "$ErrorActionPreference='Stop'; . $env:AIRK_SCRIPT; " + code
        result = subprocess.run(
            [str(self.ps), "-NoProfile", "-NonInteractive", "-EncodedCommand",
             base64.b64encode(code.encode("utf-16le")).decode()],
            capture_output=True, timeout=30, text=True, cwd=self.root,
            env={**os.environ, "AIRK_SCRIPT": str(SCRIPT), "AIRK_SHIM_TEST_BASE": str(self.roaming),
                 "AIRK_LOCAL": str(self.local), "AIRK_TEST_KEY": self.reg_path, "AIRK_STORAGE": str(self.storage),
                 **extra_env},
        )
        self.assertEqual(result.returncode, 0, result.stderr)

    def resolution(self):
        result = subprocess.run(
            [str(self.ps.parents[2] / "where.exe"), "airk"], capture_output=True, text=True,
            cwd=self.root, env={**os.environ, "PATH": os.pathsep.join(map(str, (self.bin, self.installed)))},
            check=True, timeout=10,
        )
        return Path(result.stdout.splitlines()[0])

    def test_exact_owned_wrapper_and_only_its_path_are_removed(self):
        import winreg

        self.wrapper.write_bytes(self.marker())
        self.assertEqual(self.resolution(), self.wrapper)
        self.cleanup_shim()
        self.assertFalse(self.wrapper.exists())
        self.assertEqual(self.resolution(), self.installed / "airk.exe")
        self.assertEqual(winreg.QueryValueEx(self.key, "Path"), (f"{self.installed};;%OTHER%", winreg.REG_EXPAND_SZ))
        self.cleanup_shim()

    def test_token_default_owner_requires_the_exact_marker_in_setup_and_extension(self):
        import winreg

        administrators = "S-1-5-32-544"
        other_group = "S-1-5-32-545"
        for extension in (False, True):
            with self.subTest(extension=extension):
                for owners, marker in (
                    ((administrators, administrators), self.marker() + b"rem modified"),
                    ((other_group, administrators), self.marker()),
                    ((administrators, other_group), self.marker()),
                ):
                    self.wrapper.write_bytes(marker)
                    self.cleanup_shim(extension=extension, observed_owners=owners)
                    self.assertEqual(self.wrapper.read_bytes(), marker)
                    self.assertEqual(winreg.QueryValueEx(self.key, "Path"), (self.before, winreg.REG_EXPAND_SZ))

                for default_owner in (administrators, other_group):
                    self.wrapper.write_bytes(self.marker())
                    self.cleanup_shim(extension=extension, observed_owners=(default_owner, default_owner))
                    self.assertFalse(self.wrapper.exists())
                    self.assertEqual(winreg.QueryValueEx(self.key, "Path"), (f"{self.installed};;%OTHER%", winreg.REG_EXPAND_SZ))
                    winreg.SetValueEx(self.key, "Path", 0, winreg.REG_EXPAND_SZ, self.before)

    def test_stream_record_accepts_both_default_names_and_rejects_extra_streams(self):
        # An unrecognized wrapper loads the native verifier without retiring a file.
        self.wrapper.write_bytes(b"unrecognized wrapper")
        self.run_powershell("""
$null = Remove-AirkLegacyShim -Storage $env:AIRK_STORAGE -LocalData $env:AIRK_LOCAL
$policy = [AirkLegacyShimFile].GetMethod('IsOnlyDefaultStream', [Reflection.BindingFlags]'Static, NonPublic')
function Assert-StreamRecord($name, $next, $expected) {
    $bytes = [Text.Encoding]::Unicode.GetBytes($name)
    $record = [byte[]]::new(64)
    [BitConverter]::GetBytes([int]$next).CopyTo($record, 0)
    [BitConverter]::GetBytes([int]$bytes.Length).CopyTo($record, 4)
    $bytes.CopyTo($record, 24)
    if ($policy.Invoke($null, @(,$record)) -ne $expected) {
        throw "Unexpected result for stream name '$name' and next offset $next"
    }
}
Assert-StreamRecord '::$DATA' 0 $true
Assert-StreamRecord '' 0 $true
Assert-StreamRecord ':foreign:$DATA' 0 $false
Assert-StreamRecord '::$DATA' 40 $false
Assert-StreamRecord '' 24 $false
""")

    def test_empty_modified_and_foreign_target_wrappers_are_preserved(self):
        import winreg

        for marker in (b"", self.marker() + b"rem modified", self.marker(self.root / "foreign/airk-launcher.exe")):
            with self.subTest(marker=marker):
                self.wrapper.write_bytes(marker)
                self.cleanup_shim(extension=True)
                self.assertEqual(self.wrapper.read_bytes(), marker)
                self.assertEqual(winreg.QueryValueEx(self.key, "Path")[0], self.before)

    def test_shared_directory_and_hardlinked_wrapper_are_preserved(self):
        import winreg

        self.wrapper.write_bytes(self.marker())
        foreign = self.bin / "foreign.cmd"
        foreign.write_bytes(b"foreign")
        self.cleanup_shim()
        self.assertEqual(foreign.read_bytes(), b"foreign")
        self.assertFalse(self.wrapper.exists())
        self.assertEqual(self.resolution(), self.installed / "airk.exe")
        self.assertEqual(winreg.QueryValueEx(self.key, "Path")[0], self.before)
        foreign.unlink()
        self.wrapper.write_bytes(self.marker())
        os.link(self.wrapper, self.root / "other.cmd")
        self.cleanup_shim()
        self.assertTrue(self.wrapper.exists())
        self.assertEqual(winreg.QueryValueEx(self.key, "Path")[0], self.before)

    def test_modified_stream_and_wrong_storage_path_are_preserved(self):
        import winreg

        self.wrapper.write_bytes(self.marker())
        stream = Path(str(self.wrapper) + ":foreign")
        stream.write_bytes(b"foreign metadata")
        self.cleanup_shim()
        self.assertEqual(stream.read_bytes(), b"foreign metadata")
        self.assertEqual(self.wrapper.read_bytes(), self.marker())
        self.storage = self.roaming / "Code/User/globalStorage/foreign.airk"
        wrapper = self.storage / "service-cli/bin/airk.cmd"
        wrapper.parent.mkdir(parents=True)
        wrapper.write_bytes(self.marker())
        self.cleanup_shim(extension=True)
        self.assertEqual(wrapper.read_bytes(), self.marker())
        self.assertEqual(winreg.QueryValueEx(self.key, "Path")[0], self.before)

    def test_setup_recognizes_preview_launcher_under_an_editor_profile(self):
        import winreg

        profile = self.roaming / "Code - Insiders/User/profiles/test123/globalStorage/iokaio.airk/service-cli/bin"
        profile.mkdir(parents=True)
        wrapper = profile / "airk.cmd"
        wrapper.write_bytes(self.marker(self.local / "AIRK/launcher-preview/airk-launcher.exe"))
        winreg.SetValueEx(self.key, "Path", 0, winreg.REG_SZ, str(profile))
        self.cleanup_shim()
        self.assertFalse(wrapper.exists())
        self.assertEqual(winreg.QueryValueEx(self.key, "Path"), ("", winreg.REG_SZ))


if __name__ == "__main__":
    unittest.main()
