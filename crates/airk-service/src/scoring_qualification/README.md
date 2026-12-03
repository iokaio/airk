# Workbench scoring qualification

`verify_staged` checks the signed proof against a staged native package.
`verify_installed` adds the operating system's running-image check. Both take
a runtime root, a package binding and catalog from the native owner. They
hold the verified files through admission. Callers recheck custody when
reading the returned proof.

The verifier uses the exact public-good Sigstore root already pinned by
VSIX bootstrap. The verifier checksum-checks the embedded root before use.
It uses no network, system trust store or helper process. The Windows build
can use the assembly objects distributed with the locked AWS-LC dependency
when NASM is unavailable.

Tests inject a separate synthetic root into private verifier code. To
regenerate the fixtures, run `python -B fixtures/generate.py fixtures` from
this directory with Python's `cryptography` installed. Regeneration uses
ephemeral keys and retains only public certificates, signatures and proofs.
It needs no network. Tests consume the checked-in fixture bytes.

## Downloaded Windows proof

With the exact reviewed Authenticode-signed pair staged as `airksvc.exe` and
`airk.exe`, put the downloaded proof and bundle in the runtime root's
`proofs/` directory. Pass that root in `AIRK_SCORING_VERIFY_RUNTIME`. Pass
the release producer's independently recorded package binding and exact
catalog byte paths in `AIRK_SCORING_VERIFY_BINDING` and
`AIRK_SCORING_VERIFY_CATALOG`. Use the producer's binding to check the
download against the candidate selected for admission.

Run the ignored Windows `verify_downloaded_windows_qualification` test to
exercise the native staged verifier against the embedded root. Running-image
admission is a separate installed-service check.

## Windows staging handoff

The staging workflow splits product build, hosted Authenticode signing,
native qualification and hosted proof signing. The Windows build adapter
must stage a production scoring runtime at the requested runtime directory
for the existing CI transfer verifier. The qualification adapter consumes
the final signed runtime and the hosted signing receipt digest. It verifies
the exact Windows image and runtime custody before running the reviewed
native qualification suite. Keep private inputs and raw evidence on that host.

The qualification job transfers the compact admission descriptor, catalog,
Windows evidence and two export receipts. The admitted files and SHA-256
are the inputs to the native scoring qualification producer. The same run
and attempt must supply the source-bound pair, evidence and proof. The
proof job checks producer output before requesting a Sigstore signature.
