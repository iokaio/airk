# SPDX-License-Identifier: Apache-2.0
"""Scale test fixture wait budgets without changing product deadlines."""

import os
import re


def scaled_wait(seconds):
    value = os.environ.get("AIRK_TEST_TIME_SCALE", "1")
    if re.fullmatch(r"[1-9][0-9]{0,9}", value) is None or int(value) > 4_294_967_295:
        raise ValueError("AIRK_TEST_TIME_SCALE must be a positive integer")
    return seconds * int(value)
