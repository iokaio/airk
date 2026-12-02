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
