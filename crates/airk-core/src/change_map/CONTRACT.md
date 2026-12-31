# Map change and evidence references

`change_map.rs` owns the `map` request and `airk.agent.related/2`.
`change_map/member.rs` owns the private lookups between the service and a
folder's worker. `evidence_reference.rs` owns `ref_…`. The rules are in
`crates/airk-kernel/src/change_map/rules.rs`; the operations are described in
`crates/airk-service/src/service_runtime/CONTRACT.md`.

## Request

`{"subject", "focus", "filters", "order", "limit"}`. `subject` is
`{"kind":"target","target":TEXT}` or `{"kind":"change","change":TEXT}`. A target
is 1 to 4,096 bytes: a symbol, an indexed path, `path:line`, a phrase or a
requirement ID. A written change is 1 to 1,024 bytes. `limit` is 1 to 32 with the
default 4.

## Reply

`schema`, `targets`, `relationships`, `total`, `missing`, `filtered`, `rules`
and `verification`. The Rust types and
`packages/contracts-gen/evidence.schema.json` are the exact form.

- A relationship has a role, a support, a basis, the subject and the target with
  the citations of each end, the condition, the rule and the missing evidence. A
  resolved target has citations. Every other target has none.
- `ref` and `target_ref` are the references of the first citation of each end.
  Decoding refuses a relationship whose reference does not belong to its
  citation, or that leaves out one that exists.
- A total is `exact` only when every lookup was complete. `at_least` names a
  lower bound, and `unknown` a map that maps nothing. `missing` then says why.
- `verification` lists each cited file once with the state of the live file. It
  is beside the relationships, so equal evidence gives equal relationships.
- A check in `missing` is a proposal, and AIRK did not run it. The live state of
  each cited file in `verification` is the only thing that AIRK checked.

## References

`ref_` and base64url of: the version byte 1, the index ID and the source root ID
(16 bytes each), the SHA-256 of the whole indexed file, the path, the locator, the
cited cells and an 8-byte check. A length is a variable-length number in its
shortest form. One citation has one spelling, and any other is refused.

- A reference does not name the publication, so a new index run over the
  same file gives the same one. The citation beside it names the publication.
- At most 8,192 characters. A citation that needs more has no reference.
- The checks run in this order, before any file is opened: length, characters,
  version, check value, form. Each one refuses with `reference_invalid`.
- The check value finds copying damage. It is not a signature. A
  reference grants nothing: opening it gets what the same reader may read by
  path.
- Results of `search`, code reads, the ends of a relationship and the entries of
  an outline carry one. Document reads and the claims of `overview` do not.

## Rules

A page token binds the version of every rule that ran and
`airk.map.evidence/3`. A new version ends old pages.

### Guards

Every written guard on the cited use, including one on its enclosing definition, outermost first, with its polarity: an `else` branch or `unless` is negated, and an `else if` also negates each earlier branch. A Rust match arm is `matches!(value, pattern)` after the negated arms above it. When the far end is a bound definition, the guards under which that definition exists, such as a feature gate, follow the use's guards. One unnegated guard is kept as written; otherwise each guard is parenthesized, negated with `!` where needed and joined with ` && `. Each end cites its use or definition and every guard written there. A form that AIRK does not evaluate, such as a `cfg_attr` that adds a `cfg`, makes the guard incomplete. An incomplete guard at either end, a condition over 1,024 bytes or more than 4 citations at one end withholds the relationship and reports the withheld condition.

### `map.target/2`

- **Roles:** none.
- **Reads:** A bare or qualified symbol (`a::b`, `a.b`), kept as written; an indexed path or `path:line`, which names every definition that starts on the line; the distinct identifier-shaped words of a written change, in written order; or a phrase or requirement ID, which names the document passages that define it: a recorded requirement ID, or text such as `phrase: text`. A symbol that no indexed definition has names the fields, constants and local variables that declare it in source code.
- **Bound:** At most 24 distinct words of a change, counted before any is dropped; at most 5 admitted definitions looked up per name, which detects a fifth; at most 4 targets.
- **Direction:** None: it chooses the definitions the other rules start from.
- **Conditions:** None.
- **States nothing:** A symbol or path with no admitted definition, found by a complete lookup, reports a missing definition, or `outside_selection` when the whole written name is that of exactly one authorized definition that the selection excludes; a denied one is reported as absent. A symbol with 2 to 4 definitions maps each and reports the ambiguity. A name that is found only through a module whose path ends like the written one has candidates and no start: the map reports the ambiguity and maps nothing. A symbol or path with more than 4 definitions, or a path with copies in more than one admitted member, reports it and maps nothing. A `path:line` whose line is zero or overflows reports a missing definition and is never read as the whole file. For one admitted line-based file with no unread folder beside it, a line past the file's end reports `line_out_of_range` with the file's path and line count; an excluded or withheld file gives the same reply as for a line inside it. An incomplete lookup is a cut where it is read: the map reports partial coverage, offers no continuation and never claims a missing, outside-only or unique definition from it; a path then maps nothing, and a symbol maps each definition that the lookup did prove, at most 4. While a selected folder gives no evidence, no definition is unique, and a name found nowhere else is not reported as missing or outside; the map names that folder's gap. A word with several definitions is reported as ambiguous and skipped; a word whose lookup is incomplete is skipped. More than 24 distinct words, or more than 4 uniquely defined words, keeps the first in written order and reports a partial map. A request that resolves nothing abstains.

