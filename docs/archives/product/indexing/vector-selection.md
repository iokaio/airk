# Explicit vector selection

> **Archived page.** It describes AIRK 1.2 to 1.9, whose vectors 1.10 removed. For AIRK 1.10, read [search execution](../../../product/interfaces/search-execution.md).

AIRK 1.10 uses deterministic search with no vector policy. The settings and commands described here apply to the earlier vector index. [Current search](../../../product/interfaces/search-execution.md)

AIRK indexes lexical passages, facts and original file evidence independently of vector selection. A collection can exclude selected files from semantic planning, embedding inference and DiskANN while retaining that other evidence. Rich Structure/Search Only retain the version-1 default with no exclusions. Agent Lean derives version-2 defaults when no explicit vector policy is saved: reviewed lockfile basenames and `.min.js`/`.min.css` stay lexical-only. No broad generated-file, vendor or test-directory classifier runs automatically.

The selection policy is separate from the collection's vector enabled setting. Saving exclusions preserves an existing opt-out, and toggling vectors preserves exclusions. Policies are bound to the collection's owner root.

## Configure and inspect

Create a JSON file outside the indexed sources, for example:

```json
{
  "version": 1,
  "exclusions": [
    {
      "id": "generated-javascript",
      "path_prefix": "generated/",
      "suffix": ".js"
    },
    {
      "id": "dependency-lockfile",
      "basename": "Cargo.lock"
    },
    {
      "id": "external-generated-text",
      "path_prefix": "@reference/generated/",
      "language": "text"
    }
  ]
}
```

Each rule must have a unique `id` and at least one selector. Available selectors are `path_prefix`, `basename`, `suffix`, `adapter` and `language`. All selectors present in a rule must match; any matching rule excludes the file. Matching uses exact, case-sensitive strings, with no regular expressions or wildcards. Use a trailing `/` when a path prefix should select a directory. Paths are collection-relative citation paths, including `@alias/` for additional roots. Adapter and language match the indexed extraction profile and language, respectively.

When several rules match, the lexicographically smallest rule ID is the reported reason. Canonical policy ordering makes the digest independent of rule order.

```console
airk settings vector_selection
airk settings vector_selection --validate-file /path/to/vector-selection.json
airk configure --file /path/to/set-vector-selection.json
airk index
airk settings vector_status
airk info generated/example.js
```

`--validate-file` checks a proposed policy without saving it. `configure` with a draft `{"operation":"vector_selection","policy":<policy>}` saves it for the next successful index; it does not start indexing. A configuration draft is limited to 16 KiB. Invalid input leaves the saved policy unchanged. The usual `--root`, `--data-dir` and `--collection` options select the collection.

To remove all exclusions, save `{"version":1,"exclusions":[]}`. The `vectors` configuration operation (`{"operation":"vectors","enabled":false}` through `airk configure`) disables vectors for the whole collection; `"enabled":true` re-enables them with the saved exclusions.

## Agent Lean defaults and overrides

Version 2 adds optional `agent_defaults` and `inclusions`. Explicit inclusions override built-in exclusions; explicit exclusions apply regardless of defaults. Conflicting explicit inclusion/exclusion selectors fail validation conservatively instead of depending on rule order. Inclusion cannot bypass source ignores or resource limits. Version-1 policy serialization/digests and saved semantics remain unchanged.

```json
{"version":2,"agent_defaults":true,"exclusions":[],"inclusions":[{"id":"include-cargo","basename":"Cargo.lock"}]}
```

The built-in lockfile set is `Cargo.lock`, `package-lock.json`, `yarn.lock`, `pnpm-lock.yaml`, `poetry.lock`, `uv.lock`, `Gemfile.lock` and `composer.lock`. Matching remains case-sensitive. A saved explicit policy takes precedence over the mode-derived default.

Selection status/validation previews at most 4,096 current files and 32 affected paths, with matched reasons, completeness and unknown unit counts. It does not extract or embed files to estimate work. A truncated preview is not a complete collection estimate.

## Interpret the result

Selection status reports the configured policy and digest, the applied digest, the publication token and `pending_reindex`. A policy change remains pending until a successful index publishes it, including when vectors are globally disabled. The broader vector status also reports model readiness; an enabled collection without a model remains pending independently of selection.

File information reports `vector_selection.eligible`, `vector_selection.excluded_by` and `vector_selection_digest` from that file's committed revision. An exclusion saved after that revision does not change its file information. Eligibility describes selection, not whether the file produced a vector: global opt-out, missing models or unrecognized model tokens can still result in no vector. Expired exact revision requests fail; historical file information is unsupported in 1.2.

An excluded file remains available to lexical search, exact file reads and structural/document fact retrieval. Hybrid search can still return it through the lexical branch. Its semantic-only search contribution is removed on the next successful index.

The saved enabled setting and exclusions survive a full rebuild. In AIRK Management, open the index in **Indexes and sources** and select **Review rebuild** when it shows **Rebuild required**. Obsolete derived indexes require that explicit rebuild; their evidence is not read to configure the replacement. Source files are never rewritten by selection changes or rebuilding.
