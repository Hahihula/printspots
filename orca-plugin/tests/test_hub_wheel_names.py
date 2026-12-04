import importlib.util
from pathlib import Path

import pytest

SCRIPT = Path(__file__).parent.parent / "scripts" / "hub_wheel_names.py"
spec = importlib.util.spec_from_file_location("hub_wheel_names", SCRIPT)
hub_wheel_names = importlib.util.module_from_spec(spec)
spec.loader.exec_module(hub_wheel_names)


@pytest.mark.parametrize(
    ("wheel", "expected"),
    [
        ("printspots_orca-0.4.0-cp312-abi3-manylinux_2_28_x86_64.whl", "linux_x86_64"),
        ("printspots_orca-0.4.0-cp312-abi3-manylinux_2_28_aarch64.whl", "linux_arm64"),
        ("printspots_orca-0.4.0-cp312-abi3-macosx_10_12_x86_64.macosx_11_0_arm64.macosx_10_12_universal2.whl", "macosx_universal"),
        ("printspots_orca-0.4.0-cp312-abi3-macosx_11_0_arm64.whl", "macosx_arm64"),
        ("printspots_orca-0.4.0-cp312-abi3-win_amd64.whl", "win_x86_64"),
        ("printspots_orca-0.4.0-cp312-abi3-win_arm64.whl", "win_arm64"),
    ],
)
def test_hub_names(wheel, expected):
    assert hub_wheel_names.hub_name(wheel) == f"printspots_orca_0.4.0_{expected}.whl"


def test_unknown_platform_is_rejected():
    with pytest.raises(ValueError):
        hub_wheel_names.hub_name("printspots_orca-0.4.0-cp312-abi3-win32.whl")
