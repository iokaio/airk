# Install AIRK @VERSION@

AIRK comes in three forms for each platform. Each one works offline and needs nothing else from AIRK.

- VS Code package (.vsix): the extension with AIRK setup inside it.
- Standalone installer: the AIRK service, the airk command and the browser pages. VS Code is not needed.
- Portable ZIP: run AIRK from an extracted folder. Follow Use the portable ZIP below.

The VS Code package and the standalone installer share one AIRK installation. Use either first. The second one finds the installation and reuses it. For new storage, Setup creates the index, service state, cache and log folders below trim in the chosen parent folders. For the exact paths after setup, run airk doctor --json and look under data.location.

## Install the standalone package on a Mac

Open the AIRK disk image. For AIRK 1.10.4 or later, double-click Install AIRK. Review the folders before you select Install. When setup finishes, choose Open AIRK Management to add or review your folders.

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

Use airk after installation. If you used the Install AIRK app, open Try AIRK in Terminal to see the full commands. The Terminal installer also offers the optional rk shortcut.

Keep the setup window open until you have copied the full commands. They work in new Terminal windows. Try typing airk in a new window first. If it works already, you can stop here. If another command uses the name airk, keep using the full commands from Setup.

Terminal uses zsh by default on current Macs. To see what this window uses, paste this line and press Return. The name usually ends in zsh or bash.

```
printf '%s\n' "$0"
```

For zsh, if Setup shows the usual link in ~/.local/bin, paste this line once to add that folder to the file zsh reads when it opens.

```
printf '\n%s\n' 'export PATH="$HOME/.local/bin:$PATH"' >> "$HOME/.zshrc"
```

If Setup shows a different export PATH line, open the file with this command, then paste the exact export PATH line from Setup at the end and save.

```
touch "$HOME/.zshrc" && open -e "$HOME/.zshrc"
```

For bash in Terminal, paste this block to open the first of its startup files that exists, or create ~/.bash_profile.

```
file="$HOME/.bash_profile"
for candidate in "$HOME/.bash_profile" "$HOME/.bash_login" "$HOME/.profile"; do
  if [ -r "$candidate" ]; then file=$candidate; break; fi
done
touch "$file" && open -e "$file"
```

If you have the usual link in ~/.local/bin, paste this line at the end of the file and save. If Setup gives you a different folder, use its export PATH line instead.

```
export PATH="$HOME/.local/bin:$PATH"
```

For either shell, open a new Terminal window and run command -v airk. It should show the link or the program from the full command. To undo the change, open the same file, remove the line you added, save and open a new window. Setup does not edit these files.

## Repair an installation

Run airk service repair to see what is wrong. It names each missing or changed program file and the installer that you need. Then run the installer for the installed version again, or add --installer and the path of that file to the command. On Linux also add --sha256 and the SHA-256 value from the SHA256SUMS file on the release page. If the installer finds damage it offers Repair, which places the program files again and keeps your indexes, settings and shortcut. If a program file was changed, setup names the file and stops. Move that file away and run the installer again.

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
