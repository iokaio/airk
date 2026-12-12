# SPDX-License-Identifier: Apache-2.0
"""Verify the embedded Workbench scorer in a packaged native service."""

import argparse
import hashlib
import json
import math
from pathlib import Path
import platform
import shutil
import stat
import subprocess
from tempfile import TemporaryDirectory

ROOT = Path(__file__).resolve().parents[1]
SOURCES = ROOT / "scripts/workbench-scoring"
CATALOG = SOURCES / "gte-catalog.json"
MODEL = "Alibaba-NLP/gte-reranker-modernbert-base"
REVISION = "f7481e6055501a30fb19d090657df9ec1f79ab2c"


def file_size(path):
    facts = path.lstat()
    if (not stat.S_ISREG(facts.st_mode) or facts.st_nlink != 1
            or getattr(facts, "st_file_attributes", 0) & 0x400):
        raise ValueError(f"Workbench model file is linked or special: {path}")
    return facts.st_size


def verify_runtime(root, os_name, *, portable=False):
    model_root = root / "runtime" if os_name == "macos" and portable else root
    executable = (model_root / "AIRK.app/Contents/MacOS/airksvc" if os_name == "macos"
                  else root / ("runtime" if portable else "service")
                  / ("airksvc.exe" if os_name == "windows" else "airksvc"))
    file_size(executable)
    reply = subprocess.run(
        [str(executable), "--verify-workbench-scoring-runtime"],
        cwd=root,
        stdout=subprocess.PIPE,
        check=True,
        timeout=120,
    )
    if len(reply.stdout) > 16 << 10:
        raise ValueError("Workbench scoring verification reply exceeds its byte limit")
    report = json.loads(reply.stdout)
    identity = {
        "catalog_sha256": hashlib.sha256(CATALOG.read_bytes()).hexdigest(),
        "model": MODEL,
        "revision": REVISION,
    }
    if not isinstance(report, dict) or any(report.get(key) != value for key, value in identity.items()):
        raise ValueError("Packaged service Workbench model identity differs")
    if report.get("backend") != "cpu" or report.get("tolerance_passed") is not True:
        raise ValueError("Packaged service did not pass the gte CPU tolerance check")
    logit = report.get("logit")
    peak = report.get("peak_resident_bytes")
    if type(logit) not in (float, int) or not math.isfinite(logit) or type(peak) is not int or peak <= 0:
        raise ValueError("Packaged service gte measurements are invalid")
    return report


def verify_portable_runtime(root, os_name):
    report = verify_runtime(root, os_name, portable=True)
    if os_name == "macos":
        # The complete app has the identical internal topology in the DMG and ZIP.
        return {"portable": report, "installer": verify_runtime(root / "runtime", os_name)}
    service = "airksvc.exe" if os_name == "windows" else "airksvc"
    with TemporaryDirectory(prefix=".airk-gte-installer-layout-", dir=root.parent) as temporary:
        installer = Path(temporary)
        (installer / "service").mkdir()
        shutil.copy2(root / "runtime" / service, installer / "service" / service)
        return {"portable": report, "installer": verify_runtime(installer, os_name)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--verify-runtime", type=Path, help="Verify the extracted service installer payload")
    mode.add_argument("--verify-portable-runtime", type=Path, help="Verify the extracted portable root and an installer-layout copy")
    args = parser.parse_args()
    platforms = {"Windows": "windows", "Linux": "linux", "Darwin": "macos"}
    os_name = platforms.get(platform.system())
    if os_name is None:
        parser.error("Unsupported Workbench scoring verification platform")
    report = (verify_runtime(args.verify_runtime.absolute(), os_name) if args.verify_runtime is not None
              else verify_portable_runtime(args.verify_portable_runtime.absolute(), os_name))
    print(json.dumps(report, sort_keys=True))


if __name__ == "__main__":
    main()
