"""Detect Python files running against a native module from another build.

OrcaSlicer cannot unload a native module, so after an update without a restart the new Python
files run against the old extension. The build stamps both the extension and `_build.py` with a
fingerprint of the Python files, so this is a string comparison with no file access.
"""
from ._build import PY_FINGERPRINT

RESTART_MESSAGE = "PrintSpots was updated while OrcaSlicer was running. Restart OrcaSlicer to finish the update."


def native_matches(native):
    return getattr(native, "PY_FINGERPRINT", None) == PY_FINGERPRINT
