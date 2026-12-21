# SPDX-License-Identifier: Apache-2.0
"""Names and publication boundary shared by installer assembly and downloads."""
import re

TARGETS = {
    "x86_64-pc-windows-msvc": ("win32-x64", "exe", "windows_inno"),
    "aarch64-apple-darwin": ("darwin-arm64", "dmg", "macos_dmg"),
    "x86_64-apple-darwin": ("darwin-x64", "dmg", "macos_dmg"),
    "x86_64-unknown-linux-gnu": ("linux-x64", "tar.gz", "linux_tar"),
}


# The first Trim build. From here every release has twelve packages: a VSIX, an installer and a
# portable ZIP for each target, in both channels.
FIRST_VERSION = (1, 9, 201)


def required(version, channel):
    """Whether this release needs the complete package matrix; validates the version and channel."""
    if not re.fullmatch(r"(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)", version):
        raise ValueError("Invalid installer package version")
    if channel not in ("stable", "preview"):
        raise ValueError("Invalid installer channel")
    return tuple(map(int, version.split("."))) >= FIRST_VERSION


def _known(target):
    if target not in TARGETS:
        raise ValueError("Unsupported package target")
    return target


def platform(target):
    """The VS Code platform name of a target, for example `win32-x64`."""
    return TARGETS[_known(target)][0]


def artifact(version, target):
    return f"airk-{version}-{target}-installer.{TARGETS[_known(target)][1]}"


def manifest(version, target):
    return f"airk-{version}-{_known(target)}-installer.manifest.json"


def headless():
    """Frozen cross-platform installer entry point; runtime consent remains explicit."""
    return {"arguments": ["--silent"], "stdin": "closed", "prompts": False,
            "certificate_trust": "skip", "requires_reset_acknowledgement": True,
            "success_requires": "native_setup_and_readiness"}


def setup_invocation(target):
    """How a caller runs this target's installer. `{action}`, `{path}` and `{name}` are the only
    placeholders. Every value is one argument; none passes through a shell."""
    if TARGETS[_known(target)][2] == "windows_inno":
        return {"entry": None, "interpreter": None, "unattended": ["--silent"],
                "review": ["/AIRKREVIEW=1"], "approve": ["/AIRKAPPROVE={action}"], "result": ["/AIRKRESULT={path}"],
                "acknowledge_reset": ["/ACKNOWLEDGE-RESET=1"],
                "shortcut": {"automatic": ["/AUTOCLIALIAS=1"], "none": ["/NOCLIALIAS=1"], "named": ["/CLIALIAS={name}"]}}
    linux = TARGETS[target][2] == "linux_tar"
    return {"entry": "install.sh" if linux else "Install AIRK.command",
            "interpreter": "/bin/sh" if linux else "/bin/bash", "unattended": ["--silent"],
            "review": ["--review"], "approve": ["--approve", "{action}"], "result": ["--result", "{path}"],
            "acknowledge_reset": ["--acknowledge-reset"],
            "shortcut": {"automatic": [], "none": ["--no-cli-alias"], "named": ["--cli-alias", "{name}"]}}


def vsix_artifact(version, target):
    """The published VS Code package of one target."""
    return f"airk-{version}-{platform(target)}.vsix"


def vsix_manifest(version, target):
    return vsix_artifact(version, target) + "-manifest.json"


def base_vsix(version):
    """The extension job's platform-independent build input. It is never published."""
    return f"airk-{version}.vsix"


def portable_artifact(version, target):
    return f"airk-{version}-{_known(target)}-portable.zip"


def portable_manifest(version, target):
    return f"airk-{version}-{_known(target)}-portable.manifest.json"


def packages(version):
    """The twelve release packages."""
    return {name for target in TARGETS for name in
            (vsix_artifact(version, target), artifact(version, target), portable_artifact(version, target))}
