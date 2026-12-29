# Code Mode and AIRK

**Proposal for a local experiment.** Astra 6.3 and Fable 5.2 reviewed the public sources and AIRK at `12b8d3c17` on 27 December 2026. The implementation sketches describe a proposal. No sandbox or AIRK benchmark has run.

## Recommendation

Keep AIRK’s six read-only tools and try one idea from Cloudflare in a local MCP client. **Let the client follow search pages and select cited examples before the model sees the results.** Start with a fixed operation that answers a question a developer might ask during a change review.

> Show me one reference to `pay::settle` in each of the first three distinct test files.

For the later [programmable version](#what-an-agent-would-write), the agent would write JavaScript against TypeScript declarations. A local client would run it in QuickJS inside Wasmtime. The broker in the diagram is the trusted part of that client.

A single file can account for an entire page of hits. The client can skip duplicates and fetch the next page without asking the model to read every hit and decide whether to continue. AIRK still checks each request. The first experiment needs no new service, wire format, code execution tool or model.

## How a run works

```mermaid
sequenceDiagram
    autonumber
    participant M as External agent
    participant B as Local broker
    participant G as QuickJS in Wasmtime
    participant A as AIRK over local MCP
    M->>B: Task and JavaScript source
    B->>B: Bind allowed reads and start deadline
    B->>G: Start disposable child with limits
    loop Up to three sequential reads
        G->>B: Request first or next page
        B->>B: Validate request and reserve budget
        B->>A: Search in the configured scope
        A->>A: Check scope, sharing and delivery
        A-->>B: Evidence and status or a refusal
        break Refusal, cancellation or limit
            B->>G: Stop and reap child
            B->>B: Discard buffered evidence
            B-->>M: Report failure without evidence
        end
        B->>B: Record originals and verify page identity
        B-->>G: File and row handles, more flag
    end
    G-->>B: Selected row handles
    B->>B: Check selection and restore evidence
    B->>G: Stop and reap child
    B-->>M: Cited subset, gaps, omissions and cost
```

## What transfers from Cloudflare

[Cloudflare’s Code Mode guide](https://developers.cloudflare.com/agents/tools/codemode/) describes an experimental pattern. A model writes a short program against typed tools. The program runs in isolation, makes dependent calls, filters the results and returns an answer. Cloudflare also [connects existing MCP tools](https://developers.cloudflare.com/agents/tools/codemode/mcp/) to this runtime.

There are two possible savings.

- **Less tool documentation in context.** Cloudflare [estimates](https://blog.cloudflare.com/code-mode-mcp/) that exposing its 2,500-plus endpoints individually would take 1.17 million tokens. Its two-tool interface takes about 1,000. AIRK already has [six tools](../product/interfaces/mcp.md). Replacing them with discovery and execution would add work to simple searches.
- **Fewer intermediate results and model turns.** [Anthropic’s MCP example](https://www.anthropic.com/engineering/code-execution-with-mcp) shows how filtering a large result close to the tools can reduce what the model reads. AIRK has a reason to test this. In one [historical AIRK comparison](../../crates/airk-mcp/src/response/CONTRACT.md#gather-context-brief-user-decision-27-november-2026), a retired tool returned 106,547 bytes. Nine round trips cost $0.38 with the tool and $0.10 without it. That comparison says little about today’s bounded searches. It does tell us to count what the model sees across the whole task.

## A worked search

For evidence about which tests relate to a symbol, try `related_code` with `focus: "tests"` first. For a change spanning requirements, consumers and tests, start with `map_change`. Both already [combine evidence and report gaps](../../crates/airk-core/src/change_map/CONTRACT.md). A reference alone does not prove a call or test coverage.

For the question above, send this [search request](../../crates/airk-core/src/agent_tools.rs) within the client’s existing shared scope.

```json
{
  "query": "pay::settle",
  "match": "exact",
  "kind": "reference",
  "type": ["tests"],
  "sort": "path",
  "limit": 32,
  "max_bytes": 16384
}
```

Suppose the first file has 40 matching lines and the next two have one each. If the byte limit allows all 32 rows on page one and the remaining 10 on page two, the two approaches differ like this.

| In this example | Direct search | Local grouping |
| --- | ---: | ---: |
| Calls to AIRK | 2 | 2 |
| Hits delivered to the client | 42 | 42 |
| Hits shown to the model | 42 | 3 |
| Model turns needed to request another page | 1 | 0 |

With one citation per selected file, the client would show the three cited rows and say that it selected three files from 42 hits on two pages, omitting 39 repeat hits. It would include coverage and freshness alongside them. These are illustrative counts. [Row limits](../../crates/airk-core/src/result_page.rs) are ceilings. The byte limit can force shorter pages, and fewer rows need not save time.

### How the client would select evidence

1. Use the same local MCP connection and scope throughout. Request pages in sequence. To continue, repeat the original arguments and add only the returned `continuation`.
2. Read the full status of each page. For each row in service order, use [the file identity](../../crates/airk-core/src/location_selection.rs) `(at.index_id, at.source_root_id, at.path)`. Two roots can both contain `tests/payout.rs`. Grouping by the displayed path would lose a file.
3. Keep the first row per file with both a citation and a `ref`. Count and disclose uncited rows separately. Preserve the original location, revision, content hash, staleness and citation. Match each selected row to its file’s entry in `result.output.verification` on the same page. [The transport tests](../../crates/airk-cli/tests/combined_reads/agent_tools.rs) show why copying the row alone loses evidence.
4. Stop after three files, the last available page or a budget limit. Label the subset, the reason for stopping and all omissions, including any unselected files on the last page. Preserve each page’s status, coverage gaps, freshness, total and filter notices. A returned continuation resumes **after the page**, so it cannot recover rows skipped within that page.

## When the answer is incomplete

| Condition | Required response |
| --- | --- |
| Sharing changes or a read is refused | Discard buffered rows on refusal and return the original error. A citation grants no access. AIRK checks delivery on each call. A client cannot revoke a reply already delivered or extend that check across pages. [Agent read contract](../../crates/airk-service/src/service_runtime/CONTRACT.md#agent-tools-t15) |
| A continuation is stale or repeats | Stop. Never combine different publications. A fresh search starts at page one. |
| There is no continuation | Check the total and gaps. The [512-result depth limit](../../crates/airk-core/src/evidence_read.rs) or unsettled results can leave incomplete coverage. Missing evidence cannot establish absence. |
| The service is busy, the caller cancels or time runs out | Stop and expose the reason, including any retry advice. No automatic retry. |
| A whole row and its verification cannot fit | Report the limit and the omitted evidence. Never cut a citation or silently drop a warning. |

**Check the client’s error handling first.** AIRK [sends errors](../../crates/airk-mcp/src/response.rs) as structured content and as JSON text. In the [Cloudflare MCP connector reviewed](https://github.com/cloudflare/agents/blob/main/packages/codemode/src/connectors/mcp.ts#L39-L61), `unwrapMcpResult` throws a text exception for an ordinary `isError` reply before returning `structuredContent`. AIRK’s text copy can retain the details, but a script expecting an object could miss them. Test the receiving client with a real refusal. Preserve its code, retry information and any `query_submitted` flag. An error must never become an empty result.

## How to decide whether to proceed

**First compare the fixed operation with direct search.** Use a private synthetic Rust fixture with hand-labelled expected files and citations. Include repeated references, the same path in two roots, a one-page control, fewer than three matches and an exact-name near miss. Exercise every failure above. Use direct searches with limits of 8 and 32 and compare against the best correct choice for each task. Use the same page sizes for the helper. If a single direct call usually answers the real question, stop there.

- Give each approach up to three sequential requests, five seconds, 48 KiB of logical replies and 256 KiB received on the wire. Cap the grouped answer at 16 KiB. These are proposed client limits. Keep data in memory only.
- Check selected files and evidence against the answer key and the corresponding direct replies. Any unauthorized read, lost citation, hidden gap, incorrect selection or altered refusal disqualifies the result.
- Count UTF-8 bytes a model would see, including instructions, status and repeated context. Check which [MCP representation](https://modelcontextprotocol.io/specification/2025-11-25/server/tools#structured-content) reaches the model. Track AIRK calls, bytes transferred and elapsed time separately. Alternate run order and record the sample count, median and tail latency. Use at least 20 runs per case and approach for a preliminary 95th percentile. Repeat noisy comparisons before drawing conclusions.

**Proposed decision rule.** Keep direct search unless grouping cuts median model-visible bytes by at least 25% across the agreed task mix without extra AIRK calls or slower 95th-percentile latency. Include routine one-page searches. A fixture dominated by duplicate rows would overstate the benefit.

[OpenCode offers a per-server Code Mode switch](https://dev.opencode.ai/v2/docs/mcp-servers/). Verify its execution boundary before using it as a baseline. A hosted runtime would send indexed evidence off the machine. [Cloudflare’s runtime](https://developers.cloudflare.com/agents/tools/codemode/how-it-works/) supports execution history and replay, so the client also needs an explicit retention policy.

## What an agent would write

**Use synchronous JavaScript for the program. Give the agent TypeScript declarations as its guide.** TypeScript is useful for describing operations and catching mistakes before a run. [Its types disappear before execution](https://www.typescriptlang.org/docs/handbook/2/basic-types.html#erased-types), so they cannot authorize a read. Start with plain JavaScript to avoid shipping a compiler. If a client later accepts TypeScript, it would have to limit and isolate the compiler as well.

There are two programs here. The agent supplies a short selection function. A trusted local client, called the **broker** below, owns the AIRK connection, issues the reads and prepares the answer. The script can choose evidence but cannot write the answer on AIRK’s behalf.

### The small interface

For the first trial, the broker binds the permitted search to the user’s task before the script runs. It holds the real query, scope and continuation. This is a proposed interface inside the client. AIRK’s six MCP tools stay unchanged.

```ts
// TypeScript declarations supplied to the agent
declare const brand: unique symbol
type Handle<K extends string> = number & { readonly [brand]: K }
type Hit = {
  readonly file: Handle<"file">
  readonly row: Handle<"row">
}
type Page = {
  readonly hits: readonly Hit[]
  readonly more: boolean
}
interface Trial {
  first(): Page
  next(): Page
}
type SelectRows = (api: Trial) => readonly Handle<"row">[]
```

A handle is a temporary number meaningful only to this run. Two rows from the same file get the same file handle, even across pages. Only rows with a citation, a `ref` and matching verification are eligible. The broker counts every ineligible row and records why it was skipped. In production, generate these declarations from the client’s Rust interface and use [AIRK’s existing evidence types](../../packages/contracts-gen/evidence.ts) for the underlying results.

### The complete script for the worked search

```js
/** @type {SelectRows} */
const selectRows = (api) => {
  const files = new Set()
  const picks = []
  let page = api.first()

  while (true) {
    for (const hit of page.hits) {
      if (files.has(hit.file)) continue
      files.add(hit.file)
      picks.push(hit.row)
      if (picks.length === 3) return picks
    }
    if (!page.more) return picks
    page = api.next()
  }
}
```

For the 42-hit example, the program might return `[1, 41, 42]`. The broker maps these numbers back to three original rows and their verification records. It calculates the 39 omissions itself. The response includes the two page statuses, the stopping reason and any continuation. The script never receives snippets, file paths, the continuation or credentials.

For this task a fixed helper can do exactly the same thing. The argument for generated code rests on questions where **the selection rule changes from one request to the next**.

## How the client would run the script

### Runtime and sandbox

1. **QuickJS interprets the source.** Build one reviewed WebAssembly module around the [Javy Rust crate](https://docs.rs/javy/8.1.0/javy/), which embeds QuickJS. Ship the module with the client and verify its pinned identity. Accept only bounded source text. Never accept a compiled module, bytecode, package, import or startup file from the agent.
2. **Wasmtime runs that module.** Start a fresh instance and store for each question. [WebAssembly imports](https://docs.wasmtime.dev/security.html) define what it can ask the host to do. Expose one application function, `exchange`, through the [Wasmtime linker](https://docs.rs/wasmtime/latest/wasmtime/struct.Linker.html#method.func_wrap). It sends a small, validated message over a private pipe. Audit every other import. Give [WASI](https://docs.rs/wasmtime-wasi/latest/wasmtime_wasi/struct.WasiCtxBuilder.html#method.new) no inherited environment, directories, sockets or standard streams. Disable script logging and [Javy I/O](https://github.com/bytecodealliance/javy/blob/main/crates/javy/src/config.rs).
3. **A disposable child contains the runtime.** Only the parent broker holds the MCP connection. A separate process lets the parent terminate a stuck interpreter. The child runs under the same user account and has no reason to receive paths, environment secrets or inherited handles beyond the private channel. A same-account process by itself cannot contain a native runtime compromise. [Node’s `vm` documentation](https://nodejs.org/api/vm.html) explicitly rules it out as a security boundary.

The first engineering test is whether a custom Javy guest can evaluate fresh source with just the audited imports. The crate’s example uses `eval_with_options`. That does not prove the assembled sandbox works. If it requires wider access, keep the fixed helper.

### What the broker enforces

This Rust sketch shows where decisions belong. The helper types and methods are proposed. The parent checks the length and shape of every message before decoding it. The interface accepts only the two operations shown. An error propagates to the parent’s run loop, which stops the child outside JavaScript.

```rust
fn read(run: &mut Run, request: Request) -> Result<PageView, Stop> {
    run.check_deadline_and_reserve_read()?;
    let args = match request {
        Request::First => run.plan.initial_search_once()?,
        Request::Next => run.pages.take_unused_continuation()?,
    };
    let reply = run.mcp.search_bounded(args, run.deadline, &mut run.bytes)?;
    let page = reply.require_success()?;  // preserve AIRK's typed refusal
    run.pages.check_selection_and_revisions(&page)?;
    run.pages.record_and_issue_handles(page)
}

fn finish(run: Run, picks: Vec<RowHandle>) -> Result<Answer, Stop> {
    run.check_deadline()?;
    run.pages.validate_first_distinct_files(&picks, 3)?;
    run.pages.restore_rows_and_status(&picks, 16 * 1024)
}
```

`Next` consumes the last unused continuation and repeats that page’s original arguments. The parent refuses callbacks out of order. It checks [selection, member IDs and revisions](../../crates/airk-core/src/evidence_report.rs) across pages and records each page’s verification separately. These checks can detect drift. Separate agent calls cannot establish an atomic snapshot.

For the fixed question, the broker can verify the exact first three choices against the pages it saw, and require a valid stopping reason. For a more open-ended task it can check provenance and permitted operations, but it cannot prove the agent chose the most relevant evidence. Label the result as a selection. Keep arbitrary text, counts, object keys and error messages supplied by the script out of the result.

## How to limit execution

Calibrate these proposed limits on test fixtures. Charge the whole task, including corrections, against one budget.

| Resource | Proposed limit | Enforced by |
| --- | --- | --- |
| Admission | One active run per client session, 8 KiB of source, one pinned guest | Broker before launch |
| Private channel | 4 KiB per message after startup, at most 16 messages, exact operation and handle types | Broker and child before allocating buffers |
| AIRK work | Three serial attempts, 48 KiB logical replies, 256 KiB on the wire, no retries | Broker before each read and while receiving bytes |
| Guest computation | 50 million fuel units including parsing | Wasmtime with [fuel enabled](https://docs.rs/wasmtime/latest/wasmtime/struct.Store.html#method.set_fuel) |
| Guest storage | One 32 MiB linear memory, one table of at most 4,096 entries, a smaller QuickJS heap and a stack cap | [Wasmtime store limits](https://docs.rs/wasmtime/latest/wasmtime/struct.StoreLimitsBuilder.html) and [QuickJS limits](https://bellard.org/quickjs/quickjs.html) |
| Elapsed time | Five seconds from admission, including startup and time waiting on AIRK | Independent parent watchdog |
| Answer | Three unique row handles for this task, 16 KiB with citations and coverage | Broker before delivery |

Fuel counts guest work. [It cannot interrupt a blocked host call](https://docs.rs/wasmtime/latest/wasmtime/struct.Config.html#method.epoch_interruption). [Linear memory limits](https://docs.rs/wasmtime/latest/wasmtime/trait.ResourceLimiter.html) also exclude native allocations. Bound host queues and buffers separately. Measure the full child’s memory and enforce a platform-specific process budget before enabling scripts on a host.

On cancellation, timeout or disconnect, stop new reads, [request cancellation of any outstanding MCP call](https://modelcontextprotocol.io/specification/2025-11-25/basic/utilities/cancellation), close the pipe, terminate and reap the child, ignore late replies and discard buffered evidence. Cancellation can race a completed response. Never rely on the server stopping instantly.

A trap, invalid handle, malformed frame or hard limit ends the trial with a broker-generated reason. An AIRK refusal keeps its original typed details. JavaScript cannot catch a refusal and turn it into success. A successful partial page still carries all its gaps. If required metadata cannot fit, report the limit without presenting a misleading answer.

**Threat boundary.** Both the script and indexed text may be hostile. The broker fixes the allowed queries from the approved task independently of the script. It must never turn retrieved text into source code. Keep raw evidence in memory and out of logs and saved programs. Handle choices and timing can still reveal information, so send results only to the original authorized client. Trust in the broker, OS, Wasmtime and AIRK remains necessary. A compromised native broker or a different same-account program with direct file access is outside this protection.

## If the tests succeed

| Stage | Deliverable | Decision |
| --- | --- | --- |
| 1. Fixed helper | A developer-written local operation for distinct test files | If it clears the byte, correctness and latency criteria, keep this useful operation and try the sandbox on synthetic data. |
| 2. Generated program | A research client with the restricted API, separate runner and independent answer keys | Compare with the best direct calls and equivalent fixed recipes on varied tasks. Include startup, script generation, corrections, actual tokens, calls and latency. If recipes do just as well, keep the fixed recipes. Any safety failure stops the trial. |
| 3. Optional client | A signed local broker, pinned interpreter module, platform runner, generated declarations and a short usage guide | Enable only on qualified hosts after explicit product, dependency and packaging approval. |

### What a developer could ask

The strongest case is a question that combines a few reads differently each time. Extend the client with small reviewed operations only where real tasks justify them.

| Question | How it would work | What the answer establishes |
| --- | --- | --- |
| Which test files mention both the old and new API names? | Bind two searches to the two approved names. Reuse file handles across those searches. Let the program intersect the handles and return a pair of citations per file. | Both names appear in the selected evidence. A partial search cannot prove a file has only one of them. |
| For the first two payout requirements, show a different test file for each if possible. | Read one bounded document page. The broker extracts fully delimited IDs from eligible cited rows and issues ID handles. Each handle authorizes one exact test search. The program prefers different file handles. | At most three reads produce requirement and test citations side by side. A mention does not prove a passing test. |
| Which of these earlier citations can I still use? | Bind up to three supplied references. The broker reopens each with `read_source` under current sharing rules and preserves verification status. | Which passages AIRK could confirm. A refusal ends the run without revealing why a hidden location is unavailable. |

For the second question, a future program could express the preference in a few lines. The broker would associate each pick with the original requirement and report any ID without a selected test.

```js
function chooseTests(api) {
  const used = new Set()
  const picks = []
  for (const id of api.requirements().slice(0, 2)) {
    const hits = api.tests(id)
    const pick = hits.find(hit => !used.has(hit.file)) ?? hits[0]
    if (pick) {
      used.add(pick.file)
      picks.push(pick.row)
    }
  }
  return picks
}
```

### What would ship

An agent client could start the broker as a second local MCP entry with one proposed tool, `select_evidence`. The user would enable it for a configured shared scope. The client would display the allowed task, read limit and deadline for approval before starting a run. The broker would accept a supported task identifier, validated task inputs and source. The scope and ceilings stay under host control. The tool would return cited evidence, coverage, omissions, stop reason and usage. Ordinary AIRK tools would remain available for simpler questions. AIRK would still [count each underlying call](../../crates/airk-service/src/service_runtime/CONTRACT.md#counts-of-agent-calls-decision-191), launch no agent and store no script.

Qualify Windows x64, Linux x64, Intel Mac and Apple silicon separately. Ship the same guest with a native runner for each platform, with no runtime downloads. Test offline startup, cancellation during a blocked read, resource exhaustion, bad handles, changed sharing, child cleanup and refusal parity. On a [signed Mac build](../development/macos-build.md), verify the hardened runtime permits the chosen execution mode. Evaluate [Wasmtime’s Pulley interpreter](https://docs.wasmtime.dev/examples-pulley.html) before considering any new executable-memory entitlement. A host without these checks keeps direct calls and any qualified fixed helper.

## What might belong in AIRK later

Astra proposed starting with the fixed operation. Fable identified a simpler product option if distinct-file searches prove common. A `search` option for one result per file could also reduce the work sent over the wire. It would need a decision on the meaning of totals, ordering, pagination and compatibility.

If several clients struggle to interpret results, consider publishing [MCP output schemas](https://modelcontextprotocol.io/specification/2025-11-25/server/tools#tool). Generate them from the existing Rust contracts after a separate contract decision. [Cloudflare’s connector](https://github.com/cloudflare/agents/blob/main/packages/codemode/src/connectors/mcp.ts) already accepts output schemas.

Neither change is needed for the experiment. [`airk batch`](../cli-reference.md#airk-batch) handles independent owner reads and cannot feed page one’s continuation into page two. Keep agent reads on the agent interface. Leave code execution and model coordination outside AIRK.
