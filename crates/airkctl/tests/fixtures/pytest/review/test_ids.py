# SPDX-License-Identifier: Apache-2.0
import pytest


@pytest.mark.parametrize("value", [True, False], ids=["item", "item] - variant"])
def test_case(value):
    assert value
