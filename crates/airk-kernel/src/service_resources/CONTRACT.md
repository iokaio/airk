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
| Optional native compute (for example the recording hasher) | once per reservation, service level | the size the native owner requests; at most 16 reservations |
| Resident project | once per resident worker | 512 MiB: the worker's baseline and one bounded query materialization |
| Running job | once per grant | 768 MiB, plus the bounded extra-extractor charge per further extraction thread |

The default Balanced memory limit
is one quarter of detected memory, clamped to 2–32 GiB and capped by known
physical memory. Explicit overrides retain their existing validation and cap.
Background work and optional reservations use the same limit and leave the
ordinary query reserve available. The recording hasher continues to reserve
memory through the existing optional admission path.

## Resident limit and caps

The ordinary query reserve count is the memory limit less the service and one job, divided by 512 MiB and clamped to 1–32. The service returns observations under schema `airk.service.resources/3`. They omit provider drain counters.

[Decision 98](../../../../docs/campaigns/workbench-v2/decisions.md#workbench-v2-decisions) gives every service at least two resident slots, including on one or two logical CPUs. Initial configuration and reconfiguration use the same private slot-count constructor. The reported `resident_limit` is `max(2, min(query reserve count, preset cap))`. Slot counts control admission for new residents. Query headroom, job admission, optional reservations and pressure still follow the memory budget.

| Detected memory | Balanced and Responsive | Throughput |
|---|---|---|
| Below 15 GiB (8 GiB class, and unknown memory) | 2 | 2 |
| 15 GiB to below 30 GiB (16 GiB class) | 2 | 4 |
| 30 GiB to below 60 GiB (32 GiB class) | 4 | 8 |
| 60 GiB or more (64 GiB class and larger) | 8 | 16 |

The thresholds sit 1 GiB per 16 GiB below each class's nominal size. Firmware reserves memory before the OS reports its total, so Windows reports a 16 GiB machine as about 15.7 GiB. Throughput doubles the cap from the 16 GiB class upward. An explicit memory override (`memory_bytes`) keeps its configured byte limit and uses the budget-derived slot count with the two-slot minimum. A result below two slots is raised to two in the service resource snapshot. There is no independent worker-count setting.

## Cap refusal message

**Contract decision (user decision, 6 December 2026).** The supervisor reports a full cap as `ConnectionSetupPending::ResidentCap { resident_limit }`, only when admission's wait reason is `resident_capacity`. Memory-budget waits keep their separate setup observation. Pressure and policy refusals use `ResidentCapacity`. These use the existing code `project_capacity_busy`. The text comes from one Rust function, `airk_core::service_resources::resident_capacity_message`. The scoped setup failure carries the existing advisory `error.message` and `error.resident_limit` fields, and advises waiting at least two seconds before trying again. This is a retry hint, since AIRK cannot predict when active work will finish. The bundled Help topic "Solve a problem" explains the caps.

## Foreground reads at the limit

A waiting foreground read can reclaim a resident charge by asking an idle
owner to exit when resident capacity or the memory budget prevents the new
admission. The regular policy and memory-pressure gates still apply. The
supervisor counts the old charge until actual exit and reap, and then checks
admission again. Background work uses the same resource limits and cannot
displace an idle owner.

## Safety properties

- A resident starts while a slot is available and its 512 MiB fits beside the current reservations and observed RSS. With a slot available and too little headroom, queued project work stays pending with `memory_budget`, or `memory_pressure` when pressure is active. The supervisor can admit it when the memory check passes.
- Pressure stops new residents and new work. Pressure means reservations above the limit, observed RSS at or above the limit, or low available memory where the platform reports it. On macOS, the kernel estimates available bytes from free and pageable file-backed pages, counting the speculative pages shared by both counters once. Missing Mach telemetry remains unknown and prevents optional compute admission.
- Background work leaves headroom for up to four residents not yet started, limited to the computed (uncapped) resident limit. The cap does not change query headroom, job admission, optional reservations or pressure.
- Lowering the limit keeps existing charges until completion or confirmed process exit.

Malformed saved resource configuration still permits the control service to start.
The supervisor reports the configuration error, fences admission and accepts an explicit repair.

## Default Balanced admission (eight processors)

| Memory | Ordinary preset limit | Query reserves | Resident slots |
|---|---|---|---|
| 8 GiB | 2,048 MiB | 2 | 2 |
| 16 GiB | 4,096 MiB | 5 | 2 |
| 32 GiB | 8,192 MiB | 13 | 4 |
| 64 GiB | 16,384 MiB | 28 | 8 |
| 128 GiB | 32,768 MiB | 32 | 8 |

On both 8 GiB and 16 GiB, Balanced exposes two slots and can run two idle residents within the ordinary budget. Other active reservations or pressure can leave the second project waiting for memory.

## Tests

`cargo nextest run --profile ci -p airk-kernel --locked --timings -E 'test(service_resources::)'`. `resident_caps_matrix_lowers_only_new_residents` checks Balanced, Responsive, Throughput and the uncapped override at 8, 16, 32, 64 and 128 GiB, including unchanged query headroom. `resident_cap_threshold_edges` checks one byte below, at and above 15, 30 and 60 GiB for each preset. `capped_16_gib_keeps_uncapped_query_headroom_and_job_admission` checks that job admission is unchanged. `capped_16_gib_refuses_the_third_project_with_resident_capacity` checks the refusal reason. The focused regressions verify the private constructor, every preset on one and two CPUs, the explicit memory override, reconfiguration while a worker is running and a second project admitted after a typed memory wait. All expected values are worked by hand.