### `map.binding/3`

- **Roles:** none.
- **Reads:** The evidence seam over the canonical resolved selection: references to a target and calls inside a definition, each with its syntax kind (assignment, read, call, import, assertion, mention or document definition), its written name, its binding and its written guards; and admitted definitions by written name or path, each with the guards under which it exists.
- **Bound:** At most 64 references per target and 16 calls per definition, counted only after admission.
- **Direction:** None: it decides whether a written name is bound. A binding is positive evidence that ties the name to one admitted definition, to a disclosable definition outside the selection, or to something that is not a definition (a local, a parameter or a library item). Without it the binding is unproven.
- **Conditions:** None.
- **States nothing:** A spelling alone never binds. A type or a receiver written with a path binds only to the same path. A Rust module with `#[path]` or under a `cfg` condition (exactly `#[cfg(test)]` is none for a test file inside the module), a JavaScript name that is exported under another name and a Python import with more than one possible place bind nothing. An admitted renamed import (Python `from … import x as y`, JS/TS `import`/`export { x as y } from …`, Rust `use …::x as y`) whose binding is proven to the target or unproven (wherever an ordinary import of the same form would appear as a possible relationship), as well as a local JS/TS `export { x as y }` without a source whose exported name binds (or may bind) to the target, is detected and reported via `renamed_import` with partial coverage, without following uses under the alias; an import bound to another definition or to a library states nothing. In a file that writes the target's name, a JS/TS `require("…")` whose written module resolves to the target's own admitted file is reported in the same way, as an unproven import, whichever name the file takes from it: the names that a file takes from `require()` are not followed. Every other `require()` states nothing: one of another file or of a library, one whose module is computed or resolves to no single admitted file, a TypeScript `import x = require("…")`, and each one in a file that declares its own `require`. When `missing` carries `evidence: "renamed_import"`, the optional `renamed_import` field (`{ at: Location, line }`, valid only with `evidence: "renamed_import"`) names one admitted place: the first import tied to the target, and only if there is none, the first unproven one, ordered by index, source folder, path and line; the same request yields the same place on every page and with every filter, and old replies without it stay valid. An unproven binding gives a candidate with the admitted definitions of the written name, the same whether a matching definition is absent or denied. An incomplete lookup of those definitions is disclosed on the candidate and reported as partial coverage of the map, which a filter or a page cannot hide. An item outside the admitted selection fails the read.

### `map.definition/1`

- **Roles:** `edit_site`.
- **Reads:** One resolved target definition.
- **Bound:** One result per target.
- **Direction:** The definition declares the target.
- **Conditions:** The guards under which the definition exists, outermost first, composed and cited at the definition as for the other rules.
- **States nothing:** Only when those guards cannot be represented: the result is withheld and the withheld condition reported.

### `map.assignment/1`

- **Roles:** `edit_site`.
- **Reads:** Source references of kind assignment to the target.
- **Bound:** Within the binding rule's reference bound.
- **Direction:** The enclosing definition produces the target.
- **Conditions:** As in "Guards" above.
- **States nothing:** An assignment with an unproven binding gives a candidate edit site. One bound to another definition, a local or a library item states nothing about the target.

### `map.call/1`

- **Roles:** `edit_site`, `possible_consumer`.
- **Reads:** Every call site: source references of kind call to the target (callers) and calls inside the target's definition (callees). Each site reaches the rule; sites that state the same relationship under the same condition collapse to one result in map.order.
- **Bound:** Within the binding rule's reference and call bounds.
- **Direction:** A caller calls the target; the target's call site calls its callee.
- **Conditions:** As in "Guards" above.
- **States nothing:** A call the target makes to itself. A callee bound to a local or library item. A member of a value of unknown type whose name no definition of the selection has gives no row; the map reports the missing binding, and the calls of the definition stay open. Any other unproven callee gives a candidate with its admitted definitions, possibly none; a callee bound to an authorized, excluded definition gives `outside_selection`. A call whose callee has no name that AIRK reads is one unproven call with its written text, and it leaves the calls of the definition open, so no call beside it is the only one.

