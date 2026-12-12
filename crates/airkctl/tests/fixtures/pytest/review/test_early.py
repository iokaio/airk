# SPDX-License-Identifier: Apache-2.0
import pytest


def test_first():
    assert False


def test_cancel():
    pytest.exit("stop the fixture", returncode=1)


def test_remaining():
    pass
