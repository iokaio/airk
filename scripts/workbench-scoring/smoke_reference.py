# SPDX-License-Identifier: Apache-2.0
"""Emit independent tokenizer vectors for the frozen synthetic service smoke pairs."""

import argparse
import hashlib
import json
from pathlib import Path
import struct

import tokenizers


HERE = Path(__file__).resolve().parent
PROMPT = ('<|im_start|>system\nJudge whether the Document meets the requirements '
          'based on the Query and the Instruct provided. Note that the answer can '
          'only be "yes" or "no".<|im_end|>\n<|im_start|>user\n')
SUFFIX = '<|im_end|>\n<|im_start|>assistant\n<think>\n\n</think>\n\n'
INSTRUCTION = "Given a web search query, retrieve relevant passages that answer the query"
TOKENIZER = "aeb13307a71acd8fe81861d94ad54ab689df773318809eed3cbe794b4492dae4"
WRAPPER = (
    "b09144c543bfe3e0dcde88b2bf54986c50060c9f31d9fe98916e1b7f1ad3b80b",
    "5ca215121bd0820099042d7d3949d5b77533e17ad13bb8e6104d37029e7ea54d",
)
WIDTH = 1024


def digest(data):
    return hashlib.sha256(data).hexdigest()


def view(text):
    return text.replace("\\", "\\\\").replace("<", "\\u003c").replace(">", "\\u003e")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("tokenizer", type=Path)
    args = parser.parse_args()
    source = args.tokenizer.read_bytes()
    if digest(source) != TOKENIZER or (digest(PROMPT.encode()), digest(SUFFIX.encode())) != WRAPPER:
        raise ValueError("Tokenizer or fixed wrapper pin differs")
    tokenizer = tokenizers.Tokenizer.from_buffer(source)

    def encode(text):
        return tokenizer.encode(text, add_special_tokens=False).ids

    if [encode("no"), encode("yes"), encode("<|endoftext|>")] != [[2152], [9693], [151643]]:
        raise ValueError("Score or padding label differs")
    fixture = (HERE / "smoke-pairs.json").read_bytes()
    rows = []
    for pair in json.loads(fixture):
        for arm in ("relevant", "control"):
            body = f"<Instruct>: {INSTRUCTION}\n<Query>: {view(pair['question'])}\n<Document>: {view(pair[arm])}"
            tokens = encode(PROMPT) + encode(body) + encode(SUFFIX)
            if not 0 < len(tokens) <= WIDTH:
                raise ValueError("Frozen smoke input over budget")
            pad = WIDTH - len(tokens)
            inputs = ([151643] * pad + tokens, [0] * pad + [1] * len(tokens), list(range(WIDTH)))
            raw = struct.pack("<" + str(3 * WIDTH) + "q", *[token for tensor in inputs for token in tensor])
            rows.append({"id": f"{pair['id']}-{arm}", "body_tokens": len(encode(body)),
                         "tensor_sha256": digest(raw)})
    print(json.dumps({"fixture_sha256": digest(fixture), "tokenizer_sha256": TOKENIZER,
                      "reference_tokenizers": tokenizers.__version__, "rows": rows}, indent=2))


if __name__ == "__main__":
    main()