### `map.reader/1`

- **Roles:** `possible_consumer`.
- **Reads:** Source references of kind read or import to the target, in any component.
- **Bound:** Within the binding rule's reference bound.
- **Direction:** The reader consumes or imports the target.
- **Conditions:** As in "Guards" above.
- **States nothing:** A read with an unproven binding gives a candidate consumer, unless map.shared-field connects it. A mention in source code states nothing.

### `map.shared-field/1`

- **Roles:** `possible_consumer`.
- **Reads:** Unbound reads that carry an output field identity, and the target's bound assignments that write the same identity. An identity is a format and a field name. The format comes from the reader or the serializer that is used at that place, never from a word in the file. Read: a row of Python's `csv.DictReader`, and a value of `json.load`, `json.loads` or `JSON.parse`. Written: an object given to `csv.DictWriter`, `json.dump`, `json.dumps` or `JSON.stringify`, and a Rust struct with serde's `Serialize` given to `csv::Writer` or `serde_json`.
- **Bound:** Within the binding rule's reference bound.
- **Direction:** The reader consumes what its one writer produces, cited at both ends.
- **Conditions:** The reader's guards, then the writer's, each cited at its own end, composed as for the other rules.
- **States nothing:** A read with no field identity, or one no writer shares. A Rust type with a serde rule other than one plain `rename` of the field has no identity. When several writers write the identity, the reader is a candidate naming them. When the reference scan was cut, the writers it holds may not be all of them: the reader is a candidate naming those writers, with the budget gap, never a resolved endpoint. A writer whose condition was withheld withholds the connection.

### `map.test-assertion/1`

- **Roles:** `test`.
- **Reads:** References to the target in test files. The assertion forms are a closed list. Rust: the macros `assert`, `assert_eq`, `assert_ne`, `debug_assert`, `debug_assert_eq`, `debug_assert_ne`. Python: the statement `assert`, and on `self` `assertTrue`, `assertFalse`, `assertIsNone`, `assertIsNotNone`, `assertEqual`, `assertNotEqual`, `assertIs`, `assertIsNot`, `assertIn`, `assertNotIn`, `assertAlmostEqual`, `assertNotAlmostEqual`, `assertGreater`, `assertGreaterEqual`, `assertLess`, `assertLessEqual`, `assertCountEqual`, `assertSequenceEqual`, `assertListEqual`, `assertTupleEqual`, `assertSetEqual`, `assertDictEqual`, `assertMultiLineEqual`. JavaScript and TypeScript: `assert`; on `assert` `ok`, `equal`, `notEqual`, `strictEqual`, `notStrictEqual`, `deepEqual`, `notDeepEqual`, `deepStrictEqual`, `notDeepStrictEqual`; and on `expect(value)` `toBe`, `toBeCloseTo`, `toBeDefined`, `toBeFalsy`, `toBeGreaterThan`, `toBeGreaterThanOrEqual`, `toBeLessThan`, `toBeLessThanOrEqual`, `toBeNull`, `toBeTruthy`, `toBeUndefined`, `toContain`, `toContainEqual`, `toEqual`, `toHaveLength`, `toHaveProperty`, `toMatch`, `toMatchObject`, `toStrictEqual`. A JavaScript or TypeScript file that imports `assert` takes it from `assert`, `assert/strict`, `node:assert` or `node:assert/strict` as the `default`, the whole module or `strict`, or from `chai` or `vitest` by its own name, and `expect` by its own name from `@jest/globals`, `@playwright/test`, `bun:test`, `expect` or `vitest`, or as the `default` of `expect`. Go: on `assert` or `require` of `github.com/stretchr/testify` `True`, `False`, `Nil`, `NotNil`, `NoError`, `Error`, `Empty`, `NotEmpty`, `Equal`, `NotEqual`, `EqualValues`, `Contains`, `NotContains`, `ElementsMatch`, `Len`, `Greater`, `Less`. Java: `assertTrue`, `assertFalse`, `assertNull`, `assertNotNull`, `assertEquals`, `assertNotEquals`, `assertSame`, `assertNotSame`, `assertArrayEquals`, alone or on `Assert` or `Assertions`, imported from `org.junit` or `org.testng` when the file imports the name. C#: on `Assert` `True`, `False`, `Null`, `NotNull`, `IsTrue`, `IsFalse`, `IsNull`, `IsNotNull`, `Empty`, `NotEmpty`, `Equal`, `NotEqual`, `AreEqual`, `AreNotEqual`, `Same`, `NotSame`, `Contains`, `DoesNotContain`. A Python test may also assert literal text of a source file that it opens itself, with `read_text()` or `open(...).read()`, by a path that it writes completely from `__file__`.
- **Bound:** Within the binding rule's reference bound.
- **Direction:** The test tests the target.
- **Conditions:** As in "Guards" above.
- **States nothing:** Never runs a test. A form outside the list, one that the file defines itself, or one that it imports from another module or as another function, is a mention. A macro reads its arguments only when it is one of the standard library, `log`, `tracing`, `anyhow` or `serde_json`. Only an assertion whose cited expression is bound to the target is a source check. Any other bound reference is a reference with the assertion missing, and an unproven one is a candidate.

