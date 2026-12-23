# A query language for search

**Decided on 23 December 2026: the pilot, the query builder and the suggestions ship in 1.10 as a preview, under [Decision 193](../campaigns/workbench-v2/decisions.md#decision-193--search-expressions-and-the-query-builder-ship-in-110-as-a-preview).** That decision wins where this document says 1.11 or "after the pilot". Below is the proposal as written before it.

**Proposal for 1.11. Keep 1.10 unchanged.** Try a small, optional language based on GitHub Code Search. Let someone paste `SearchInput kind:definition language:rust` into Find, a terminal or an agent request. Keep plain search and its separate options.

Find can already [copy the equivalent CLI command](../../packages/ui/src/evidence/command.ts). In the other direction, [`airk open workbench`](../../crates/airkctl/src/cli/manage/open.rs) carries the query and locations into Find but leaves out the match mode, kind and filters. Pasting one expression into Find or an agent request would carry those choices too. The answers would be the same as with today's options. Agents composing their own searches should keep using typed MCP arguments.

The stronger reason to add a language is a question such as “Where does configuration mention either timeout or deadline?” Today two searches give two rankings and two sets of pages. A single ranked answer needs changes to matching and scoring. Decide that separately after the pilot.

## Why wait

Private build 1.9.205 is the 1.10 candidate. Even the smallest shortcut, treating a whole quoted query as a phrase, would change existing searches. A shell may strip those quotes while a search box preserves them. The change would require a contract decision, a fresh signed candidate and repeat checks of affected search, Help, installed clients and continuations before the [owner's final check](../campaigns/workbench-v2/decisions.md#decision-183--the-owner-tests-only-the-final-installer). To find words together today, use `--match phrase` in the console or choose **Filter → Match → This phrase** in Find. In the default search, quotes around the words do not turn on phrase matching.

For 1.11, try the questions below with and without expressions. Compare time, corrections and unintended changes in scope or results when moving between clients. Keep it only if people can repeat a search faster or with fewer mistakes and get equivalent answers. Neither a pilot nor a release date has been approved.

## The three best options

1. **[GitHub Code Search](https://docs.github.com/en/search-github/github-code-search/understanding-github-code-search-syntax).** Borrow space-separated words, named qualifiers and `NOT`. Its bare terms can match a path or content, and it has a qualifier for symbol definitions. This gives the closest starting point for AIRK's mix of files, code and documents. Use AIRK's own names for its kinds and filters.
2. **[Sourcegraph](https://sourcegraph.com/docs/code-search/queries).** Short filters such as `lang:` and minus exclusions save typing. Its `file:` accepts a regular expression. That invites searches a literal suffix or a selected directory cannot faithfully answer.
3. **[Kibana Query Language (KQL)](https://www.elastic.co/docs/reference/query-languages/kql).** Explicit conjunctions and lists such as `ext:(.rs OR .ts)` make filter logic clear. They also take more typing and invite grouping across fields that one AIRK request cannot express.

## How it would look

Find the Rust references to `settle_batch` outside tests in the fictional Payments folder. The 1.11 pilot would include the input choice, results and corrections. The pictures also show two later additions, suggestions and the builder. [Mockup sources and capture instructions](querylang/README.md) are available.

### Find in the browser

![Find set to Expression with kind suggestions and reference highlighted](querylang/typing.png)

*Mock 1. After typing `kind:`, use the arrow keys to highlight a value and Tab to insert it. Otherwise Tab moves to the next control.*

![Three Rust references with the matching line in payouts.rs selected beside the results](querylang/results.png)

*Mock 2. Read the effective settings above the results. The warning says the filters hid matches in tests.*

![Find selects lowercase not and offers Replace with NOT](querylang/correction.png)

*Mock 3. Nothing ran. Replace just the selected word, then press Search.*

### Windows Terminal

![PowerShell search of Payments with three references, the total and a hidden tests note](querylang/console.png)

*Mock 4. Pass the expression as one argument. The existing [search output](../../crates/airkctl/src/cli/reads/view.rs) stays the same.*

![PowerShell identifies the wrong case at bytes 42 through 44 and gives a neutral example](querylang/refusal.png)

*Mock 5. The range `[42, 45)` counts UTF-8 bytes from zero and excludes the end. The [CLI error](../../crates/airkctl/src/contract/CONTRACT.md) gives the fix without repeating the rejected query.*

### The same dialog in both hosts

![Light browser dialog showing the words, unchecked Tests, Rust language, References and the resulting expression](querylang/builder.png)

*Mock 6. Clear Tests and see `NOT type:tests` appear in the expression.*

![Dark VS Code Secondary Side Bar with the same builder fields stacked beside payouts.rs](querylang/vscode.png)

*Mock 7. The expression wraps in the narrower VS Code view. Copy still takes one line.*

## Query builder

**Extend Filter after the pilot.** A separate dialog would duplicate [Filter results](../../packages/ui/src/evidence/frame.ts). It already has Match, Look in, Categories, Languages and File types, and Find can copy the equivalent CLI command. The extra value is seeing how each choice is written and copying that expression for another person or agent.

**In the pilot**, keep Plain as the default. Switching to Expression opens a separate draft with an example placeholder. During the pilot, Expression mode hides Filter and has no builder button. Keep the plain filters shared with Map change intact and out of the expression. Switching back restores the plain draft with its current filters. Clear the previous list, preview and continuation when changing modes. Show the settings from the submitted expression as fixed labels. Edit the text to change them. On a syntax error, clear the results, select the offending text and offer a correction without submitting it.

**After the pilot**, show **Query builder** in place of **Filter** in Expression mode. Open it with the current draft, or empty Words and the defaults for a new search. Keep the Find box as the only expression editor.

- **Fields.** Words holds the target. Match selects terms, phrase or exact text. Look in chooses everything or one hit kind. Check the categories to include. As in [Find today](../../packages/ui/src/evidence/controller.ts), use the shorter list of included or excluded categories when that choice changes. Type language labels in Languages. Each label must match the indexed spelling. You can include languages but cannot exclude them. File types switches between Only and Exclude, keeps both suffix lists and shows the other list when populated.
- **Preview.** Parse on open. Each edit asks Rust Core to format the fields into a read-only line and count its bytes. Keep untouched filters in their original form. Quote reserved words and punctuation as needed, adding `match:terms` when quotes would otherwise request a phrase. Accept only the latest reply and check that parsing it gives the same request.
- **Errors.** Keep the original text if parsing fails or a field cannot represent it faithfully. For example, today's Languages control would split `language:"visual basic"`. Explain why, disable the fields, Apply and Copy, and offer **Edit expression** or **Start over**. Start over resets only the dialog draft. For invalid field edits, keep editing enabled and show the correction beside the field. Block Apply and Copy until validation finishes and the expression meets all limits, including 512 bytes after quoting.
- **Actions.** Apply writes the preview to Find, closes the dialog and searches from page one. Where, sort and page size stay put. Cancel, close and Escape discard edits. Copy takes only the expression, leaves the dialog open and never searches. Keep **Copy CLI command** for the last submitted request.
- **Access.** Start focus on Words. Tab and Shift+Tab stay inside the dialog. Return focus to its opener on close, or to the selected error in Find for **Edit expression**. Label each field, associate errors with it and announce errors and copy status without reading the preview on every keystroke. Below 720 px stack controls, wrap the preview and allow vertical scrolling.

**Cost beyond the pilot.** The builder is a small extension of the shared dialog. Add a fields-to-expression request, reply and validation errors beside the pilot's parser on both bridges. Generate the bindings and test round trips, stale replies, keyboard use and clipboard failures in both hosts. Each host keeps its navigation, Appearance choice and clipboard integration.

Suggestions are a separate medium change. Use an accessible combobox backed by Core's field and value definitions. Offer fixed choices for match, kind and type, with examples for language and extension. Announce the highlighted option. Arrow keys move, Tab accepts an active suggestion and Escape dismisses the list. Test focus, typing and screen reader feedback in both hosts.

## Eight familiar ways to search

Familiarity here means where a developer might have used the notation. The ranking favors a close fit to one existing read, few surprises for pasted code, and easy correction in every client. The links describe the originals. The proposed restrictions and cost estimates are for AIRK.

| Model and audience | What fits today | What to reject or explain | Parser and cost | Pasted code and the shell |
| --- | --- | --- | --- | --- |
| [GitHub code search](https://docs.github.com/en/search-github/github-code-search/understanding-github-code-search-syntax) | Implicit AND, language and definitions | File-wide matches differ from passage matches. Reject path globs and slash regexes. | Small flat scanner. Point to an unknown qualifier. | Quotes request an exact string. Protect inner quotes and parentheses with one outer pair of shell quotes. |
| [Sourcegraph code search](https://sourcegraph.com/docs/code-search/queries) | Keywords, language, positive and negative filters | A path pattern differs from a location. Reject pattern modes and unsupported exclusions. | Small scanner. Keep the target first so a dash never starts an option. | `foo:bar` and `-foo` are text. A leading dash can look like a CLI option. |
| [Kibana log filters](https://www.elastic.co/docs/reference/query-languages/kql) | Fields, negation and lists of alternatives in one field | Colons need care in names. Reject ranges, wildcards and OR across fields. | Medium. Parse a single level of lists and identify the misplaced operator. | Quote `foo:bar` or `Auth::authenticate` as values. Protect parentheses and angle brackets from the shell. |
| [Zoekt repository search](https://github.com/sourcegraph/zoekt/blob/main/doc/query_syntax.md) | Language and symbol filters | Regexes in file and symbol filters promise more than name lookup. Flag patterns at the field. | Small for literal fields. General patterns need bounded scans or extra indexing. | Terms are regexes. Shell quotes preserve `C++` for the parser but do not make it literal. |
| [Lucene classic 9.12.1](https://lucene.apache.org/core/9_12_1/queryparser/org/apache/lucene/queryparser/classic/package-summary.html) for search applications | Named fields and required terms | Default OR conflicts with all-term matching. | Large. Fuzzy expansion needs bounds and indexed proximity needs source positions. | Escape `+`, `-` and `:` in code. Quote expressions containing `&&` for the shell. |
| [PostgreSQL web search](https://www.postgresql.org/docs/current/textsearch-controls.html) for database applications | Simple words and quotes beside separate filters | Dash negation and ignored punctuation invite mistakes in IDs. Its forgiving parser gives no syntax errors. | Small scanner, large matching change for OR and excluded terms. Warn on unsupported operators. | Punctuation can disappear from `C++` and `foo:bar`. Preserve inner phrase quotes as one argument. |
| [SQLite FTS5](https://www.sqlite.org/fts5.html) for embedded databases | Boolean terms in one indexed column | Column filters cannot pick out a language or symbol here. `NEAR` would see the wrong word order. | Medium for a restricted parser. Reject proximity and prefixes. Never pass input straight to `MATCH`. | `a-b` and `C++` need quotes. A colon can introduce a column filter. Preserve those quotes through the shell. |
| [ripgrep](https://github.com/BurntSushi/ripgrep/blob/master/GUIDE.md) for terminal users | Fixed strings and separate file filters | Regex metacharacters in code and shell expansion make errors easy. A line match misses multi-line term hits. | Small for flags alone, large for bounded regex search. Explain unsupported patterns before reading. | Use `-F` for literal `C++`. Quote the pattern and pass file flags separately. |

Apply the same limits to every option. Use the native search for definitions, references, file hits and all result filters. Keep folders, groups, repositories and subtrees in **Where**. A syntax without these fields would still need the existing controls. None of the restricted forms needs a new saved format. All would need the same native validation, shell quoting, MCP alternative and client checks described below.

## Seven questions, three spellings

These are **AIRK dialects**, not commands for the products above. All three use AIRK's match modes, hit kinds and literal suffixes. The second uses `lang:` and minus exclusions. The third uses explicit fields and conjunctions. Each expression stands for one argument. The current column follows `airk search`.

| Question | Current arguments | GitHub style | Sourcegraph style | KQL style |
| --- | --- | --- | --- | --- |
| Where is `SearchInput` defined in Rust? | `SearchInput --kind definition --language rust` | `SearchInput kind:definition language:rust` | `SearchInput kind:definition lang:rust` | `query:SearchInput AND kind:definition AND language:rust` |
| Where is `query_name` used outside tests? | `query_name --kind reference --exclude-type tests` | `query_name kind:reference NOT type:tests` | `query_name kind:reference -type:tests` | `query:query_name AND kind:reference AND NOT type:tests` |
| Which workbooks contain the exact ID PAY-1047? | `PAY-1047 --kind text --match exact --ext .xlsx` | `PAY-1047 kind:text match:exact ext:.xlsx` | `PAY-1047 kind:text match:exact ext:.xlsx` | `query:"PAY-1047" AND kind:text AND match:exact AND ext:.xlsx` |
| Find the phrase “settlement date” outside Markdown. | `"settlement date" --match phrase --exclude-ext .md` | `"settlement date" NOT ext:.md` | `"settlement date" -ext:.md` | `query:"settlement date" AND match:phrase AND NOT ext:.md` |
| Which files are named exactly Cargo.toml? | `Cargo.toml --kind file --match exact` | `Cargo.toml kind:file match:exact` | `Cargo.toml kind:file match:exact` | `query:Cargo.toml AND kind:file AND match:exact` |
| Find both retry and budget in a test passage. | `"retry budget" --type tests` | `retry budget type:tests` | `retry budget type:tests` | `query:"retry budget" AND match:terms AND type:tests` |
| Find payout in Rust or TypeScript files by suffix. | `payout --ext .rs --ext .ts` | `payout ext:.rs ext:.ts` | `payout ext:.rs ext:.ts` | `query:payout AND ext:(.rs OR .ts)` |

For example, to repeat the workbook search in the [Payouts group](../drastically-simplify.md#search-selected-repositories-and-subfolders), add `--in group:Payouts` to either CLI form or select that group in Where. To narrow a single folder to its `src` subtree use `--path src`. A file hit matches a name or path. A location restricts which files any hit can come from. An MCP client keeps its authorized base and can narrow it only within that base.

## How the pilot would work

Add `airk search --expr 'query_name kind:reference NOT type:tests'`, an **Expression** choice in Find, and an optional `expr` alternative in MCP `search`. Never detect the language from punctuation. Accept either an expression or the existing query with its match, kind and filter options. Refuse mixtures, including shortcuts such as `--code-only`. Keep the plain filters separate and show the effective expression fields in Find. Keep order, page size, detail, locations and read controls separate.

```text
expression = target { space [ "NOT" space ] field ":" value }
target     = word { space word } | quoted
field      = "match" | "kind" | "language" | "type" | "ext"
value      = word | quoted
quoted     = '"' { ordinary | '\\' | '\"' } '"'
```

Separate words with one or more ASCII spaces. A word contains letters, digits, underscores, dots, plus signs, hyphens or slashes. Reject a leading minus and slash-delimited patterns in bare targets. Inside quotes allow any non-control character except unescaped quotes and backslashes. Quote targets containing colons. Join target words with one space.

Use lowercase keys. Reserve the unquoted words `and`, `or` and `not` in every case. Allow only uppercase `NOT` followed by `type:` or `ext:`. For `payout not type:tests`, suggest `payout NOT type:tests` instead of searching for the word “not” and including only tests. To search for the reserved word itself, quote it.

- Bare words default to `match:terms`. A quoted target defaults to `phrase`. An explicit `match:terms`, `match:phrase` or `match:exact` overrides the default. Thus `"Auth::authenticate" match:terms` keeps the current name lookup. For a quoted value after a colon, quotes only group the value.
- Set one optional `kind` from `definition`, `reference`, `file` or `text`. Map `language`, `type` and `ext` to the [filter lists](../../crates/airk-core/src/result_page.rs) for languages, categories and extensions. Only `type` and `ext` may follow `NOT`. Append those values to the corresponding exclusion list. Preserve input order. Values in one list mean OR, lists combine with AND, and exclusions win.
- Cap the whole expression at 512 UTF-8 bytes. Recheck the decoded query with [SearchInput](../../crates/airk-core/src/evidence_read.rs). Require 1–512 bytes, no blank query or control characters and at most 256 distinct normalized terms. Keep the limit of 32 unique values per list, exact language labels and lowercase suffixes starting with a dot.
- Report the offending span and a correction. For `payout NOT language:rust`, say “You can exclude a type or file extension. To exclude Rust source files by suffix, use NOT ext:.rs.” Refuse unknown keys, duplicate scalars or list entries, malformed escapes, missing targets and unsupported operators. Never run the remainder. No nesting, regex execution, wildcard expansion, arbitrary Boolean logic or saved expressions.

### Why plain search stays separate

The current [normalizer](../../crates/airk-core/src/lexical.rs) lowercases words and adds underscore and camel-case parts. With the default terms mode, `a-b` contributes `a` and `b`, and `C++` contributes `c`. Literal quotes do not request a phrase. Even `retry OR timeout` requires the word `or` for a text hit. [Name recognition](../../crates/airk-core/src/agent_assist/tools.rs) also lets `foo:bar` and `Auth::authenticate` find definitions and uses by the final segment. Plain mode preserves all of this. For example, `kind:Deployment` can find a YAML passage containing both words. An automatic parser would reject `Deployment` as a hit kind.

The [store](../../crates/airk-store/src/current/lexical.rs) encodes the distinct terms of the path and passage together in [one FTS5 column](../../crates/airk-store/src/index/schema.rs). A path may supply a term. The [selected corpus](../../crates/airk-store/src/current/lexical/selected.rs) limits ranking statistics to admitted evidence. The [kernel](../../crates/airk-kernel/src/agent_assist/evidence/search.rs) handles definitions, files, references and text separately. For text it checks phrases and exact matches on a line or cell after finding candidates. [Phrase matching](../../crates/airk-kernel/src/agent_assist/evidence.rs) folds case and whitespace. Exact text respects case and identifier boundaries.

The older [Workbench parser](../../crates/airk-kernel/src/workbench.rs) turns commands and [prose templates](../../crates/airk-kernel/src/workbench/natural.rs) into plan steps. Its Rust entry points remain public, including [combined execution](../../crates/airk-kernel/src/workbench/combined.rs). At `a85c40e72` we found test callers but no shipped search route to them. The [CLI](../../crates/airkctl/src/contract/retired.rs) and [tool list](../../crates/airk-core/src/tool_names.rs) retired `parse`. Keep that parser out of Find.

## Cost and checks

**Small parser, medium pilot.** Write one nonrecursive scanner in Rust Core. It needs no parser dependency. A general grammar library would still leave AIRK responsible for limits, error spans, field conflicts and conversion to native values.

Record the public input and error changes before implementation under [Decision 185](../campaigns/workbench-v2/decisions.md#decision-185--shared-read-contract-for-t06-to-t09-and-t11) and the [read contract](../campaigns/trim/t06-t11-read-contract.md#search-and-results). The CLI gains `--expr` and MCP `search` requires exactly one of `query` and `expr`. The browser and VS Code gain a parse-only request, reply and error. Digest inputs and saved formats stay the same.

- **Inputs.** The [CLI](../../crates/airkctl/src/contract/reads.rs) and [MCP](../../crates/airk-core/src/agent_tools.rs) adapters call the same Core function. The [shared Find view](../../packages/ui/src/evidence/controller.ts) calls it through the [browser](../../crates/airk-https/src/admin_plane/evidence.rs) and [VS Code](../../packages/vscode/src/evidence.ts) bridges before a read. Return decoded fields or a correction with start and end UTF-8 byte offsets. Put the offsets in the CLI and MCP error messages. Leave native evidence errors unchanged. Generate TypeScript types and cases from Rust. Keep copying the equivalent flags.
- **Identity.** Convert to the existing [native request](../../crates/airkctl/src/cli/reads/native.rs) before validation and paging. Keep `SearchInput`, evidence replies, `airk.agent.find/2`, ranking, index and saved recipes unchanged. The [request digest](../../crates/airk-core/src/read_continuation.rs) still covers base, locations, operation and settled limits. The state digest still binds scope, publications and versions. Identical decoded requests including list order must give identical digests. Never add the expression itself to either digest.
- **Shells and agents.** In [POSIX-style sh](https://man.freebsd.org/cgi/man.cgi?query=sh&sektion=1) and [PowerShell 7.3 or later with default settings](https://learn.microsoft.com/en-us/powershell/module/microsoft.powershell.core/about/about_parsing?view=powershell-7.5), use `airk search --expr '"settlement date" NOT ext:.md'` with the `airk` executable. On Windows the [installed shortcut](../../crates/airk-ipc/src/install_shortcut.rs) and [portable launcher](../drastically-simplify/installation-and-migration.md#run-the-portable-zip) use `.cmd` and can lose the inner quotes. With `rk.cmd`, [cmd.exe](https://learn.microsoft.com/en-us/windows-server/administration/windows-commands/cmd) or legacy PowerShell, keep the same launcher and use `search "settlement date" --match phrase --exclude-ext .md`. MCP can send `{"query":"settlement date","match":"phrase","exclude_ext":[".md"]}` without shell quoting.
- **Acceptance.** Test the examples, pasted punctuation, malformed input, multibyte boundaries, alias expansion past 256 terms and filter limits. Compare full requests, errors and results through the CLI, browser, VS Code and MCP against the structured forms under equivalent authority. Check hidden matches, original citations, cutoffs, page two, changed filters, stale publications and revoked access. Update bundled Help, search skills, copied commands and installed checks.

**Large follow-up.** Try a bounded `timeout OR deadline` for text hits only. The [term lookup](../../crates/airk-store/src/index/mod.rs) could union existing postings without rebuilding. Today's BM25 calculation assumes every hit holds every term. Decide how to score partial matches, deduplicate passages, count hidden hits, share work limits and page one ordered result before changing the matcher. A clause-bearing request changes the operation and request digest inputs. Version the search and ranking rules in the state digest. Require a separate decision for those changes. Indexed proximity would also need original positions and a new index format or a bounded second check against stored text.
