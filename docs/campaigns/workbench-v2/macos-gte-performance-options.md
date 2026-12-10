# macOS CPU scoring measurements before the candle migration

**Historical measurements, superseded 10 December 2026.** The earlier 1.9 candidate used an INT8 gte model and static ONNX Runtime 1.30.0. The table records its warm medians on the 8 GiB A18 Pro Mac Neo running macOS 26.5.1. For the current service, see the [candle measurements](onnx-removal-plan.md#native-measurements-on-10-december-2026).

| Pairs | Tokens per pair | Warm median |
| ---: | ---: | ---: |
| 4 | 111 | 214.40 ms |
| 4 | 512 | 1,259.85 ms |

The eight-pair case used two four-pair CPU calls. The measurements describe that machine and workload. The [scoring contract](scoring-contract.md) defines how Search and Screen context retain results at the deadline.
