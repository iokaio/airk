# Coding-agent MCP setup

In Admin or VS Code Management, open **Agent setup**. Select your client and the folder or group where it should start searching. The page reviews AIRK's entry in your personal client settings, tests it against AIRK and manages optional skills. Start or reload your agent in its own client after saving. Under **Service startup**, review **Start AIRK when I sign in** and **Keep running for agents**. An explicit Stop stays in effect until you start AIRK again with `airk service start`.

## Select scope and provision the actual client

1. In Admin under **Folders**, turn on **Available to AI agents** for the folders you want to share. Use **Manage exceptions** to keep particular subfolders closed. You can make the same edits with `airk folder edit`.
2. Choose a client in **Agent setup**. From the CLI, use `airk mcp connect codex --in folder:Payments` to review and save an entry. The CLI client names are `codex`, `claude`, `vscode`, `copilot`, `grok` and `antigravity`. Add `--project-folder <path>` for Codex, Claude Code or VS Code project settings.
3. Compare the proposed edit with the existing entry. For scripted review use `--preview`, then apply that review with `--apply <request-id>`. If you prefer to edit by hand, `airk mcp config codex --in folder:Payments` prints the entry and its destination. To remove AIRK's entry, use `airk mcp disconnect codex`, with the same project selector if you used one.
4. Run `airk mcp test codex` to test the entry. It checks service, address, access, index and reading in order, then reports the first step that could not pass. Use the same project selector if applicable. Reload the client and check that it sees the [six AIRK tools](../interfaces/mcp.md).

