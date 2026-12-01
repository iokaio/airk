# SPDX-License-Identifier: Apache-2.0
import time
from pathlib import Path

import pytest


def test_passes():
    assert 2 + 2 == 4


@pytest.mark.parametrize("value", [0, 1], ids=["plain", "has - separator"])
def test_fails(value):
    assert value > 1


def test_huge():
    pytest.fail("\n".join(f"fixture line {i:04d} " + "padding " * 10 for i in range(800)))


def test_slow():
    Path("slow-started").touch()
    time.sleep(15)
