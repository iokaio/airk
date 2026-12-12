# Workbench executable cutover

The cutover planner classifies executable references using explicit repository
paths and role-specific syntax. The client Cargo package remains
`airkctl` and builds `airk`. The service Cargo package remains
`airk-cli` and builds `airksvc`. The Workbench command tree is a separate
parser patch.

Run a read-only audit from the repository root:

```powershell
python -B scripts/dev/cutover/cutover.py --revision HEAD
```

Omit `--revision` to inspect working files, including new unignored source.
The JSON report gives the scanned revision and file count, classified
occurrences, retained paths, planned file hashes and every refusal with the
path and line where available. Exit 2 means the audit found unresolved
references. Exit 1 means the audit or apply could not finish.

Extend the reviewed rules in `rules.py` for uncovered current references.
Use narrow syntactic context and record the owner or reason. Apply edits
only once the report has no refusals. Preserve historical launch paths,
native package selectors, protocol tags, public MCP names, and the private
child tool catalog. The original install and runtime formats require the
approved authenticated layout discriminator before any path or role decoder
changes. Review installer, service registration and self-spawn rules with the
component owners.

In the checked human shell on Windows, apply from the working tree:

```powershell
python -B scripts/dev/cutover/cutover.py --apply --expected-sid $verifiedHumanSid
python -B scripts/dev/cutover/cutover.py
```

A successful second audit has no planned changes. Apply the separate parser
and caller patch before the strict audit. Regenerate the CLI reference and Help from the parser and
native emitters, and run the repository validation in the cutover plan.
Run tool regressions with `python -B -m unittest discover -s scripts/dev/cutover -p "test_*.py"`.

Decision 44 keeps original decision rows, dated analysis and campaign ledgers.
The exclusions and their reasons are recorded in `rules.py` and the audit.
Current documentation and fixtures continue through classification.

Code identifiers, package selectors and source/module paths retain their spelling.
Executable and argv rules take priority in command contexts. An unqualified
basename at a process boundary still requires an owning role before application.

The audit inspects live generated Help, fixtures and bundles. It reports
stale generated output for regeneration by its owner and leaves those bytes
untouched. Only dated records and frozen predecessor evidence are excluded.
