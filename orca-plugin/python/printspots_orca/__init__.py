"""PrintSpots for OrcaSlicer: turn photos into multi-layer grayscale prints."""
import orca

from .capability import PrintSpots


@orca.plugin
class PrintSpotsPlugin(orca.base):
    def register_capabilities(self):
        orca.request_permissions(threading=True)
        orca.register_capability(PrintSpots)