### `map.document/1`

- **Roles:** `edit_site`, `requirement`.
- **Reads:** References to the target in indexed documents: definition text, such as `name: text`, `name means text` or `name is defined as text`, and mentions. For a target that is a requirement ID or a phrase: the passage that defines it, and the places in source code and documents that name it.
- **Bound:** Within the binding rule's reference bound.
- **Direction:** The document documents or mentions the target. A place in source code references the requirement it names.
- **Conditions:** As in "Guards" above.
- **States nothing:** A heading or a mention never establishes a definition or compliance. Definition text binds only when a comment directly above the target, or inside it, names that cell by file, sheet and cell, and exactly one file of the selection ends with the written path. The comment is cited at the target's end, and the cell belongs to the statement: two cells of one row are two. Definition text with an unproven binding gives a candidate, and so does every place that names a requirement ID or a phrase.

### `map.configuration/1`

- **Roles:** `compatibility`.
- **Reads:** References to the target in configuration and build files.
- **Bound:** Within the binding rule's reference bound.
- **Direction:** The entry references the target.
- **Conditions:** As in "Guards" above.
- **States nothing:** An entry with an unproven binding gives a candidate.

### `map.unproven-consumer/1`

- **Roles:** `compatibility`.
- **Reads:** The target's bound assignments, the output field identity each writes, and every consumer the other rules found.
- **Bound:** One result per bound assignment; identical statements collapse in map.order.
- **Direction:** The writer produces the target for a consumer AIRK did not settle. The writer's use and guards are cited; the consumer end is not.
- **Conditions:** As in "Guards" above.
- **States nothing:** Only when a bound read (not an import) of the same output field identity shows downstream consumption: its own relationship must be stated in full and cited, not withheld; every guard of the read must be one of the writer's guards with the same polarity, so that it applies in the writer's guarded case; and the component evidence must prove its component different. Reads in the writer's own component, imports, withheld or differently guarded reads and inferred consumers never do: inferred consumers or consumers in another or unproven component give an end-to-end gap, and none, or only reads in the writer's own component, give a consumer gap. The gap is repeated in the map's missing evidence, so filters and pages cannot hide it.

### `map.trace/1`

- **Roles:** `edit_site`, `possible_consumer`.
- **Reads:** Exactly one target, its bound callers and its bound callees.
- **Bound:** Up to 4 steps up and 4 steps down; one more lookup at each limit detects a longer path.
- **Direction:** Each step calls the next, in path order.
- **Conditions:** As in "Guards" above.
- **States nothing:** The trace needs a start that resolution proved unique. With more than one target, a selected folder that gives no evidence, or one target beside a cut lookup or a competing word that stayed ambiguous, it reports why and states nothing. Each step needs a complete lookup and exactly one bound caller or callee. Several, a cycle, an unproven or outside call, an incomplete lookup or the step limit ends the path there with the reason. A step whose condition at either end is withheld ends the path there too: the withheld condition and the trace step are both reported.

### `map.order/1`

- **Roles:** none.
- **Reads:** The relationships of every other rule, after focus and filters.
- **Bound:** Every eligible relationship is ordered; at most 128 are kept.
- **Direction:** None.
- **Conditions:** None.
- **States nothing:** Never. It keeps one result per statement (role, subject, relation, target and condition): the strongest, then the first in the total evidence order. It ranks by strength, then index, root, path by components, original locator and evidence. The best order then takes one result per role in turn; a focus or a trace keeps the ranked or path order. Path order compares root, path by components and original locator, then strength and the same tie-breaks. Keeping 128 of more reports a partial map.
