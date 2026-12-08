# Pinned Windows installer compiler

The 6.7.1 roster records the relative paths, lengths and SHA-256 of all 118 application files extracted from the [official immutable release](https://github.com/jrsoftware/issrc/releases/expanded_assets/is-6_7_1), along with the key used for each of 17 detached component signatures. It was transcribed from the [independently reviewed extraction comparison](../../docs/history/campaigns/simplify/one-process-ledger.md) and rehashed against the retained application files. The two public verification keys come from the same official source tag. [Publisher verification instructions](https://jrsoftware.org/inno-setup/downloads/verify)

Run `python -B scripts/inno_setup.py provision --output <fresh-private-path>` on Windows to download the exact pinned inputs and extract data to `toolchain/`. Add `--inputs <directory>` when using the three previously downloaded, pinned inputs. The provisioner invokes a pinned unpacker and the authenticated Inno signature verifier. It writes a provenance receipt and extraction log and does not run the installer. Pass the returned absolute path to the Windows packager's `--iscc` or run `python -B scripts/inno_setup.py verify --iscc <path>` to recheck it.

The current compiler receipt binds the source asset and detached signature, ISCC bytes, normalized roster bytes and Authenticode signer. FileVersion and ProductVersion are raw observations. Historical Windows receipts before 1.8.213 retain their original decoder.

Run `python -B scripts/check-windows-installer-wrapper.py --iscc <path> --output <fresh-private-path> --compile-only` to compile the inert wrapper controls without executing setup.
