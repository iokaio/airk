# SPDX-License-Identifier: Apache-2.0
"""Measure real brokered code queries and source publications on an original bounded corpus."""
import argparse
import importlib.util
import json
from pathlib import Path
import platform
import time

spec = importlib.util.spec_from_file_location("airk_service_fixture", Path(__file__).with_name("check-service-clients.py"))
clients = importlib.util.module_from_spec(spec)
spec.loader.exec_module(clients)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True, help="Main executable in the verified runtime pair")
    parser.add_argument("--airkctl", type=Path, help="A split pair's own airkctl (verified; derived from the pair when omitted)")
    parser.add_argument("--files", type=int, default=64)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    if not 2 <= args.files <= 2048:
        parser.error("files must be 2..2048")
    binary = args.binary.resolve(strict=True)
    observations = []
    with clients.owned_client_fixture() as temporary:
        base = Path(temporary).resolve(strict=True)
        root, state = base / "sources", base / "index-data"
        root.mkdir()
        state.mkdir()
        for number in range(args.files):
            dependency = (
                "export function sharedQuery(input: string): string { return input; }\n"
                if number == 0 else "import { sharedQuery } from './module_0000';\n"
            )
            (root / f"module_{number:04}.ts").write_text(
                dependency + f"export class Service{number} {{\n  perform{number}(input: string): string {{\n"
                "    return sharedQuery(input);\n  }\n}\n", encoding="utf-8")
        fixture = clients.Fixture(binary.parent, base, cli=args.airkctl)
        assert fixture.binary == binary
        def measured(label, operation):
            started = time.perf_counter_ns()
            value = operation()
            observations.append({"operation": label, "elapsed_us": (time.perf_counter_ns() - started) // 1000,
                                 "response_utf8_bytes": len(json.dumps(value).encode())})
            return value
        def status(label):
            return measured(label, lambda: fixture.published_status("benchmark"))

        def direct_query(label):
            def run():
                return fixture.agent_read("benchmark", "search", {"query": "perform0", "kind": "definition", "match": "exact"})
            return measured(label, run)["result"]["output"]["results"]

        def incoming_calls():
            arguments = {"target": "sharedQuery", "focus": "callers", "limit": 100, "max_bytes": 65536}
            rows = []
            while True:
                reply = fixture.agent_read("benchmark", "related_code", arguments)
                rows.extend(row for row in reply["result"]["output"]["relationships"] if row["support"] == "call")
                if len(rows) >= min(args.files, 100) or not reply.get("continuation"):
                    return rows
                arguments["continuation"] = reply["continuation"]
        try:
            fixture.start()
            fixture.register("benchmark", root, state)
            fixture.configure("benchmark", {"operation": "vectors", "enabled": False})
            fixture.configure("benchmark", {"operation": "detail", "level": "detailed"})
            measured("index_initial", lambda: fixture.job("benchmark", "index"))
            initial = status("status_initial")
            assert initial["files"] == args.files
            measured("index_unchanged", lambda: fixture.job("benchmark", "index"))
            assert status("status_unchanged")["publication"] == initial["publication"]
            for label in ("first_direct_query", "repeated_direct_query"):
                result = direct_query(label)
                assert len(result) == 1 and result[0]["path"] == "module_0000.ts"
            edges = measured("incoming_call_candidates", incoming_calls)
            assert len(edges) == min(args.files, 100)
            assert all(row["citations"] and row["target_citations"] for row in edges)
            (root / "module_0000.ts").write_text("export function replacement() {}\n", encoding="utf-8")
            measured("index_changed", lambda: fixture.job("benchmark", "index"))
            assert not direct_query("stale_definition_check")
            (root / "module_0000.ts").unlink()
            measured("index_deleted", lambda: fixture.job("benchmark", "index"))
            final_status = status("status_final")
            assert final_status["files"] == args.files - 1
            report = {"schema": "airk-code-benchmark/2", "platform": platform.platform(),
                      "version": json.loads((fixture.runtime / "airk-runtime.json").read_text())["version"],
                      "runtime_manifest_sha256": clients.hashlib.sha256((fixture.runtime / "airk-install.json").read_bytes()).hexdigest(),
                      "files_initial": args.files, "files_final": final_status["files"], "index_detail": "detailed",
                      "derived_logical_disk_bytes": sum(file.stat().st_size for file in state.rglob("*") if file.is_file()),
                      "observations": observations, "correctness_checks_passed": True,
                      "limitations": ["Timings include new CLI brokerage and bounded publication/admission observation waits; the project worker remains shared.",
                                      "Source job completion is separate from semantic readiness; this corpus opts out of inference.",
                                      "No physical-I/O, installed-editor, provider-token or billed-savings claim."]}
        finally:
            fixture.close()
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print(f"Native code benchmark correctness passed; report: {args.output}")


if __name__ == "__main__":
    main()
