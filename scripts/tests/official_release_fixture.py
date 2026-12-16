# SPDX-License-Identifier: Apache-2.0
"""Write the release the VS Code installer must read, as the release scripts define it.

The VS Code tests run this file and use its output in place of GitHub. Nothing
here writes an asset name, a payload path or a manifest field for the
extension: the asset list and release.json come from publication-contract.py,
each installer manifest is accepted by github-release.py `verify_installer`,
which also compares its payload with the layout of the three packagers, and the
setup images are read at the program paths each packager declares. Which files
have a build attestation comes from the attest steps of github-release.yml.

    python scripts/tests/official_release_fixture.py OUTPUT [VERSION]

OUTPUT must be a new folder. It receives release.json, each installer, each
installer manifest and expected.json. The installers hold fictional bytes; no
signature or installation is claimed.
"""
from fnmatch import fnmatchcase
import hashlib
import json
from pathlib import Path
import re
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import test_github_release as fixtures  # noqa: E402

release = fixtures.release
publication = release.publication
standalone = release.standalone


def installer(directory, target, version):
    """One installer folder that release assembly accepts for `version`."""
    maker = fixtures.ServicePairReleaseContracts("standalone_fixture")
    folder, runtime, receipt = maker.standalone_fixture(directory, target, version, fixtures.split_fixture)
    if "windows" in target:
        receipt["compiler"] = dict(fixtures.REVIEWED_COMPILER)
        maker.write_installer(folder, receipt)
    release.verify_installer(folder, target, fixtures.COMMIT, version, runtime)
    return folder, receipt


def images(target, payload):
    """The digests setup records for both programs, at the paths the target's packager declares."""
    system = release.receipts.platform_of(target)[0]
    packager = release.module("release_fixture_" + system, f"package-standalone-{system}.py")
    executables = packager.SERVICE_EXECUTABLES if system == "windows" else packager.SERVICE_IMAGES
    return {role: payload["payload/" + path] for role, path in executables.items()}


def attested(version, published):
    """The published files that github-release.yml attests in a stable release."""
    workflow = (release.ROOT / ".github/workflows/github-release.yml").read_text(encoding="utf-8")
    patterns = []
    for step in workflow.split("\n      - ")[1:]:
        if "uses: actions/attest@" not in step:
            continue
        block = re.search(r"^          subject-path: (?:\|\n((?:            .+\n?)+)|(.+))", step, re.M)
        patterns += (block[1] or block[2]).split("\n")
    folder = "artifacts/github-release/"
    names = [line.strip().replace("${{ needs.preflight.outputs.version }}", version) for line in patterns if line.strip()]
    if not names or any(not name.startswith(folder) or "${{" in name for name in names):
        raise ValueError(f"Attested paths are not understood: {names}")
    return sorted(name for name in published if any(fnmatchcase(folder + name, pattern) for pattern in names))


def write(output, version):
    output.mkdir(parents=True, exist_ok=False)
    digests = {name: hashlib.sha256(name.encode()).hexdigest() for name in publication.release_assets(version, "stable")}
    expected = {"version": version, "published": sorted(set(digests) | publication.record_files(version)), "targets": {}}
    expected["attested"] = attested(version, expected["published"])
    with tempfile.TemporaryDirectory() as temporary:
        for target in standalone.TARGETS:
            work = Path(temporary) / target
            work.mkdir()
            folder, receipt = installer(work, target, version)
            artifact, manifest = standalone.artifact(version, target), standalone.manifest(version, target)
            for source, name in ((folder / artifact, artifact), (folder / "installer.json", manifest)):
                (output / name).write_bytes(source.read_bytes())
                digests[name] = release.digest(output / name)
            expected["targets"][target] = {"installer": artifact, "manifest": manifest,
                                           "images": images(target, receipt["payload"]),
                                           "files": sorted(receipt["payload"])}
    record = {"schema": publication.RELEASE, "tag": release.identity(version), "package_version": version,
              "commit": fixtures.COMMIT, "tree": fixtures.SPLIT_TREE, "channel": "stable", "run_id": "456",
              "attempt": "1", "assets": digests, "producer": fixtures.split_producer(),
              "installers": publication.installer_rows(version, "stable")}
    publication.validate_release(record)
    (output / "release.json").write_text(json.dumps(record, indent=2) + "\n", encoding="utf-8")
    (output / "expected.json").write_text(json.dumps(expected, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    if len(sys.argv) not in (2, 3):
        raise SystemExit("Usage: official_release_fixture.py OUTPUT [VERSION]")
    write(Path(sys.argv[1]), sys.argv[2] if len(sys.argv) == 3 else release.tomllib.loads(
        (release.ROOT / "Cargo.toml").read_text(encoding="utf-8"))["workspace"]["package"]["version"])
