# Install AIRK @VERSION@

AIRK comes in three forms for each platform. Each one works offline and needs nothing else from AIRK.

- VS Code package (.vsix): the extension with AIRK setup inside it.
- Standalone installer: the AIRK service, the airk command and the browser pages. VS Code is not needed.
- Portable ZIP: run AIRK from an extracted folder. Follow Use the portable ZIP below.

The VS Code package and the standalone installer share one AIRK installation. Use either first. The second one finds the installation and reuses it. For new storage, Setup creates the index, service state, cache and log folders below trim in the chosen parent folders. For the exact paths after setup, run airk doctor --json and look under data.location.

## Install the standalone package on a Mac

AIRK 1.10.4 requires macOS 13.3 or later. Open the AIRK disk image. For AIRK 1.10.4 or later, double-click Install AIRK. Review the folders before you select Install. When setup finishes, choose Open AIRK Management to add or review your folders.

If macOS says it cannot verify Install AIRK, close the alert and download a fresh disk image for your Mac from https://airk.ioka.io/#downloads. If the alert returns, stop and report the message.

If Install AIRK asks you to choose a disk, select the mounted AIRK disk in the Finder sidebar under Locations. Keep it mounted until setup finishes.

For AIRK 1.10.3 and earlier, use Terminal. You can also use Terminal or automation with a verified disk image from a newer AIRK release. Check its SHA-256 against SHA256SUMS on the release page. In Terminal, replace <image> with the mounted folder. For example, a disk named AIRK 1.10.3 is usually at /Volumes/AIRK 1.10.3.

```
/bin/bash "<image>/Install AIRK.command"
```

Press Return at the folder prompts to keep the suggested locations. For automation and recovery options, see README.txt on the disk image.

## If you already installed the VS Code extension

In a local VS Code window, select AIRK Nav in the Activity Bar, then Open Admin. Check the extension version, the service version, the program folder and the service status. Then choose the case that matches.

- The service is running and compatible. Select Open Workbench. The airk command and the browser pages are ready. If you run the matching standalone installer, it reuses the healthy installation and keeps your locations, settings, indexes and shortcut.
- The service and the airk command are missing. Approve the setup shown in Admin. You can also run the standalone installer once and then select Check again.
- The service is stopped. Select Start. A stopped service never needs a new installation.
- The installation is damaged. Review Repair at the recorded location.
- If AIRK 1.9 is installed, this extension cannot use or upgrade it. Download the AIRK 1.10 standalone installer for your computer from https://airk.ioka.io/#downloads and run it. Return to VS Code and choose Check again. Setup leaves the old indexes and settings in place and starts with empty storage. Add your folders again to rebuild the indexes and review agent access.
- The versions differ for another reason. Read the compatibility result. Keep a compatible service, or follow the upgrade steps below. If the installed service is newer than the extension, keep it and update the extension.
- You want to try the portable ZIP. Stop the installed service first and close AIRK windows. Your installed copy keeps its own indexes and settings.

## Use a permanent short name in Terminal on macOS

AIRK 1.10.4 and later can make the airk command available in new Terminal windows. Setup does this on a fresh installation, replacement or update from an earlier release, when it can safely add the command. The review names the file. After Setup, open a new Terminal window and type airk. If another command has that name, use the full commands under Try AIRK in Terminal.

To keep your login startup file unchanged, run the Terminal installer with --no-terminal-path. If you resume that setup from the disk image, use the same option again.

```
/bin/bash "<image>/Install AIRK.command" --no-terminal-path
```

If Setup cannot add the command, use the full commands or add the line below in your login shell's startup file. In zsh that file is .zprofile in the folder named by ZDOTDIR, usually your home folder. In bash use the first existing file among .bash_profile, .bash_login and .profile in your home folder. If none exists, use .profile. If Setup names a link, open the file it points to yourself. If you use fish, run fish_add_path "$HOME/.local/bin".

```
export PATH="$HOME/.local/bin:$PATH"
```

Open a new Terminal window and run command -v airk. If you remove Setup's marked lines by hand, a later repair or update does not bring them back. Uninstall removes the exact lines Setup added, when it can find them. If you changed ZDOTDIR since Setup, check the .zprofile in the old folder and remove the AIRK lines there yourself if they remain.

## Repair an installation

