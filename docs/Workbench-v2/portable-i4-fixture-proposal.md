# Windows portable I4 fixture proposal

**Security review required.** The Windows portable journey needs the real
I4 transaction to select a disposable pointer before setup or removal.
Production discovery reads the user's fixed native pointer. The existing
debug fixture redirects discovery for its admitted runtime, after the
setup point this journey needs to exercise. Keep the proposed test path
under the existing Windows, debug-build and `test-i4-fixture` gates.
[Native setup contract](../../crates/airk-service/src/setup_role/CONTRACT.md)

## Admission

- Have the harness create one owner-private local fixture and verify the
  effective human SID, default owner, directory identities and inherited
  ACLs. Use the existing `select_i4_fixture_root` validation and give the
  admitted root a private marker bound to its directory identity. Refuse
  missing, ambiguous, redirected or foreign-owned roots before pointer
  lookup. [Fixture root owner](../../crates/airk-process/src/user_folders.rs)
- Bind both the actual `airk` entry point and its private native setup and
  removal children to the same root. Admit the fixture before either image
  resolves locations, locks or predecessors. Revalidate the root and
  caller's executable inside each child. Reuse the production operation,
  inventory, signature, receipt and recovery checks. Use the existing
  detached-runtime fixture admission for on-demand service startup.
  [Portable setup owner](../../crates/airkctl/src/portable.rs)
  [Native role admission](../../crates/airk-cli/src/role_admission.rs)
- Admit only the fixture layout. Bind the portable program to
  `<root>/program`, the state to `<root>/state/control` and the pointer to
  `<root>/install-pointer/current.json`. Confine data, cache, logs, recovery
  and the source fixture to disjoint private paths under the same root.
  Bind predecessor and process discovery to that fixture. Refuse real
  profile, registry, PATH, login startup and uninstall-registration
  operations at the fixture boundary.
- Build and sign a matched debug fixture pair with the same Windows
  signature policy used by the shipping pair. The fixture uses the
  integrated scorer and the same catalog. Production images must reject
  the fixture selector. The debug journey and final artifact
  qualification have separate receipts.

## Acceptance

1. Verify the Windows portable archive and expand it under the admitted
   fixture. Place the original runtime bytes at `<root>/program` and keep
   `payload-inventory.json` beside it.
2. Run native portable setup, then start the service on demand. Capture
   the private pointer, native operation and inventory digests, service
   identity and one Search result with an observed successful INT8
   rerank. Use private source fixtures and local inference.
3. Stop and settle the owned service before replacement. Exercise the
   Workbench clean break with the current CLI's explicit purge consent.
   Preserve the receipt and use the second verified archive only after
   the first removal settles. Show the changed install ID, empty catalog
   before indexing and the source fixture's unchanged bytes. Record the
   keep-data case as unexercised while the CLI requires purge.
4. Remove the successor through native uninstall and verify its processes,
   program and pointer settle. Use a distinct explicit purge case to
   verify consent and retain the source fixture.
5. Exercise refusals for a changed inventory, redirected root, real
   pointer, foreign operation, incompatible installer route and an
   OS execution denial. Preserve the operation's original private
   recovery files on unknown outcomes. Report each unexercised case
   separately from a pass.

The guarded admission requires a debug Windows client and service with
`test-i4-fixture`, both approved by C10. The harness stamps its fresh
root with `airk_ipc::portable_fixture::mark` before creating private
`install-pointer`, `program`, `recovery` and `driver` directories. Setup
and start use the installed signed client. Before uninstall, the harness
places a byte-identical signed client at `driver/airk.exe` and invokes it
with the same fixture selector. This lets the native removal child
observe its living launcher without keeping the program copy open.
The integrated signed pair and completed journey remain pending.
