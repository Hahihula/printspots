"""The OrcaSlicer side of the plugin: opens the window and relays its messages."""
import os
import re

import orca

from . import _native
from .plate_loader import send_to_running_orca
from .session import Session
from .ui import load_page
from .version import RESTART_MESSAGE, native_matches


def filament_colors():
    """The plate's filament colors as #RRGGBB, in slot order, or None if they cannot be read."""
    try:
        value = orca.host.preset_bundle().full_config_value("filament_colour")
    except Exception:
        return None
    colors = re.findall(r"#[0-9A-Fa-f]{6}", str(value))
    return colors or None


def palette_dir(storage):
    """Palettes live in OrcaSlicer's data folder, outside the plugin's own folder, because that
    folder is named after the plugin version and a new version would start without them."""
    plugin_data = os.path.dirname(storage)
    orca_plugins = os.path.dirname(plugin_data)
    if os.path.basename(plugin_data) == "plugin_data" and os.path.basename(orca_plugins) == "orca_plugins":
        return os.path.join(os.path.dirname(orca_plugins), "printspots", "palettes")
    return os.path.join(storage, "palettes")


def first_layer_height():
    """The current print preset's first layer height in mm, or None if it cannot be read."""
    try:
        value = orca.host.preset_bundle().full_config_value("initial_layer_print_height")
        height = float(str(value).strip())
    except Exception:
        return None
    return height if height > 0 else None


class PrintSpots(orca.script.ScriptPluginCapabilityBase):
    # Plain class attributes: the capability instance lives as long as the plugin.
    window = None
    session = None

    def get_name(self):
        return "PrintSpots"

    def execute(self):
        if self.window is not None and self.window.is_open():
            return orca.ExecutionResult.success("PrintSpots is already open.")
        if not native_matches(_native):
            orca.host.ui.message(RESTART_MESSAGE, title="PrintSpots", icon="warning")
            return orca.ExecutionResult.success(RESTART_MESSAGE)
        storage = orca.host.plugin.storage()
        self.session = Session(
            self._post,
            os.path.join(storage, "output"),
            send_to_running_orca,
            first_layer_height,
            palette_dir=palette_dir(storage),
            filament_colors=filament_colors,
        )
        self.window = orca.host.ui.create_window(
            html=load_page(),
            title="PrintSpots",
            width=1100,
            height=760,
            on_message=self._on_message,
            on_close=self._on_close,
        )
        return orca.ExecutionResult.success("PrintSpots opened.")

    def _post(self, message):
        # Called from worker threads too; OrcaSlicer marshals window calls to the UI thread.
        window = self.window
        if window is not None:
            window.post(message)

    # Runs on the UI thread, which is where OrcaSlicer can show permission prompts.
    def _on_message(self, message):
        if self.session is not None:
            self.session.handle(message)

    def _on_close(self):
        if self.session is not None:
            self.session.close()
        self.session = None
        self.window = None
