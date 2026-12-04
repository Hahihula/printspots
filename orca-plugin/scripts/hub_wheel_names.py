"""Copy built wheels to the file names OrcaCloud expects.

OrcaCloud picks a plugin file by an OS suffix at the end of its name, such as
`printspots_orca_0.4.0_win_x86_64.whl`. OrcaSlicer rebuilds the standard wheel name from the
wheel's own metadata when installing, so renaming is safe.

Usage: python hub_wheel_names.py <wheel dir> <output dir>
"""
import re
import shutil
import sys
from pathlib import Path

WHEEL = re.compile(
    r"^(?P<name>[^-]+)-(?P<version>[^-]+)(?:-\d[^-]*)?-[^-]+-[^-]+-(?P<platform>[^-]+)\.whl$"
)
ARCHES = {"x86_64": "x86_64", "amd64": "x86_64", "aarch64": "arm64", "arm64": "arm64"}


def os_suffix(platform_tag):
    tags = platform_tag.split(".")
    if any(tag.startswith("macosx_") and tag.endswith("_universal2") for tag in tags):
        return "macosx_universal"
    tag = tags[0]
    if tag == "any":
        return "any"
    arch = next((ARCHES[name] for name in ARCHES if tag.endswith("_" + name)), None)
    if arch is None:
        raise ValueError(f"unsupported architecture in platform tag {platform_tag!r}")
    if tag.startswith(("manylinux", "musllinux", "linux")):
        return f"linux_{arch}"
    if tag.startswith("macosx_"):
        return f"macosx_{arch}"
    if tag.startswith("win"):
        return f"win_{arch}"
    raise ValueError(f"unsupported platform tag {platform_tag!r}")


def hub_name(filename):
    match = WHEEL.match(filename)
    if match is None:
        raise ValueError(f"not a wheel file name: {filename!r}")
    return f"{match['name']}_{match['version']}_{os_suffix(match['platform'])}.whl"


def main(source, target):
    target = Path(target)
    target.mkdir(parents=True, exist_ok=True)
    wheels = sorted(Path(source).glob("*.whl"))
    if not wheels:
        raise SystemExit(f"no wheels in {source}")
    for wheel in wheels:
        destination = target / hub_name(wheel.name)
        shutil.copyfile(wheel, destination)
        print(f"{wheel.name} -> {destination.name}")


if __name__ == "__main__":
    if len(sys.argv) != 3:
        raise SystemExit(__doc__)
    main(sys.argv[1], sys.argv[2])
