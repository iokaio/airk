# Bearing adversarial scenario generators

Run these generators and suite commands from a preserved Bearing checkout. Workbench retains the public scenarios as study inputs and no longer runs the injection suite.

These scripts write the Phase 6A scenario files in `crates/airk-service/src/service_runtime/agent_hooks/adversarial/scenarios/`. The TOML files are the maintained data, reviewed and committed. The scripts are how the part A files were produced, kept so a file can be regenerated after a change without hand-escaping file trees.

- **Inputs:** none. Each script holds synthetic trees that reproduce the failure scenarios in the deep-review reports, with no evaluation-repository content.
- **Outputs:** one `<case>.toml` per case, overwritten in place.
- **Use:** run from the repository root, for example `python scripts/bearing-adversarial/c7.py`. Then run the schema test (`cargo nextest run -p airk-service -E 'test(adversarial)'`) and the case's suite test (`cargo nextest run -p airk-cli --features local-inference --test bearing_adversarial -E 'test(adversarial::c7)'`).

| Script | Cases |
|---|---|
| `advgen.py` | Shared helpers: TOML quoting, read and search events, and the `silent`, `forbidden` and `required` expectations |
| `c5.py`, `c7.py`, `c8.py`, `c9.py` | C5, C7, C8, C9 |
| `n1.py`, `n3.py`, `n5.py`, `n6.py`, `n8.py` | N1, N3, N5, N6, N8 |
| `n10_n11.py` | N10, N11 (git history with release tags) |
| `unlanded.py` | C1, C4, C10, N2, N4, N9, whose code is still in the integration queue. The runner skips them as not landed until their switch is in the settings catalog. |

The scenario format is documented in the suite's own README, `crates/airk-service/src/service_runtime/agent_hooks/adversarial/README.md`.
