SCR-10 packaged README drawings
Baseline 88c2813e2d437e249cfc466c8f1b9b8e46c38625
Paired excerpts contain every proposed wording change. Existing paths,
placement, security, recovery, removal and provenance sections carry over.

15 · Linux README.txt

TODAY
AIRK Service 1.9.0 â€” Linux x86-64

install.sh asks for the program folder and the index data, cache and log
locations (defaults below; a later install keeps the locations in use), then
shows what AIRK setup found. Every earlier AIRK installation is stopped and
removed with its indexes, which must be rebuilt; no source file is read,
changed or deleted, and coding agents must be reconnected. Setup asks before
it proceeds; an unattended install (--silent; --yes remains an alias) needs --acknowledge-reset when an
earlier installation is found.

After installation:

  airk service status
  airk open

Running install.sh again repairs or upgrades the installation in place and
keeps the indexes. To uninstall, run:

  airk service uninstall --yes --purge-indexes

FINISHED
AIRK Service 1.9.1 - Linux x86-64

install.sh asks for the program folder and the index data, cache and log
locations (defaults below), then shows the installation plan. If setup
finds an earlier installation to remove, the plan shows what it will remove,
including that installation's indexes. Setup asks before proceeding. For an
unattended install, use --acknowledge-reset when the plan requires removal.
After a reset, rebuild the indexes and reconnect coding agents. Source files
are preserved. Use --silent for an unattended install. --yes remains an alias.

After installation, follow the command path printed by setup. Use
airk service status to check the service. Run airk open to add a folder in
AIRK Management. When your folder is indexed, go to it and run
airk workbench --web to open the browser Workbench.
For VS Code, install the AIRK extension from the Marketplace.

To uninstall and remove the indexes, run:

  airk service uninstall --yes --purge-indexes

16 · macOS README.txt

TODAY
AIRK Service 1.9.0 â€” macOS arm64

Open "Install AIRK.command" to start setup in Terminal. No administrator
password is required. It verifies the disk image payload and the Developer ID
signature of AIRK.app before it runs anything, asks for the program folder and
the index data, cache and log locations, and shows what AIRK setup found.
Every earlier AIRK installation is stopped and removed with its indexes, which
must be rebuilt; no source file is read, changed or deleted, and coding agents
must be reconnected. Setup asks before it proceeds; an unattended run (--silent; --yes remains an alias)
needs --acknowledge-reset when an earlier installation is found.

Interactive login startup uses AIRK.app's SMAppService agent. macOS may require
approval in System Settings; setup reports login_consent_required and exits
nonzero until approval is granted. Approve it, then resume the same retained
request.

Running "Install AIRK.command" again repairs or upgrades the installation in
place and keeps the indexes. To uninstall, run:

  airk service uninstall --yes --purge-indexes

FINISHED
AIRK Service 1.9.1 - macOS arm64

Open "Install AIRK.command" to start setup in Terminal. No administrator
password is required. Setup verifies the disk image payload and the Developer
ID signature of AIRK.app before running the packaged program. It asks for the
program folder and the index data, cache and log locations (defaults below),
then shows the installation plan. If setup finds an earlier installation to
remove, the plan shows what it will remove, including that installation's
indexes. Setup asks before proceeding. For an unattended install, use
--acknowledge-reset when the plan requires removal. After a reset, rebuild the
indexes and reconnect coding agents. Source files are preserved. Use --silent
for an unattended install. --yes remains an alias.

Interactive login startup uses AIRK.app's SMAppService agent. If setup reports
login_consent_required, allow AIRK in System Settings under General, then
Login Items. Resume the same retained setup request after granting approval.

After installation, follow the command path printed by setup. Run airk open
to add a folder in AIRK Management. When your folder is indexed, go to it
and run airk workbench --web to open the browser Workbench. For VS Code, install the AIRK extension from the Marketplace.

To uninstall and remove the indexes, run:

  airk service uninstall --yes --purge-indexes

Commands and controls in the two READMEs

- gh attestation verify checks the downloaded Linux archive against the
  named repository and signer workflow. --deny-self-hosted-runners requires
  a hosted-runner attestation. This applies to attested release downloads.
- tar -xzf extracts the downloaded Linux archive. cd enters the extracted
  folder. ./install.sh starts per-user setup. --help prints its options.
- Opening Install AIRK.command runs the macOS setup wrapper in Terminal.
- --silent makes the same wrapper unattended. --yes is its existing alias.
  --acknowledge-reset records the required consent for the shown removals.
  --no-login-startup leaves login registration off. airk service start
  starts the service manually and airk service status checks its state.
- airk open opens Management. airk workbench --web opens the browser
  Workbench. The VS Code Marketplace instruction is a separate install.
- airk service uninstall --yes --purge-indexes removes this installation
  and confirmed owned indexes. --resume takes the original request path
  and continues that operation through the original wrapper.
