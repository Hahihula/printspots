"""Plugin state and the message protocol with the page. Independent of OrcaSlicer, so it is testable.

Messages from the page have a "type":
  ready, image, settings, create, send, cancel                  generating a model
  palette (import a file), palette_select, palette_reset,
  palette_save (from the calibration photo)                     palettes
  calibration                                                   the calibration print
Replies use the types init, palette, palettes, progress, preview, created, calibration_created,
confirm_uncalibrated, sent, send_failed, idle and error. "create" with an uncalibrated palette
only builds the model when it carries "confirm_uncalibrated": true. Work runs on one background job at a time, and a new job
cancels the previous one.
"""
import base64
import os
import re
import sys
import threading

from . import _native

UNCALIBRATED_MAX_LAYERS = 19
PALETTE_SUFFIX = ".ron"

DEFAULT_SETTINGS = {
    "image_size_mm": 100.0,
    "base_thickness_mm": 1.0,
    "layer_thickness_mm": 0.05,
    "min_feature_mm": 0.8,
    "flat_top": False,
    "add_pads": False,
    "max_pixels": 600,
}
FLOAT_SETTINGS = ("image_size_mm", "base_thickness_mm", "layer_thickness_mm", "min_feature_mm")
BOOL_SETTINGS = ("flat_top", "add_pads")

DEFAULT_CALIBRATION = {
    "layer_thickness_mm": 0.08,
    "base_thickness_mm": 1.0,
    "max_layers": 15,
    "square_size_mm": 10.0,
    "base_color": "#000000",
    "top_color": "#FFFFFF",
}
HEX_COLOR = re.compile(r"^#[0-9A-Fa-f]{6}$")
# How far a loaded filament's color may be from the calibrated one before we warn (RGB distance).
FILAMENT_COLOR_TOLERANCE = 60


def safe_name(name):
    """A name usable as a file name. The page applies the same rule (safeName in app.js)."""
    return re.sub(r"[^A-Za-z0-9._-]+", "_", (name or "").strip()).strip("._")[:60]


def safe_stem(filename):
    return safe_name(os.path.splitext(os.path.basename(filename or ""))[0]) or "printspots"


def parse_settings(values):
    settings = dict(DEFAULT_SETTINGS)
    for key, value in (values or {}).items():
        if key in FLOAT_SETTINGS:
            settings[key] = float(value)
        elif key in BOOL_SETTINGS:
            settings[key] = bool(value)
        elif key == "max_pixels":
            settings[key] = None if value in (None, "", 0) else int(value)
        else:
            raise ValueError(f"unknown setting: {key}")
    _native.Settings(**settings)  # Validates the values.
    return settings


def parse_calibration(values):
    calibration = dict(DEFAULT_CALIBRATION)
    for key, value in (values or {}).items():
        if key in ("layer_thickness_mm", "base_thickness_mm", "square_size_mm"):
            calibration[key] = float(value)
        elif key == "max_layers":
            calibration[key] = int(value)
        elif key in ("base_color", "top_color"):
            if not HEX_COLOR.match(str(value)):
                raise ValueError(f"{value!r} is not a #RRGGBB color")
            calibration[key] = str(value).upper()
        else:
            raise ValueError(f"unknown calibration setting: {key}")
    if not 1 <= calibration["max_layers"] <= 50:
        raise ValueError("Steps must be between 1 and 50.")
    if calibration["square_size_mm"] < 3:
        raise ValueError("Squares must be at least 3 mm.")
    return calibration


def base_notes(base_mm, first_layer_mm):
    """Warnings about how the base fits the slicer's first layer."""
    if first_layer_mm is None:
        return [
            "Could not read the plate's first layer height, so the base prints with the thin "
            "image layers. Check it matches before printing."
        ]
    if base_mm < first_layer_mm - 1e-6:
        return [
            f"The base ({base_mm:g} mm) is thinner than the plate's first layer "
            f"({first_layer_mm:g} mm), so the first image layers would print inside it. "
            f"Set Base thickness to at least {first_layer_mm:g} mm."
        ]
    return []


def _rgb(hex_color):
    return tuple(int(hex_color[i:i + 2], 16) for i in (1, 3, 5))


def filament_notes(base_color, top_color, loaded):
    """Warn when the plate's first two filaments do not look like the calibrated ones."""
    if loaded is None or (base_color is None and top_color is None):
        return []
    notes = []
    for slot, (role, expected) in enumerate((("base", base_color), ("top", top_color)), start=1):
        if expected is None:
            continue
        if len(loaded) < slot:
            notes.append(f"The palette needs a {role} filament in slot {slot}, but OrcaSlicer has only {len(loaded)}.")
            continue
        actual = loaded[slot - 1]
        distance = sum((a - b) ** 2 for a, b in zip(_rgb(expected), _rgb(actual))) ** 0.5
        if distance > FILAMENT_COLOR_TOLERANCE:
            notes.append(
                f"Filament {slot} in OrcaSlicer is {actual.upper()}, but the palette's {role} filament "
                f"is {expected}. Load the filaments the palette was calibrated with."
            )
    return notes


