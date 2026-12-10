# SPDX-License-Identifier: Apache-2.0
"""Isolate unit fixtures from the caller's checked native census mode."""

import os
from unittest.mock import patch


def private_census_base(base):
    environment = {
        key: value for key, value in os.environ.items()
        if key != "AIRK_PRIVATE_CENSUS_EXPECTED_SID"
    }
    environment["AIRK_PRIVATE_CENSUS_BASE"] = str(base)
    return patch.dict(os.environ, environment, clear=True)
