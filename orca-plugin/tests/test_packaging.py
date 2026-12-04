import sys
from importlib.metadata import distribution
from pathlib import Path

import pytest

from printspots_orca import _native


@pytest.mark.skipif(sys.platform != "win32", reason="Windows DLL imports")
def test_windows_module_does_not_need_python3_dll():
    """OrcaSlicer's bundled Python ships python312.dll but not the stable-ABI python3.dll, so an
    abi3 build fails to load there with an empty error. Build Windows wheels with
    --no-default-features (see Cargo.toml)."""
    data = open(_native.__file__, "rb").read().lower()
    assert b"python3.dll" not in data
    assert b"python312.dll" in data


PLUGIN_DIR = Path(__file__).resolve().parent.parent
LICENSES = ("LICENSE", "LICENSE-APACHE")


@pytest.mark.parametrize("name", LICENSES)
def test_license_copies_match_repository_root(name):
    """Wheel license files must live next to pyproject.toml, so the plugin keeps copies."""
    assert (PLUGIN_DIR / name).read_bytes() == (PLUGIN_DIR.parent / name).read_bytes()


def test_wheel_ships_licenses():
    files = {Path(str(file)).name for file in distribution("printspots-orca").files}
    assert set(LICENSES) <= files
