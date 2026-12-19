# Faster Trim delivery

**Accepted by the owner · 19 December 2026**

Follow the [test and repair checkpoints](../../trim-plan.md#test-and-repair-checkpoints) and [installer sequence](../../drastically-simplify/implementation-plan.md). The owner accepted four scheduled installers and a conditional third pair. Release, push, spending, machine access and compatibility limits remain unchanged.

## Where T02 lost time

The Windows journey stopped four times. Three stops exposed assumptions in the fixture or its expected results. One exposed a product defect in scoped doctor. The four live commands took 29.3 seconds combined. Five formatting and Clippy runs took 323.8 seconds and four test compilations took 215.3 seconds. One mistaken binary selector spent another 64.2 seconds without running a test. These are command durations from T02/validation-journey-1 through -5. They exclude reviewer turnaround and do not predict a release date.

## Change the work inside each package now

- **Write the acceptance cases alongside the implementation.** The reviewer derives expected answers from contracts and original fixtures before seeing the candidate. The lead checks names, argument shapes, limits and selectors against the actual clients. Both check the failure paths beyond the first assertion.
- **Find independent failures together.** Give setup, owner reads, agent refusals and edit recovery separately reported checks. Use the same verified pair where isolation permits. Stop the failing operation. Continue independent diagnostics only when their prerequisites passed and the fixture remains safe. Retain one complete journey for confirmation.
- **Return one list of corrections.** Hold one review of the frozen source and its tests, then review changed paths and affected consumers. Keep the assigned pair through corrections and retain any unresolved disagreements. A changed contract or access boundary reopens the relevant review.
- **Reuse the build.** Check selector names and nonzero counts before expensive runs. Use the warm target with one Cargo owner. For a test-only correction, reuse matching client and service images when their inputs and hashes agree. Batch compatible selectors. Run the applicable validation matrix on the corrected source and retain passing results for unchanged inputs.
- **Report outcomes.** Keep detailed commands and hashes in private receipts. Give the owner the accepted change, failed requirement or decision needed, and next action. Measure elapsed time to a signed-off milestone, repeated build time, failed fixture assumptions and handoffs awaiting integration.

## Replace eight scheduled private installers with four

Keep T02–T17 as traceable work packages. Close each source package with its required tests, review and local commit. The following checkpoints combine installed verification. Keep the original acceptance cases and record which candidate actually ran each one.

| Checkpoint | Packages | Installed evidence |
| --- | --- | --- |
| Foundation | T02–T05 | First installer 1.9.201. Verify 1.9.15 replacement, clean rebuild, folder approval, deterministic search, doctor, recovery, portable startup and agent access held closed. |
| CLI and evidence | T06–T11 | Verify freshness, nested roots, group permissions, cursor and batch behavior, profile size, Office locations and the complete Payments investigation. |
| Browser, editor and distribution | T12–T14 | Verify standalone browser and Help, editor parity, offline VSIX, standalone and ZIP journeys, install order, coexistence, recovery and removal. |
| Agent clients and guides | T15–T16 | Verify shared access enforcement, real MCP and HTTP parity, revocation, guide discovery, installation, updates, removal and client handoff. |

T17 still qualifies the frozen release candidate across every required platform and package, with performance, signing, recovery, owner and release checks intact. A new installer always consumes the next unused number. A setup, signing, packaging or platform change that needs earlier installed proof triggers a targeted build at that point. The tradeoff is later discovery of installation-only issues between checkpoints. Do not defer a known installation blocker.

## Overlap work where ownership is clear

Keep two pairs by default. Allow a third only for independent files within the active increment when capacity is verified and fewer than two completed handoffs await integration. Keep one integration owner and one Cargo writer per target. Keep all 28 assignments, with Grok reviewing 14 and Antigravity reviewing 14.

After T02 lands, start T03a on CLI and editor callers, T03b on browser and service callers, and T04a on PDF and OCR ingest. T03a and T03b freeze the caller list before deleting handlers. T04a leaves shared registrations and manifests to their assigned owners. When the first pair frees up, start T04d's test inventory. T04b waits for the CLI and service files. T04c owns final dependency removal after the last consumer is gone. T05 uses the reviewed model-free preflight before packaging.

If a third seat is unavailable or the review queue reaches its limit, use two pairs and drain integration first. Reassess after the foundation checkpoint using actual build time and review backlog. Four scheduled installers remove four packaging cycles before corrections. The total time saved depends on the failures found.
