# Service resource admission contract

Owner: `airk-kernel::service_resources` ([source](../service_resources.rs)). The project supervisor calls it from its single admission actor. [Service resources](../../../../docs/architecture/service/service-resources.md) describes the presets, overrides and observations.

## Stored policy

The host decodes `resources-1.4.json` directly as `ResourceConfiguration`.
The same closed fields and validation apply on disk and on the wire.

## Reservations

Admission compares a sum of reservations with the memory limit. The reservations are estimates, not OS limits.

| Charge | Counted | Size |
|---|---|---|
| Service and watcher | once per service | 32 MiB plus 1/64 of detected memory, 128–768 MiB |
| Shared embedding model | once per service | 384 MiB for the first MiniLM lane, plus 96 MiB per additional lane ever granted |
| Optional native compute (for example a scorer) | once per reservation, service level | the size the native owner requests; at most 16 reservations |
| Resident project | once per resident worker | 512 MiB: the worker's baseline and one bounded query materialization |
| Running job | once per grant | 768 MiB, plus the bounded extra-extractor charge per further extraction thread |

No shared model is charged per project. The built-in scoring session runs on CPU (decision 86) and is not charged to a project. It reserves 1,280 MiB for the first Candle lane and 256 MiB for a second. The host observation must cover that charge plus 256 MiB of headroom. The configured service memory limit and current reservations apply independently. Its thread count follows the resource preset.

With local inference and the default Balanced memory policy, the automatic
limit can grow to fit the scorer, service, encoder, ordinary query reserve
and one minimum background job together. The floor includes a second scorer
lane from eight logical CPUs onward. When the ordinary query reserve budgets
one resident, the floor includes the second resident slot if the extra 512 MiB
fits within the half-memory guard. If only the query-reserve floor fits, that
floor still applies. The increase requires known total memory, and the selected
floor must fit within half of it. The original preset budget determines encoder
threads and query reserves at startup. Where
that budget could already admit the first scorer lane, background work gains
the added headroom only while optional compute holds a reservation. Other
presets and explicit memory limits keep their original admission rules.

## Resident limit and caps

The ordinary query reserve count is `(limit − model − service − one job) / 512 MiB`, clamped to 1–32. Default and override inference-thread counts are lowered, down to one, until the budget holds the service, one job and one resident.

[Decision 98](../../../../docs/campaigns/workbench-v2/decisions.md#workbench-v2-decisions) gives every service at least two resident slots, including on one or two logical CPUs. Initial configuration and reconfiguration use the same private slot-count constructor. The reported `resident_limit` is `max(2, min(query reserve count, preset cap))`. Slot counts control admission for new residents. Query headroom, job admission, optional reservations and pressure still follow the memory budget.

| Detected memory | Balanced and Responsive | Throughput |
|---|---|---|
| Below 15 GiB (8 GiB class, and unknown memory) | 2 | 2 |
| 15 GiB to below 30 GiB (16 GiB class) | 2 | 4 |
| 30 GiB to below 60 GiB (32 GiB class) | 4 | 8 |
| 60 GiB or more (64 GiB class and larger) | 8 | 16 |

The thresholds sit 1 GiB per 16 GiB below each class's nominal size. Firmware reserves memory before the OS reports its total, so Windows reports a 16 GiB machine as about 15.7 GiB. Throughput doubles the cap from the 16 GiB class upward. An explicit memory override (`memory_bytes`) keeps its configured byte limit and uses the budget-derived slot count with the two-slot minimum. A result below two slots is raised to two and reported in Service resources. There is no independent worker-count setting.

## Cap refusal message

**Contract decision (user decision, 6 December 2026).** The supervisor reports a full cap as `ConnectionSetupPending::ResidentCap { resident_limit }`, only when admission's wait reason is `resident_capacity`. A refusal caused by memory budget, pressure or policy stays `ResidentCapacity`. Both carry the code `project_capacity_busy`. The text comes from one Rust function, `airk_core::service_resources::resident_capacity_message`. For a cap, the MCP scoped setup-failure envelope adds the advisory `error.message` and `error.resident_limit`. Its code, `retryable`, `retry_after_ms` and `fresh_brokerage_required` are unchanged, so retry decisions do not change. VS Code, Admin and the CLI show the bare code until 1.9.x ([known issue](../../../../docs/campaigns/workbench-v2/known-issues.md)). The bundled Help topic "Recover from an error" explains the caps in the same words.

## Safety properties

- A resident starts while a slot is available and its 512 MiB fits beside the current reservations and observed RSS. With a slot available and too little headroom, queued project work stays pending with `memory_budget`, or `memory_pressure` when pressure is active. The supervisor can admit it when the memory check passes.
- Pressure stops new residents and new work. Pressure means reservations above the limit, observed RSS at or above the limit, or low available memory where the platform reports it. On macOS, the kernel estimates available bytes from free and pageable file-backed pages, counting the speculative pages shared by both counters once. Missing Mach telemetry remains unknown and prevents optional compute admission.
- Background work leaves headroom for up to four residents not yet started, limited to the computed (uncapped) resident limit. The cap does not change query headroom, job admission, optional reservations or pressure.
- Lowering the limit keeps existing charges until completion or confirmed process exit.

Malformed saved resource configuration still permits the control service to start.
Candle sizes its CPU pools from the default configuration while the supervisor
reports the configuration error, fences admission and accepts an explicit repair.

## Default Balanced admission (eight processors)

| Memory | Ordinary preset limit | Query reserves | Resident slots |
|---|---|---|---|
| 8 GiB | 2,048 MiB | 1 | 2 |
| 16 GiB | 4,096 MiB | 5 | 2 |
| 32 GiB | 8,192 MiB | 12 | 4 |
| 64 GiB | 16,384 MiB | 28 | 8 |
| 128 GiB | 32,768 MiB | 32 | 8 |

On both 8 GiB and 16 GiB, Balanced exposes two slots and can run two idle residents within the ordinary budget. Other active reservations or pressure can leave the second project waiting for memory.

## Tests

`cargo nextest run --profile ci -p airk-kernel --locked --timings -E 'test(service_resources::)'`. `resident_caps_matrix_lowers_only_new_residents` checks Balanced, Responsive, Throughput and the uncapped override at 8, 16, 32, 64 and 128 GiB, including unchanged query headroom. `resident_cap_threshold_edges` checks one byte below, at and above 15, 30 and 60 GiB for each preset. `capped_16_gib_keeps_uncapped_query_headroom_and_job_admission` checks that job admission is unchanged. `capped_16_gib_refuses_the_third_project_with_resident_capacity` checks the refusal reason. The focused regressions verify the private constructor, every preset on one and two CPUs, the explicit memory override, reconfiguration while a worker is running and a second project admitted after a typed memory wait. All expected values are worked by hand.
