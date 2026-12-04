"""Test helpers. The plugin package imports `orca`, which only exists inside OrcaSlicer."""
import struct
import sys
import types
import zlib

import pytest


def _install_fake_orca():
    orca = types.ModuleType("orca")

    class Base:
        pass

    orca.base = Base
    orca.plugin = lambda cls: cls
    orca.register_capability = lambda cls: None
    orca.request_permissions = lambda **kwargs: None
    orca.script = types.SimpleNamespace(ScriptPluginCapabilityBase=Base)
    orca.ExecutionResult = types.SimpleNamespace(success=lambda message="": message)
    sys.modules["orca"] = orca


_install_fake_orca()


def make_png(width, height, pixel):
    """A tiny PNG without third-party libraries. `pixel(x, y)` returns (r, g, b, a)."""
    rows = b"".join(
        b"\0" + b"".join(bytes(pixel(x, y)) for x in range(width)) for y in range(height)
    )

    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

    header = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", header)
        + chunk(b"IDAT", zlib.compress(rows))
        + chunk(b"IEND", b"")
    )


@pytest.fixture
def gradient_png():
    return make_png(32, 24, lambda x, y: (x * 8, x * 8, x * 8, 255))