class Session:
    def __init__(
        self,
        post,
        output_dir,
        send_to_plate,
        first_layer_height=lambda: None,
        palette_dir=None,
        filament_colors=lambda: None,
        native=_native,
    ):
        self._post = post
        self._output_dir = output_dir
        self._send_to_plate = send_to_plate
        self._first_layer_height = first_layer_height
        self._palette_dir = palette_dir or os.path.join(output_dir, "palettes")
        self._filament_colors = filament_colors
        self._native = native
        self._lock = threading.Lock()
        self._image = None
        self._image_stem = "printspots"
        self._palette = native.Palette.uncalibrated(UNCALIBRATED_MAX_LAYERS)
        self._palette_name = None
        self._settings = dict(DEFAULT_SETTINGS)
        self._prediction = None
        self._output_path = None
        self._job = 0
        self._token = None
        self._thread = None

    # --- Entry points ------------------------------------------------------------------------

    def handle(self, message):
        kind = (message or {}).get("type")
        handler = getattr(self, f"_on_{kind}", None) if isinstance(kind, str) else None
        if handler is None:
            self._error(f"Unknown message type: {kind!r}")
            return
        try:
            handler(message)
        except Exception as error:  # Report everything; the page is the only place users look.
            self._error(str(error))

    def close(self):
        with self._lock:
            if self._token is not None:
                self._token.cancel()

    def join(self, timeout=None):
        """Wait for the current job. Used by tests."""
        thread = self._thread
        if thread is not None:
            thread.join(timeout)

    # --- Message handlers: generating a model ------------------------------------------------

    def _on_ready(self, _message):
        self._post({
            "type": "init",
            "defaults": self._settings,
            "calibration": DEFAULT_CALIBRATION,
            "can_send": sys.platform.startswith("linux") or sys.platform in ("darwin", "win32"),
        })
        self._post_palette()
        self._post_palettes()

    def _on_image(self, message):
        self._image = base64.b64decode(message["data"], validate=True)
        self._image_stem = safe_stem(message.get("name"))
        self._start_preview()

    def _on_settings(self, message):
        self._settings = parse_settings(message.get("values"))
        self._start_preview()

    def _on_create(self, message):
        prediction = self._prediction
        if prediction is None:
            raise ValueError("Wait for the preview before creating the model.")
        if self._palette_name is None and not message.get("confirm_uncalibrated"):
            # A model from guessed colors wastes a long print, so the user must confirm it.
            self._post({"type": "confirm_uncalibrated"})
            return
        path = os.path.join(self._output_dir, f"{self._image_stem}.3mf")
        # Read on the UI thread, where host calls are safe. Read now, not at preview time, so a
        # preset change made since then is respected.
        first_layer = self._first_layer_height()
        notes = filament_notes(self._palette.base_color, self._palette.top_color, self._filament_colors())
        self._start_job(lambda job, token: self._create(job, token, prediction, path, first_layer, notes))

    def _on_send(self, message):
        path = message.get("path") or self._output_path
        if path is None:
            raise ValueError("Create the model first.")
        if os.path.dirname(os.path.abspath(path)) != os.path.abspath(self._output_dir):
            raise ValueError("Only files PrintSpots created can be sent to the plate.")
        try:
            self._send_to_plate(path)
        except Exception as error:
            self._post({"type": "send_failed", "message": str(error), "path": path})
            return
        self._post({"type": "sent", "path": path})

    def _on_cancel(self, _message):
        self.close()

    # --- Message handlers: palettes ----------------------------------------------------------

    def _on_palette(self, message):
        """Import a palette file: use it and keep a copy in the library."""
        try:
            palette = self._native.Palette.parse(message["text"])
        except ValueError as error:
            raise ValueError(f"Could not import {os.path.basename(message.get('name') or 'the file')}: {error}") from None
        name = safe_stem(message.get("name") or "palette")
        palette.save(self._palette_path(name))
        self._use_palette(palette, name)

    def _on_palette_select(self, message):
        name = message.get("name")
        if not name:
            self._on_palette_reset(message)
            return
        path = self._palette_path(name)
        with open(path, encoding="utf-8") as file:
            self._use_palette(self._native.Palette.parse(file.read()), name)

    def _on_palette_reset(self, _message):
        self._palette = self._native.Palette.uncalibrated(UNCALIBRATED_MAX_LAYERS)
        self._palette_name = None
        self._post_palette()
        self._start_preview()

    def _on_palette_save(self, message):
        """Save a palette measured from the calibration photo, and use it."""
        name = safe_name(message.get("name"))
        if not name:
            raise ValueError("Name the palette before saving it.")
        palette = self._native.Palette.measured(
            [tuple(color) for color in message["colors"]],
            [int(layers) for layers in message["layer_counts"]],
            float(message["layer_thickness_mm"]),
            message.get("base_color"),
            message.get("top_color"),
        )
        palette.save(self._palette_path(name))
        self._use_palette(palette, name)

    def _use_palette(self, palette, name):
        self._palette = palette
        self._palette_name = name
        self._post_palette()
        self._post_palettes()
        self._start_preview()

    def _palette_path(self, name):
        if not name or safe_name(name) != name:
            raise ValueError(f"Invalid palette name: {name!r}")
        return os.path.join(self._palette_dir, name + PALETTE_SUFFIX)

    def _palette_names(self):
        try:
            entries = os.listdir(self._palette_dir)
        except FileNotFoundError:
            return []
        return sorted(entry[: -len(PALETTE_SUFFIX)] for entry in entries if entry.endswith(PALETTE_SUFFIX))

    # --- Message handlers: calibration print -------------------------------------------------

    def _on_calibration(self, message):
        calibration = parse_calibration(message.get("values"))
        path = os.path.join(self._output_dir, "calibration.3mf")
        first_layer = self._first_layer_height()
        self._start_job(lambda job, token: self._calibration(job, calibration, path, first_layer))

    # --- Jobs --------------------------------------------------------------------------------

    def _start_preview(self):
        if self._image is None:
            return
        image, palette, settings = self._image, self._palette, dict(self._settings)
        with self._lock:
            # The preview on screen no longer matches the inputs, so it must not be built.
            self._prediction = None
        self._start_job(lambda job, token: self._preview(job, token, image, palette, settings))

    def _start_job(self, work):
        with self._lock:
            if self._token is not None:
                self._token.cancel()
            self._job += 1
            job = self._job
            token = self._native.CancelToken()
            self._token = token
            self._output_path = None
        thread = threading.Thread(target=self._run, args=(job, token, work), daemon=True)
        self._thread = thread
        thread.start()

    def _run(self, job, token, work):
        cancelled = False
        try:
            work(job, token)
        except self._native.Cancelled:
            cancelled = True
        except Exception as error:
            if self._is_current(job):
                self._error(str(error))
        finally:
            if self._is_current(job):
                self._post({"type": "idle", "job": job, "cancelled": cancelled})

    def _is_current(self, job):
        with self._lock:
            return job == self._job

    def _progress(self, job):
        return lambda stage: self._post({"type": "progress", "job": job, "stage": stage})

    def _preview(self, job, token, image, palette, settings):
        native_settings = self._native.Settings(**settings)
        prediction = self._native.predict(image, palette, native_settings, self._progress(job), token)
        png = base64.b64encode(prediction.png()).decode("ascii")
        with self._lock:
            if job != self._job:
                return
            self._prediction = prediction
        width_mm, height_mm = prediction.size_mm
        self._post({
            "type": "preview",
            "job": job,
            "png": png,
            "width": prediction.width,
            "height": prediction.height,
            "size_mm": [round(width_mm, 2), round(height_mm, 2)],
        })

    def _create(self, job, token, prediction, path, first_layer, notes):
        os.makedirs(self._output_dir, exist_ok=True)
        parts = prediction.save_3mf(
            path, first_layer_height_mm=first_layer, progress=self._progress(job), cancel=token
        )
        with self._lock:
            if job != self._job:
                return
            self._output_path = path
        self._post({
            "type": "created",
            "job": job,
            "path": path,
            "parts": [{"name": name, "triangles": count} for name, count in parts],
            "layer_thickness_mm": round(prediction.layer_thickness_mm, 4),
            "first_layer_mm": first_layer,
            "notes": base_notes(prediction.base_thickness_mm, first_layer) + notes,
        })

    def _calibration(self, job, calibration, path, first_layer):
        os.makedirs(self._output_dir, exist_ok=True)
        settings = self._native.Settings(
            base_thickness_mm=calibration["base_thickness_mm"],
            layer_thickness_mm=calibration["layer_thickness_mm"],
        )
        self._native.save_calibration_3mf(
            path,
            settings,
            calibration["max_layers"],
            square_size_mm=calibration["square_size_mm"],
            first_layer_height_mm=first_layer,
            base_color=calibration["base_color"],
            top_color=calibration["top_color"],
        )
        if self._is_current(job):
            self._post({
                "type": "calibration_created",
                "job": job,
                "path": path,
                "notes": base_notes(calibration["base_thickness_mm"], first_layer),
            })

    # --- Replies -----------------------------------------------------------------------------

    def _post_palette(self):
        self._post({
            "type": "palette",
            "name": self._palette_name,
            "calibrated": self._palette_name is not None,
            "max_layers": self._palette.max_layers,
            "layer_thickness_mm": self._palette.layer_thickness_mm,
            "base_color": self._palette.base_color,
            "top_color": self._palette.top_color,
            "colors": [list(color) for color in self._palette.colors],
        })

    def _post_palettes(self):
        self._post({"type": "palettes", "names": self._palette_names(), "selected": self._palette_name})

    def _error(self, message):
        self._post({"type": "error", "message": message})
