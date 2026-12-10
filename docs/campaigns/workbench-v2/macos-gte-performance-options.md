# macOS CPU scoring measurements

AIRK 1.9 indexes and scores on the CPU on every platform. On the 8 GiB A18 Pro Mac Neo running macOS 26.5.1, the built-in INT8 gte model and static ONNX Runtime 1.30.0 produced the following warm medians.

| Pairs | Tokens per pair | Warm median |
| ---: | ---: | ---: |
| 4 | 111 | 214.40 ms |
| 4 | 512 | 1,259.85 ms |

The eight-pair case used two four-pair CPU calls. The measurements describe that machine and workload. The [scoring contract](scoring-contract.md) defines how Search and Screen context retain results at the deadline.
