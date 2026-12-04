import types
from pathlib import Path

import printspots_orca
from printspots_orca import _build, _native
from printspots_orca.version import native_matches

SKIPPED_SUFFIXES = (".pyc", ".so", ".pyd", ".dll", ".dylib")


def package_fingerprint(root):
    """FNV-1a over each file's relative path and contents. Must match orca-plugin/build.rs."""
    root = Path(root)
    files = sorted(
        (path.relative_to(root).as_posix(), path)
        for path in root.rglob("*")
        if path.is_file()
        and "__pycache__" not in path.relative_to(root).parts
        and path.name != "_build.py"
        and not path.name.endswith(SKIPPED_SUFFIXES)
    )
    value = 0xCBF29CE484222325
    for relative, path in files:
        for chunk in (relative.encode("utf-8"), b"\0", path.read_bytes(), b"\0"):
            for byte in chunk:
                value = ((value ^ byte) * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return f"{value:016x}"


def test_installed_files_match_the_fingerprint_of_both_builds():
    installed = package_fingerprint(Path(printspots_orca.__file__).parent)
    assert _build.PY_FINGERPRINT == installed
    assert _native.PY_FINGERPRINT == installed
    assert native_matches(_native)


def test_a_native_module_from_another_build_is_detected():
    assert not native_matches(types.SimpleNamespace(PY_FINGERPRINT="0" * 16))
    assert not native_matches(types.SimpleNamespace())


def test_fingerprint_ignores_caches_and_follows_content(tmp_path):
    (tmp_path / "a.py").write_text("x = 1")
    before = package_fingerprint(tmp_path)
    (tmp_path / "__pycache__").mkdir()
    (tmp_path / "__pycache__" / "a.pyc").write_bytes(b"ignored")
    (tmp_path / "_build.py").write_text("PY_FINGERPRINT = 'x'")
    assert package_fingerprint(tmp_path) == before
    (tmp_path / "a.py").write_text("x = 2")
    assert package_fingerprint(tmp_path) != before