Run airk service repair to see what is wrong. It names each missing or changed program file and the installer that you need. Then run the installer for the installed version again, or add --installer and the path of that file to the command. On Linux also add --sha256 and the SHA-256 value from the SHA256SUMS file on the release page. If the installer finds damage it offers Repair, which places the program files again and keeps your indexes, settings and shortcut. If Setup reports a changed program file, move it to another folder before trying again. On a Mac, if a file inside AIRK.app is missing or changed, move the whole AIRK.app to another folder before the repair.

If the settings database is missing or damaged, the standalone installer can start with new settings. It shows where it keeps the old settings and index folders. For a damaged database, review and approve the change in the standalone installer. Add your folders again afterward.

If installed AIRK files were deleted by hand on Windows, running Setup again replaces the leftover AIRK Installed apps entry, sign-in startup task, user PATH entry and Start menu shortcut once Setup confirms the deleted folder and uninstaller are gone on a connected, readable drive. If that drive is disconnected or no longer exists, a folder cannot be read, or the uninstall entry was modified, Setup stops and names the exact step that unblocks it. On Linux and macOS, Setup replaces a dangling airk link and orphaned shortcut pointing to a deleted AIRK folder while leaving other commands untouched. On Linux and macOS, Setup recognizes unmounted volumes only under /mnt, /media, /run/media and /Volumes; if an AIRK copy lives on an unmounted volume mounted elsewhere, a fresh install may remove its sign-in unit and replace ~/.local/bin/airk and its rk shortcut while leaving the files on that volume untouched.

## Remove one part

Removing the extension leaves the AIRK service, the airk command and your data in place. Removing the AIRK installation leaves the extension, which then shows that AIRK is not installed. Deleting indexes and settings is always a separate choice.

## Use the portable ZIP

Extract the whole ZIP into a new folder under your user profile on Windows or your home folder on Linux and macOS. A private folder gives you write access and keeps other user accounts out. Use a real folder path and keep the extracted files together. If you use a temporary location on macOS, use /private/tmp instead of /tmp. On Windows, folders at the top of a drive, such as D:\AIRK, often inherit shared access.

On Windows, open PowerShell in the folder with the downloaded ZIP. The icacls step removes inherited access from the new folder and gives your account full control. If the destination already exists, choose a new name.

```
$zip = 'airk-@VERSION@-x86_64-pc-windows-msvc-portable.zip'
$destination = Join-Path $env:LOCALAPPDATA 'AIRK Portable @VERSION@'
if (Test-Path -LiteralPath $destination) { throw 'Choose a new destination folder.' }
Unblock-File -LiteralPath $zip
New-Item -ItemType Directory -Path $destination -ErrorAction Stop | Out-Null
icacls $destination /inheritance:r /grant:r "${env:USERDOMAIN}\${env:USERNAME}:(OI)(CI)F"
if ($LASTEXITCODE -ne 0) { throw 'Could not make the destination private.' }
Expand-Archive -LiteralPath $zip -DestinationPath $destination
Set-Location -LiteralPath $destination
.\rk.cmd open
```

On Linux, open a terminal in the folder with the downloaded ZIP and run the following. On a Mac, use airk-@VERSION@-aarch64-apple-darwin-portable.zip for Apple silicon or airk-@VERSION@-x86_64-apple-darwin-portable.zip for Intel in the first line.

```
zip=airk-@VERSION@-x86_64-unknown-linux-gnu-portable.zip
destination="$HOME/airk-portable-@VERSION@"
mkdir -m 700 "$destination" &&
  unzip "$zip" -d "$destination" &&
  cd "$destination" &&
  ./rk open
```

If Windows reports "airk: alternate streams require manual recovery", unblock the downloaded ZIP and extract it again into a new folder. If AIRK reports "airk: private object grants foreign access", choose a new destination and run the icacls step before extracting on Windows. On Linux or macOS, create the destination with mkdir -m 700 as above.

Approve each source folder in Admin. The copy keeps its indexes, settings and logs in .airk-portable. If another AIRK copy is running, stop it from its own Admin before opening this one.

Run .\rk.cmd on Windows or ./rk on Linux and macOS with open, doctor, service stop, skills list, skills show NAME or skills guide CLIENT. Other commands need an installed AIRK.

Keep the copy where it first ran. If its path or drive letter changes, move the folder back or extract a new copy and add your source folders again. Use your platform's stop command before deleting the folder.

```
.\rk.cmd service stop
./rk service stop
```
