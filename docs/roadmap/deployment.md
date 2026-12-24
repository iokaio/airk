# Deployment after 1.9: WSL, Linux and the container

This is a proposal for after the 1.9 release. Nothing here is done for 1.9. The owner approves each item before work starts.

## Where 1.9 stands

| Platform | How a user gets AIRK in 1.9 | Gaps |
| --- | --- | --- |
| Windows | Signed installer or portable zip, plus the VS Code extension | None for this proposal |
| macOS | Signed and notarized installer or portable archive, for Apple silicon and Intel | Portable setup needs `/private/...` paths instead of `/tmp`, `/var` and `/etc`. The package instructions say so. |
| Linux | A Linux installer and a portable archive. The installer registers a systemd user unit for login startup. In Trim, run `./rk open` from the extracted archive. Portable startup leaves login registration alone. | No `.deb`, `.rpm` or other distribution package, and no repository to update from |
| WSL | Nothing is documented. In practice, the user installs the Linux portable archive inside the distribution. | See below |
| Container | No published image. `docs/operations.md`, "One-container deployment", builds one from a checkout with `docker compose up -d --build`. | See below |

## WSL

**What a user hits today:**
- **No instructions.** Nothing tells a WSL user to use the Linux archive.
- **Login startup:** the Linux installer uses a systemd user unit, which requires systemd in the distribution (`/etc/wsl.conf`, `[boot] systemd=true`). Recent Ubuntu images turn it on, but not every distribution does. Portable setup leaves login startup alone. Without the user unit, start the service by hand after each WSL boot.
- **Two installs:** a Windows AIRK and a WSL AIRK are separate installations, with separate indexes. Nothing explains which one the Windows-side and WSL-side tools talk to:
  - VS Code in WSL remote mode runs the extension inside WSL, so it uses the Linux service;
  - Windows-side VS Code uses the Windows service.
- **Paths across the boundary:** indexing Windows folders from WSL (`/mnt/c/...`) works through the 9P file share, but it's slow, and file-change notifications are unreliable there. Users should keep the folders they index inside the WSL filesystem.
- **No tested path.** The release qualification uses WSL for Linux test runs. The WSL installed-archive check was dropped for 1.9 as too rare.

**Proposal:**
1. Add an "Install in WSL" section to `docs/product/setup/service-installation.md` and to bundled Help. It covers:
   - using the Linux archive;
   - enabling systemd for login startup;
   - keeping indexed folders inside the WSL filesystem;
   - that Windows and WSL installs are separate, and which clients use which.
2. Teach the Linux installer to detect WSL and explain the login-startup options when systemd is unavailable.
3. Restore an installed WSL smoke test in the release qualification: install the archive, start the service, index, search, restart and uninstall.
4. Later, as an option: let the Windows VS Code extension detect a WSL installation and offer to use it, with the scope made explicit.

## Linux

**What a user hits today:**
- They have to find, download and extract a portable archive, with no package manager integration, no updates through the package manager, and no desktop entry.
- Login startup depends on a systemd user session. Headless servers, and distributions without systemd, need manual setup.

**Proposal:**
1. **Publish a `.deb` and an `.rpm`** that install the same per-user portable payload, or a system location with a per-user setup step, and that declare the runtime dependencies.
2. **Signed packages and a package repository** (apt and dnf), so users get updates through their package manager. The release workflow signs and publishes them alongside the archive.
3. **Document the non-systemd setups:** running the service under the user's own supervisor, or starting it by hand, and how the Linux installer handles a missing systemd user session.
4. Add a regression when the plain writer enforces configured quotas. Any hosted quota job would need a new decision under the model-only release canary. [Quota follow-up](ui-known-issues.md)

## Container

**What a user hits today:**
- **No published image.** Users must clone the repository and build the image themselves.
- **Source-build instructions:** the [operations guide](../operations.md#one-container-deployment) covers Compose, service indexing, scoped reads and the container-local HTTP endpoint.
- **Operator guidance pending:** upgrades, backups and resource limits.
- **The Linux file-cache known issue matters most here:** a long-running container may count reclaimable file cache as used memory.

The owner retained the Dockerfile for source builds. No registry image or hosted container build is planned. For an optional local build and isolation, restart and teardown checks, follow the [contributor instructions](../../CONTRIBUTING.md). Document upgrade, backup and resource limits for self-hosters. Investigate cache accounting if users report the Linux memory issue. [Decision 107](../campaigns/workbench-v2/decisions.md) · [Linux memory issue](../campaigns/workbench-v2/known-issues.md#linux-file-cache-and-memory)

## Order of work

1. The WSL install section.
2. Detecting WSL and missing systemd in the Linux installer.
3. Linux packages and a repository.
4. Document operation of the source-built container. Revisit Linux cache accounting if users report it.
