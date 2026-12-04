import types

import orca

from printspots_orca.capability import PrintSpots


class FakeWindow:
    def __init__(self, **kwargs):
        self.kwargs = kwargs
        self.posted = []
        self.open = True

    def post(self, message):
        self.posted.append(message)

    def is_open(self):
        return self.open


def test_execute_opens_one_window_and_relays_messages(tmp_path, monkeypatch):
    windows = []

    def create_window(**kwargs):
        windows.append(FakeWindow(**kwargs))
        return windows[-1]

    monkeypatch.setattr(
        orca,
        "host",
        types.SimpleNamespace(
            plugin=types.SimpleNamespace(storage=lambda: str(tmp_path)),
            ui=types.SimpleNamespace(create_window=create_window),
        ),
        raising=False,
    )

    capability = PrintSpots()
    assert capability.execute() == "PrintSpots opened."
    assert capability.execute() == "PrintSpots is already open."
    assert len(windows) == 1

    window = windows[0]
    assert window.kwargs["title"] == "PrintSpots"
    window.kwargs["on_message"]({"type": "ready"})
    assert [m["type"] for m in window.posted] == ["init", "palette", "palettes"]

    window.kwargs["on_close"]()
    window.open = False
    assert capability.session is None
    assert capability.execute() == "PrintSpots opened."
    assert len(windows) == 2


def test_stale_native_module_asks_for_a_restart(monkeypatch):
    import printspots_orca.capability as capability_module

    messages = []
    monkeypatch.setattr(
        orca,
        "host",
        types.SimpleNamespace(ui=types.SimpleNamespace(message=lambda text, **kwargs: messages.append(text))),
        raising=False,
    )
    monkeypatch.setattr(capability_module, "native_matches", lambda native: False)
    result = PrintSpots().execute()
    assert "Restart OrcaSlicer" in result
    assert messages and "Restart OrcaSlicer" in messages[0]


def test_opening_the_window_imports_no_modules(tmp_path, monkeypatch):
    """OrcaSlicer runs execute() on a worker thread, where it blocks the .pyc cache writes of a
    first import, each with a permission dialog that freezes the window."""
    import sys

    monkeypatch.setattr(
        orca,
        "host",
        types.SimpleNamespace(
            plugin=types.SimpleNamespace(storage=lambda: str(tmp_path)),
            ui=types.SimpleNamespace(create_window=lambda **kwargs: FakeWindow(**kwargs)),
        ),
        raising=False,
    )
    before = set(sys.modules)
    capability = PrintSpots()
    assert capability.execute() == "PrintSpots opened."
    capability.window.kwargs["on_message"]({"type": "ready"})
    assert sorted(set(sys.modules) - before) == []


def test_palettes_live_outside_the_versioned_plugin_folder(tmp_path):
    from printspots_orca.capability import palette_dir

    storage = tmp_path / "OrcaSlicer" / "orca_plugins" / "plugin_data" / "printspots_orca-0.4.0-cp312"
    assert palette_dir(str(storage)) == str(tmp_path / "OrcaSlicer" / "printspots" / "palettes")
    assert palette_dir(str(tmp_path / "elsewhere")) == str(tmp_path / "elsewhere" / "palettes")