AIRK preserves unrelated settings. It applies the reviewed file edit as one replacement, refuses if the file changed, and provides manual configuration when it cannot safely write. AIRK no longer stores private backups of displaced entries. Vendor commands shown in setup are text for you to run in the client. [Decision 190](../../campaigns/workbench-v2/decisions.md#decision-190--airk-only-helps-to-install-its-mcp-entry-and-its-skills)

The MCP entry sends the selected starting scope in `X-AIRK-Scope`. When the entry does not name a scope, AIRK can use the saved default for the client's workspace. Set it with `airk group default --workspace <path> --in folder:Payments`. AIRK returns `scope_required` when it cannot resolve either source. The starting scope does not change which folders and paths are shared.

Run `airk mcp status` to see the current `http://127.0.0.1:<port>/mcp` URL and saved defaults. Regenerate an entry if the port changes. The endpoint takes no token and ignores the Authorization header. The gateway checks that the caller is on loopback and runs under the same OS account. Admitted clients can request evidence from folders shared with agents. The client connects directly to AIRK. Run `airk service start` if the service is stopped.

## Optional skills

Use **Agent setup** to view and manage AIRK skills. On the command line, `airk skills list` lists them, `airk skills show <name> --guide` prints a guide and `airk skills install codex --recommended` reviews an installation. A client can also read the guides through `airk_help` without installing them. Skills use the client's existing AIRK access.

## Standalone onboarding without VS Code

Install AIRK with the standalone installer and run `airk open admin`. Add a folder, share it with agents and follow [the setup steps above](#select-scope-and-provision-the-actual-client). For the portable ZIP, follow the [portable instructions](../../../installers/guide/installation.md#use-the-portable-zip) and open **Agent setup** in Admin. The command-line agent setup requires an installed AIRK.

## Earlier installations

The following configurations and verification records describe the versions named in their headings.

### Client classification for 1.8.14 (8 November 2026)

This matrix classifies all fifteen entries in AIRK's client catalog. **Implemented**
means AIRK emits the HTTPS configuration and protected credential reference; it
does not mean the named client has passed a scoped connection test. **Blocked**
means current HTTPS setup returns `http_client_compatibility_unverified` without
rewriting the existing configuration. For blocked clients, URL fields, trust,
credential storage, configuration location and reconnect behavior remain
unverified; historical stdio formats do not qualify those fields.

| Client | Current AIRK adapter / configuration location | Actual connecting-process evidence | Qualification still required |
| --- | --- | --- | --- |
| VS Code / Copilot Chat | Implemented: workspace `.vscode/mcp.json`; `servers.airk`, HTTP `url`, Authorization command input and top-level `inputs`. Built-in provider uses the same enrolled native authority. | Code **1.145.2** actual LocalProcess MCP host attempted connection on sealed debug **r24** and refused the certificate before tool discovery; the fixture issuer was absent from CurrentUser Root. Earlier installed-extension journeys exercise AIRK's own provider clients and retain that separate scope. | Review/provision actual host trust, then prove Code/Copilot initialization, tool discovery, scoped reads and reconnect against the final artifact on each claimed OS. |
| Claude Code | Implemented: project `.mcp.json`; `mcpServers.airk`, `type: "http"`, literal `url`, environment-reference Authorization header. | Windows **2.1.118** actual connecting-process acceptance passed on sealed native debug **r25**: credential-authenticated scoped reads, reconnect, additive trust and wrong-issuer rejection. Sources were preserved and native Stop completed; no model turn or OS trust mutation. Receipts `resume-actual-claude-r25-r1.json` / `resume-actual-claude-r25-result-r1.json` are recorded in the [implementation ledger](../../research/one-airk-implementation.md). Claude's control projection omits MCP `isError`, limiting that observation. | Repeat against the final optimized artifact and each other claimed OS; Windows debug acceptance is not release or cross-platform qualification. |
| Codex | Implemented: project `.codex/config.toml`; `mcp_servers.airk.url`, `bearer_token_env_var`, nested `http_headers`. | Windows **0.164.0-alpha.11.1** actual app-server acceptance passed on sealed native debug **r24**: 29 tools, credential-authenticated status/source reads with original publication, crossed-project refusal, fresh-process reconnect with unchanged configuration/authority, and preserved additive trust. An untrusted issuer received zero HTTP requests or Authorization headers. All owned clients exited and native Stop completed; no model turn or OS trust mutation. The earlier fictional TLS spike retains its separate scope. | Repeat against the final optimized artifact and each other claimed OS; debug acceptance is not release or cross-platform qualification. |
| Cursor | Blocked; HTTPS adapter unverified. | None retained for 1.8.14 HTTPS. | Complete trusted HTTPS/client qualification. |
| Gemini | Blocked; HTTPS adapter unverified. | None retained for 1.8.14 HTTPS. | Complete trusted HTTPS/client qualification. |
| Antigravity | Blocked; HTTPS adapter unverified. | None retained for 1.8.14 HTTPS. | Complete trusted HTTPS/client qualification. |
| Cline | Blocked; HTTPS adapter unverified. | None retained for 1.8.14 HTTPS. | Complete trusted HTTPS/client qualification. |
| Roo | Blocked; HTTPS adapter unverified. | None retained for 1.8.14 HTTPS. | Complete trusted HTTPS/client qualification. |
| Junie | Blocked; HTTPS adapter unverified. | None retained for 1.8.14 HTTPS. | Complete trusted HTTPS/client qualification. |
| Copilot CLI | Blocked; HTTPS adapter unverified. | None retained for 1.8.14 HTTPS. | Complete trusted HTTPS/client qualification. |
| OpenCode | Blocked; HTTPS adapter unverified. | None retained for 1.8.14 HTTPS. | Complete trusted HTTPS/client qualification. |
| OpenCode v2 | Blocked; HTTPS adapter unverified. | None retained for 1.8.14 HTTPS. | Complete trusted HTTPS/client qualification. |
| Kilo | Blocked; HTTPS adapter unverified. | None retained for 1.8.14 HTTPS. | Complete trusted HTTPS/client qualification. |
| Amazon Q | Blocked; HTTPS adapter unverified. Historical connection details are not automatic modern setup. | None retained for 1.8.14 HTTPS. | Complete trusted HTTPS/client qualification. |
| Windsurf | Blocked; HTTPS adapter unverified. Historical connection details are not automatic modern setup. | None retained for 1.8.14 HTTPS. | Complete trusted HTTPS/client qualification. |

Source owners are the [extension client catalog and serializers](https://github.com/iokaio/airk/blob/v1.9.0/packages/vscode/src/model.ts),
[native setup (payload installation only since local trust plan B)](../../../crates/airk-cli/src/main.rs),
[owned configuration locations](../../../crates/airk-ipc/src/agent_clients/locations.rs),
[Codex and Claude configuration editors in `airk`](../../../crates/airk-ipc/src/agent_clients/edit.rs) and
[Claude project configuration](../../../crates/airk-ipc/src/agent_clients/edit.rs).
The [implementation ledger](../../research/one-airk-implementation.md) retains the
dated Codex TLS spike and installed-extension evidence with their original
artifact identities. Unsupported clients stay blocked; classification completes
the inventory, not the remaining C2 acceptance.

The failed Code host attempt refused the then-current loopback HTTPS
certificate. Since local trust plan C (23 November 2026) loopback is plain HTTP,
so that failure class no longer applies; the Code host still needs its own
acceptance run.

The classification above is dated: since U110 the implemented adapters write
only the URL and mode header, and since local trust plan C that URL is
`http://`; the credential- and trust-related evidence columns describe the
earlier configuration. AIRK can refresh its owned endpoint definition after
native discovery; external clients may require their own reload or reconnect.
Existing client processes do not load a new configuration when a file is
saved.

Recognized owned-file migration preserves comments, other servers, disabled
settings and tool policies. Exact file preimages, editor versions, unsaved edits,
canonical paths and authorization are checked around saves. Custom entries and
user-wide/client-private state need review. No raw token, private key or
`credential_file` contents belong in tracked files or copied snippets. See the
[configuration templates](../../../examples/mcp/README.md).

Qualify the process which will connect. A host cannot reach a container's private loopback merely by copying its URL.

## Native setup output

### Standalone onboarding without VS Code

For portable use, follow the [portable instructions](../../../installers/guide/installation.md#use-the-portable-zip) and approve your source folders in Admin. The portable launcher provides `open`, `doctor`, `service stop` and the forms of `skills` that only read: `skills list`, `skills show NAME` and `skills guide`.

For managed agent setup, install [AIRK Service](service-installation.md). Use `airk mcp connect` with a supported client name, or `airk mcp config` to get an entry to install manually. Follow the review and verification for that client. [Agent commands](../../cli-reference.md#airk-mcp-connect) · [Published packages](../../releases/release-1.9.0.md#platforms-and-packages)

### Historical pre-split onboarding (November 2026)

> **Split Phase 4 (non-shippable interim).** `airksvc` is now the service only and
> `airk` is the CLI. Guided `setup` and `uninstall` below are reachable only
> as `airksvc __airk_role setup-interim setup …` and `… setup-interim uninstall …`
> until the Phase 7 setup role and installer replace them; the installers are
> being reworked under the [split plan](../../split/split-plan.md) (Phases 6–7).
> Client setup is `airk mcp connect`, which writes only the
> endpoint URL; the grant and credential steps of the interim `setup` described
> below predate U110 and are not needed for MCP access. Since 23 November 2026
> (local trust plan B) `setup` installs a reviewed payload only and enrolls no
> client, and `airk agents launch` is removed; the setup steps below that
> name clients, scopes, connections or launch are history.

Standalone Windows, macOS and Linux installer support is implemented in source for the CLI and native
MCP/HTTP service only. They do not install a VSIX or VS Code extension, run Code
actions, or require VS Code. The extension remains a separate optional
distribution. The intended path is native installation, then guided `setup`
and reviewed client enrollment. Installer signing, native installed journeys and
GitHub release-asset verification remain pending; no published installer is
claimed in that pre-split record. See [native signing](../../development/native-signing.md) and the
[release workflow](../../development/release-workflow.md).

The pending standalone release assets use these names (`<version>` is the
published release version; names alone do not establish availability):

| Platform | Installer asset | Intended entry point |
| --- | --- | --- |
| Windows x64 | `airk-<version>-x86_64-pc-windows-msvc-installer.exe` | Per-user native installer, then guided CLI setup |
| macOS Apple Silicon | `airk-<version>-aarch64-apple-darwin-installer.dmg` | Mount, open **Install AIRK.command** in Terminal |
| macOS Intel | `airk-<version>-x86_64-apple-darwin-installer.dmg` | Mount, open **Install AIRK.command** in Terminal |
| Linux x64 | `airk-<version>-x86_64-unknown-linux-gnu-installer.tar.gz` | Extract, run `./install.sh` |

Windows packaging uses the existing Azure signing method for the installer and
uninstaller as well as the native payload. Its per-user Installed Apps uninstall
entry delegates to native cleanup first; an incomplete native result must not
be reported as successful removal. The Mac disk images use the
existing Developer ID Application identity, accepted notarization and a stapled
ticket; they do not need a new Developer ID Installer certificate. The native
app remains inside its signed bundle. Linux remains unsigned by an OS signing
identity; its GitHub artifact-attestation integration verifies workflow provenance.
Verify the exact downloaded artifact using the [release verification guide](release-verification.md)
before running it. Actual signed/notarized installer and published-attestation
verification remain pending. These installers install no OS trust and do not
silently replace existing client configuration; an upgrade from an HTTPS build
removes only the AIRK CA the old setup installed.

Packaging contracts passed 77/77 and release/site contracts 51/51 with mocked
platform tools. Those checks do not compile, sign or install an actual installer,
and no published installer or attestation is claimed. Retained actual-client
acceptance in the matrix above keeps its original older debug identity.

Guided setup is implemented in the working tree; validation and installed
acceptance are pending. In a terminal, the interim `setup` asks which supported client
(Claude Code or Codex) and index scope to use. It discovers/starts the native
service, lists native indexes/index sets or offers explicit creation, reviews
scope, then requests native grants and credential references. Opening a folder
is not authorization to index it.

Setup prints the exact approved installed executable as `cli_executable`, with
setup/uninstall instructions. Native `setup` does not edit `PATH` or add an
MCP proxy. In the examples below, use that full path unless terminal integration
is available. The standalone Windows Inno package separately adds its literal
verified `{app}\runtime` directory to HKCU user `PATH` after native setup
succeeds. It preserves raw manual/variable-bearing entries and `REG_SZ`/
`REG_EXPAND_SZ` type, using a durable pending-to-owned receipt; its uninstall
removes only the exact owned literal after confirmation and successful native
uninstall. Existing terminals keep their inherited environment. See the
[Windows installer](../../../installers/windows/README.md). Actual Inno/registry
round-trips and signing remain unqualified; mocked/static tests do not establish
them. VSIX terminal integration has its separate reviewed ownership path.
On macOS, the printed executable is the installed copy, so the disk image can
be ejected after successful installation without editing PATH.

```console
airksvc __airk_role setup-interim setup
airksvc __airk_role setup-interim setup --client codex --project <native-project-id> --yes --launch
airksvc __airk_role setup-interim setup --client claude --create-root <source-folder> --storage <index-storage> --name <index-name> --yes --launch
airksvc __airk_role setup-interim uninstall
```

Without a terminal, supply `--client`, explicit `--project` or `--index` IDs and
`--yes`; `--index` can be repeated for a reviewed selection. `--create-root` uses
the native index-setup owner; `--storage`, `--name` and `--watch` are explicit
creation choices. Watching defaults to off. Index-job acceptance and search
readiness remain separate.

Installer bootstrapping pairs `--runtime-source <bundled-payload>` with
`--approved-sha256 <distributor-pinned-manifest-digest>`. The signed or attested
distribution supplies that pin; hashing arbitrary downloaded bytes does not
create approval. `--install-only --yes` installs without client enrollment.
Replacing a prior installation starts a fresh catalog. Use
`airk service uninstall --yes --purge-indexes` to stop the service and remove the
owned installation, indexes and local state. Source files stay in place. Wait
for the original removal receipt, then install, add and index the intended
sources, and reconnect clients with fresh authority.
[Workbench clean reinstall](service-installation.md#workbench-clean-reinstall)

The native credential owner creates the bearer secret in an owner-protected
file. Setup returns complete native receipts and references without printing
the secret. `--launch -- <client-arguments>` starts the selected installed client
in the foreground with child-only credential variables.
Claude receives a private per-session MCP configuration; Codex receives a
per-process AIRK override and `--no-daemon`, so an older shared daemon cannot miss
the new environment. Existing project files and unrelated client settings remain
unchanged. Without `--launch`, use the returned provisioning instructions for the
actual process; saving project JSON does not update an existing process.
Current VS Code setup uses the loopback endpoint directly. The headless
launch flow described above kept its bearer out of project configuration.

After an [upgrade rebuild](upgrade-rebuild-fallback.md), old client files and
credentials remain preserved but their original namespace does not grant access
to the successor. Review and enroll the replacement scope explicitly; do not
reuse an old namespace or silently broaden the client selection.

### Connect from a terminal

From the command line, write the entry and, optionally, a workspace default:

```console
airk mcp connect codex --in <folder or group>
airk group default --workspace <abs-folder> --in <folder or group>
airk search "<query>" --in <folder or group>
```

`--in` takes a name or a stable ID, and `folder:NAME` or `group:NAME` when one
name means both. Without `--in`, `airk search` in a workspace folder uses that
folder's saved default.

## Actual verification

The endpoint is plain HTTP on `127.0.0.1`: no client trusts a certificate for
it and no OS trust store changes. The loopback listener, Host and `Origin`
checks and the Admin browser guard remain; see
[what still guards the API](../interfaces/local-http-api.md#what-still-guards-the-api).

Retry the actual client's connection after connecting. Hosts can cache
configuration or environment; use their actual result and refresh controls, without claiming a
saved file applied it. Require initialization and `tools/list`, then `index_status`
and a scoped read citing an original source path and indexed revision. Deferred
discovery can delay visibility. A badge, valid config or extension-side probe
alone does not prove that another agent loaded the connection. Preserve native
failure/retry receipts and repeat only reads authorized by their exact contract.
CLI, Workbench and MCP retain complete canonical results and the resolved
scope (`structuredContent.read_scope`).

Project instruction buttons still open existing `AGENTS.md`, `CLAUDE.md` or
GitHub Copilot instructions without overwriting unsaved edits; missing files
become unsaved drafts for review. Instructions do not alter permissions, client
approval policies, MCP configuration or scope.

See [index setup](service-project-setup.md), [the developer API](../interfaces/mcp-developer-guide.md),
[interface parity](../interfaces/read-interface-parity.md), and [the implementation plan](../../history/campaigns/one-airk/one-airk.md).
