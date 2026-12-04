# SPDX-License-Identifier: Apache-2.0
"""Make this folder and the agent-study harness importable, whichever way a script is started."""
from __future__ import annotations

import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
EVAL = HERE.parent / "arbiter-answer-eval"

for folder in (HERE, EVAL):
    if str(folder) not in sys.path:
        sys.path.insert(0, str(folder))
