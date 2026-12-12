# SPDX-License-Identifier: Apache-2.0
"""Capture Windows Cargo and libtest pretty output against a tiny local fixture."""

import argparse
import os
from pathlib import Path
import subprocess


MANIFEST = """# SPDX-License-Identifier: Apache-2.0
[package]
name = "airk-receipt-capture"
version = "0.0.0"
edition = "2024"
publish = false

[features]
compile-error = []

[workspace]
"""

LIBRARY = """// SPDX-License-Identifier: Apache-2.0
#[cfg(feature = "compile-error")]
fn fail_to_compile() {
    let _ = missing_value;
}

#[cfg(test)]
mod tests {
    #[test]
    fn roundtrip_extra() {}

    #[test]
    #[ignore = "requires a local service"]
    fn ignored_case() {}

    #[test]
    fn fail_fast() {
        panic!("intentional receipt capture failure");
    }
}
"""

INTEGRATION = """// SPDX-License-Identifier: Apache-2.0
mod tests {
    #[test]
    fn roundtrip() {}

    #[test]
    fn fail_fast() {}
}
"""

CASES = (
    ("merged-hook-failure", ("--lib", "tests::fail_fast", "--", "--exact"), 101),
    ("zero", ("--lib", "tests::roundtrip", "--", "--exact"), 0),
    ("two-executables", ("--tests", "tests::roundtrip", "--", "--exact"), 0),
    ("substring", ("--lib", "roundtrip"), 0),
    ("ignored", ("--lib", "tests::ignored_case", "--", "--exact"), 0),
    ("fail-fast", ("--tests", "tests::fail_fast", "--", "--exact"), 101),
    ("compile-failure", ("--lib", "--features", "compile-error"), 101),
)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--toolchain", required=True)
    parser.add_argument("--fixture", required=True, type=Path)
    args = parser.parse_args()

    root = args.fixture.resolve()
    target = Path(os.environ["CARGO_TARGET_DIR"]).resolve()
    if not target.is_dir() or set(path.name for path in root.iterdir()) != {"src", "tests"}:
        parser.error("supply an existing target and a fresh fixture with src and tests directories")
    for name, contents in (("Cargo.toml", MANIFEST), ("src/lib.rs", LIBRARY),
                           ("tests/roundtrip.rs", INTEGRATION)):
        with (root / name).open("x", encoding="utf-8", newline="\n") as stream:
            stream.write(contents)

    cargo = ("cargo", f"+{args.toolchain}")
    revision = subprocess.check_output((*cargo, "--version"), text=True, cwd=root).strip()
    compiler = subprocess.check_output(("rustc", f"+{args.toolchain}", "--version"),
                                       text=True, cwd=root).strip()
    print(f"{revision}\n{compiler}")
    for label, selectors, expected in CASES:
        command = ("cargo", "test", "--offline", "--color", "never", *selectors)
        merged = label == "merged-hook-failure"
        result = subprocess.run(command, cwd=root, text=True, encoding="utf-8",
                                stdout=subprocess.PIPE,
                                stderr=subprocess.STDOUT if merged else subprocess.PIPE,
                                env={**os.environ, "CARGO_TERM_COLOR": "never", "RUSTUP_TOOLCHAIN": args.toolchain}, check=False)
        print(f"\n[{label}] exit {result.returncode}\n{' '.join(command)}")
        streams = (("merged", result.stdout),) if merged else (
            ("stdout", result.stdout), ("stderr", result.stderr))
        for stream, output in streams:
            public = output.replace(str(root), "<fixture>").replace(str(target), "<target>")
            print(f"--- {stream} ---\n{public}", end="")
        if result.returncode != expected:
            raise SystemExit(f"{label}: expected exit {expected}, got {result.returncode}")


if __name__ == "__main__":
    main()
