# gte model catalog review

The service and packagers use the same five file pins in [gte-catalog.json](gte-catalog.json).
The schema identifier is `airk.workbench.gte-catalog/1`. The model and revision identify the
publisher snapshot. The `install_relative_dir` is relative to the payload root. Every
`files` row gives the filename as `path`, its exact length in `bytes` and its lowercase
`sha256`. Paths are single filenames and occur once each. Verify exact bytes before use.

The pinned publisher snapshot stores its ONNX graphs under `onnx/`, and
the tokenizer and configuration at its root. Staging places the three files directly in
the model directory. The shipped graph is `model_int8.onnx`, which runs on CPU. Decision 86
removed `model_fp16.onnx` from the catalog. The upstream `model.onnx` (FP32) is used only
for reference measurements and is excluded from the payload. [Publisher snapshot](https://huggingface.co/Alibaba-NLP/gte-reranker-modernbert-base/tree/f7481e6055501a30fb19d090657df9ec1f79ab2c)

On 5 December 2026 the scorer seat independently checked the four publisher files from
the measurement spike after copying them into the ignored seat cache. It also checked the
Apache-2.0 text and attribution supplied by the packaging seat. Both legal files are staged
from `scripts/workbench-scoring/` using their final payload filenames. The user accepted
the licensing declarations and remaining training-data risk in Decision 74. Any changes to
these pins or their provenance require coordinator review before integration.
