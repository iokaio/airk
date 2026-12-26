# AIRK standalone Windows installer

The Inno Setup package contains the verified AIRK service and client payload
and legal notices. It installs per user without elevation.
The packaged service's native setup role owns the installation transaction;
Inno passes the reviewed operation, places the payload, and completes that same
operation. The package does not install VS Code or a VSIX. The Windows VSIX
contains this same signed installer and starts it with the unattended options
below.

Setup shows the installation guide before it changes anything. The text comes
from [installers/guide](../guide/README.md).

## Reuse, repair and unattended review

When the same release is installed and healthy, Setup offers **Reuse**, which
changes nothing, and **Repair**, which places the program files again. A damaged
copy goes straight to repair, and the review page names the first damaged file.

Unattended callers add these to `--silent`: `/AIRKREVIEW=1` reports the action
and changes nothing, `/AIRKAPPROVE=<action>` runs only if Setup still offers that
action, and `/AIRKRESULT=<absolute file>` receives the native result in a new
file. Setup stops with `setup_action_changed` when the approved action no longer
applies. Exit code 13 means that setup finished but could not write the result.
[Wrapper contract](../CONTRACT.md#review-approval-and-result)

After native setup succeeds, the package adds its owned `bin` directory to the
current user's `PATH`, making the canonical `airk.exe` available in new
terminals. The optional CLI alias is a native-owned `.cmd` in that directory.
It preserves the raw other entries and the existing `REG_SZ`/`REG_EXPAND_SZ`
registry value type. Literal existing directory entries are compared without
case, outer-quote or slash differences and are never claimed as installer-owned.
Variable-bearing entries remain raw; the comparison does not assume that a
literal `REG_SZ` expands variables. Inno Setup broadcasts the environment change;
already-running terminals keep their inherited environment. A terminal opened
from an application that has not refreshed its environment can require restarting
that application first.

## Upgrading an existing 1.9 installation

Setup keeps the verified program folder. It creates fresh index data,
service state, cache and log folders under `trim` in the selected parent
folders. The previous data stays in its original folders. To find the exact
paths after setup, run `airk doctor --json` and look under `data.location`. Open
AIRK Management and approve source folders to rebuild indexes. Review MCP
access separately. Repairing a 1.10 installation uses its recorded folders.

Windows Settings removal uses the current installation's verified storage
locations. To resume an interruption, use the original installer and the
recovery request named in its diagnostic.

## Installing again after "Keep my indexes and settings"

Setup finds the folders of the last uninstall that kept them and uses them
again, also with silent Setup. The review names the folders before anything
changes. Give other base folders on the location page, or `/DATA=` and
`/CACHE=`, to start with empty storage. The kept folders then stay as they are.
An index with an older format is indexed again, which replaces its old files.
Data that this version cannot use stays in its folders, and Setup starts with new
storage: add your folders again.
[Rules](../../crates/airk-service/src/setup_role/CONTRACT.md#which-kept-data-windows-setup-uses)

## CLI alias choice

The default shortcut is `rk`. Interactive setup offers another name or a blank
choice for no alias when a command conflicts on PATH. Unattended setup chooses
the first available name: `rk`, `rk1`, `rk2`, and so on. The installed
`airkctl-aliases.txt` records the actual selection and canonical client path.

Use `/CLIALIAS=name` for a specific name, `/NOCLIALIAS=1` for no alias, or
`/AUTOCLIALIAS=1` for the default automatic choice. These options are mutually
exclusive; an explicitly selected occupied name refuses installation. Existing
commands remain untouched. `/AIRKOPERATION` recovery reuses the saved choice and
rejects alias overrides. The canonical `airk` works with every choice.

For example, `rk service status` and `airk service status` are equivalent;
substitute the selected name if setup records a different alias. These installed
choices do not change portable packages' local `.\rk.cmd` launcher.

## Leftover setup files

Setup clears copies it can verify belong to finished runs, including copies from older versions. Look in **AIRK setup leftovers** for files that still need your attention. A silent run writes those details to its log. A file that another program is using can be tried again after you close that program.

Keep the saved request and setup image if setup or uninstall stopped partway. **Remove everything** can leave small locks, empty parent folders and records needed by an earlier uninstall that kept its data. [What stays after uninstall](../../docs/product/setup/service-installation.md#setup-files-that-stay-after-an-uninstall)

## PATH ownership and recovery

The per-user `user-path-owner.txt` receipt records a pending update before writing
`PATH` and marks it owned only after the saved value is verified. Interrupted or
modified receipts remain an explicit failure for review. Uninstall removes only
one exact directory entry proved by a completed receipt, preserving pre-existing
manual entries, later edits, foreign installation paths and the system `PATH`.
When Setup replaces a proven orphaned AIRK installation whose program folder and
uninstaller were deleted by hand on a connected, readable drive (Decision 198),
it removes the deleted folder's single leftover `PATH` entry (leaving duplicate
entries untouched) and retires any matching legacy `AIRK Admin.lnk` Start menu
shortcut immediately after proving the entry and before deleting the uninstall
key — including when reinstalling into the same folder — then adds `{app}\bin`
with a fresh `user-path-owner.txt` receipt by its normal route at `ssPostInstall`
and cleans any leftover AIRK sign-in task for that deleted installation.
Failed native setup never publishes a new `PATH` entry. Failed native uninstall
does not remove it or the packaged bootstrap files.

After the user confirms Add/Remove Programs removal, the `usUninstall` callback
runs the native removal operation before removing the package's tracked
payload files. Initialization only verifies the packaged binary; cancellation launches
no native process and changes no PATH entry. A native or PATH failure displays
the error and uses Inno's supported `Abort` from `usUninstall` to stop that cleanup.
Native uninstall
preserves index data by default. Packaged native executable hashes are checked
before setup and uninstall; modified executables are not launched.

In the signed 1.9 installer, Inno can hold `unins000.dat` open during final cleanup. Keep preserves indexes and settings. If setup reports `kept_program_cleanup_incomplete`, follow the [Windows cleanup instructions](../../docs/campaigns/workbench-v2/known-issues.md#windows-uninstall-stops-with-file-in-use).

On 1.10.0, if uninstall reports `inno_program_cleanup_incomplete`, start the AIRK uninstaller again and let the saved removal finish before you run Setup. See the [1.10.0 known issues](../../docs/releases/release-1.10.0.md#known-issues).

`scripts/package-standalone-windows.py` verifies the explicit **Inno Setup 6.7.1**
compiler from the [data-only provisioner](../../scripts/inno-setup/README.md)
at prepare, build and record. The installer receipt binds the authenticated
release asset and signature and the complete compiler roster. Its first
compile stops at Inno's unsigned-uninstaller boundary. The existing Azure
signing action signs that uninstaller, the second compile embeds those verified
bytes, and the same Azure profile signs the final installer. Public metadata is
written only after both signatures, publisher, identity EKU and timestamp pass
the existing AIRK verifier. These steps do not acquire a new signing identity.

Inno Setup is by Jordan Russell and Martijn Laan. Its unchanged setup and
uninstaller engine retain their copyright and website notices. The exact
compiler distribution's `license.txt` is included as
`notices/inno-setup/LICENSE.txt` and bound in the installer inventory. See the
[Inno Setup license](https://jrsoftware.org/files/is/license.txt),
[signed-uninstaller contract](https://jrsoftware.org/ishelp/topic_setup_signeduninstaller.htm)
and [non-administrative mode](https://jrsoftware.org/ishelp/topic_setup_privilegesrequired.htm).
The [Abort contract](https://jrsoftware.org/ishelp/topic_isxfunc_abort.htm) and
pinned [6.7.1 uninstall event ordering](https://github.com/jrsoftware/issrc/blob/is-6_7_1/Projects/Src/Setup.Uninstall.pas)
define the failure-preserving post-confirmation boundary.

The repository includes static lifecycle/PATH and mocked packaging/signing tests. Rehearsal `49071014250` built and signed the Windows runtime, uninstaller and installer. The download check verified the published installer’s Authenticode signature and matched the portable archive to the candidate. For installed lifecycle cases and their limits, see the [installed evidence](../../docs/releases/release-1.9.0.md#validation) and [publication record](../../docs/releases/release-1.9.0.md#publication-2026-12-13). These links describe the 1.9.0 publication. Record the 1.10.0 installed evidence with the [1.10.0 release](../../docs/releases/release-1.10.0.md).
The Windows installer includes the signed service executable.
