# SPDX-License-Identifier: Apache-2.0
"""Qualify explicitly supplied local providers through AIRK's public CLI; no installs."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ["binary", "lsp", "ctags"]:
        parser.add_argument(f"--{name}", type=Path, required=name == "binary")
    args = parser.parse_args()
    assert args.lsp or args.ctags, "Supply at least one explicit local provider"
    binary = args.binary.resolve(strict=True)
    qualified = []
    environment = {**os.environ, "AIRK_USAGE_MODE": "disabled"}
    with tempfile.TemporaryDirectory(prefix="airk-provider-cli-") as temporary:
        # Native readers refuse a temporary parent behind a link (Darwin /var).
        base = Path(temporary).resolve(strict=True)
        root = base / "sources"
        (root / "src").mkdir(parents=True)
        source = root / "src/lib.rs"
        source.write_text("pub fn one() -> u32 { 1 }\npub fn two() -> u32 { one() }\n", encoding="utf-8")
        (root / "Cargo.toml").write_text('[package]\nname="airk_provider_smoke"\nversion="0.1.0"\nedition="2021"\n', encoding="utf-8")
        original_source = source.read_bytes()

        def call(*command, succeeds=True):
            result = subprocess.run([str(binary), "--root", str(root), "--data-dir", str(base / "state"),
                                     "--collection", "providers", *map(str, command)], env=environment,
                                    capture_output=True, timeout=180)
            assert (result.returncode == 0) == succeeds, (command, result.stderr.decode(errors="replace"))
            return json.loads(result.stdout) if succeeds else None

        call("index")
        for adapter in ["lsp", "ctags"]:
            program = getattr(args, adapter)
            if not program:
                continue
            request = {"command": {"program": str(program.resolve(strict=True)), "args": [], "timeout_ms": 120000},
                       "producer": f"fixture-{adapter}", "producer_version": "explicit-local-test",
                       "build_inputs": ["Cargo.toml"], "paths": ["src/lib.rs"]}
            request_path = base / f"{adapter}.json"
            request_path.write_text(json.dumps(request), encoding="utf-8")
            published = call("analysis", adapter, "--request", request_path)
            facts = call("outline", "src/lib.rs", "--max-bytes", "65536")["facts"]
            imported = [fact for fact in facts if fact.get("code", {}).get("producer") == request["producer"]]
            assert {"one", "two"} <= {fact["name"] for fact in imported}, (adapter, facts)
            assert any(fact.get("code", {}).get("basis") == "syntax" for fact in facts), "Native evidence lost"
            symbol = next(fact["code"]["symbol_id"] for fact in imported if fact["name"] == "one")
            calls = call("relationships", symbol, "--kind", "call")["relationships"]
            assert bool(calls) == (adapter == "lsp"), calls
            assert source.read_bytes() == original_source
            assert not (root / "target").exists() and not (root / "Cargo.lock").exists()
            source.write_bytes(original_source + b"// changed source\n")
            call("analysis", adapter, "--request", request_path, succeeds=False)
            assert call("status")["generation"] == published["status"]["generation"]
            call("index")
            assert not any(fact.get("code", {}).get("basis") == "imported" for fact in call("outline", "src/lib.rs")["facts"])
            source.write_bytes(original_source)
            call("index")
            qualified.append(adapter)

    print("Local provider CLI qualification passed: " + ", ".join(qualified) + "; native evidence, provenance, original sources, stale rejection and reindex invalidation.")


if __name__ == "__main__":
    main()
