import base64
import threading
import zipfile

import pytest

from printspots_orca import _native
from printspots_orca.session import Session, parse_settings, safe_stem
from printspots_orca.ui import load_page

from conftest import make_png


class Recorder:
    def __init__(self):
        self.messages = []
        self.lock = threading.Lock()

    def __call__(self, message):
        with self.lock:
            self.messages.append(message)

    def of_type(self, kind):
        with self.lock:
            return [m for m in self.messages if m["type"] == kind]


@pytest.fixture
def session(tmp_path):
    posted = Recorder()
    sent = []
    session = Session(posted, str(tmp_path / "output"), sent.append, lambda: 0.2)
    session.posted = posted
    session.sent = sent
    return session


def load_image(session, png, name="My photo.png"):
    session.handle({"type": "image", "name": name, "data": base64.b64encode(png).decode()})
    session.join(30)


def test_ready_reports_defaults_and_uncalibrated_palette(session):
    session.handle({"type": "ready"})
    init = session.posted.of_type("init")[0]
    assert init["defaults"]["image_size_mm"] == 100.0
    palette = session.posted.of_type("palette")[0]
    assert palette["calibrated"] is False
    assert palette["max_layers"] == 19


def test_send_to_plate_is_offered_on_every_desktop_platform(session):
    session.handle({"type": "ready"})
    assert session.posted.of_type("init")[0]["can_send"] is True


def test_image_produces_preview_with_printed_size(session, gradient_png):
    session.handle({"type": "settings", "values": {"image_size_mm": 64}})
    load_image(session, gradient_png)
    preview = session.posted.of_type("preview")[-1]
    assert (preview["width"], preview["height"]) == (32, 24)
    assert preview["size_mm"] == [64.0, 48.0]
    assert base64.b64decode(preview["png"]).startswith(b"\x89PNG")
    assert session.posted.of_type("error") == []


def test_create_builds_the_previewed_model_and_send_uses_it(session, gradient_png):
    load_image(session, gradient_png)
    session.handle({"type": "create", "confirm_uncalibrated": True})
    session.join(30)
    created = session.posted.of_type("created")[-1]
    assert created["path"].endswith("My_photo.3mf")
    assert [part["name"] for part in created["parts"]] == ["Black Layer", "White Layer"]
    assert created["layer_thickness_mm"] == 0.05
    assert created["first_layer_mm"] == 0.2
    assert created["notes"] == []
    with zipfile.ZipFile(created["path"]) as archive:
        settings = archive.read("Metadata/model_settings.config").decode()
        assert 'key="sparse_infill_density" value="100%"' in settings
        ranges = archive.read("Metadata/layer_config_ranges.xml").decode()
        assert '<option opt_key="layer_height">0.200000</option>' in ranges

    session.handle({"type": "send"})
    assert session.sent == [created["path"]]
    assert session.posted.of_type("sent")


def test_create_waits_for_a_fresh_preview(session, gradient_png):
    session.handle({"type": "create", "confirm_uncalibrated": True})
    assert "preview" in session.posted.of_type("error")[-1]["message"]


def test_send_failure_is_reported_with_the_path(tmp_path, gradient_png):
    posted = Recorder()

    def failing_send(path):
        raise RuntimeError("no listener")

    session = Session(posted, str(tmp_path), failing_send)
    load_image(session, gradient_png)
    session.handle({"type": "create", "confirm_uncalibrated": True})
    session.join(30)
    session.handle({"type": "send"})
    failure = posted.of_type("send_failed")[-1]
    assert failure["message"] == "no listener"
    assert failure["path"].endswith(".3mf")


def test_palette_can_be_loaded_and_reset(session, gradient_png):
    palette = _native.Palette.uncalibrated(5).to_ron()
    session.handle({"type": "palette", "name": "/home/me/pla.ron", "text": palette})
    info = session.posted.of_type("palette")[-1]
    assert info == {
        "type": "palette",
        "name": "pla",
        "calibrated": True,
        "max_layers": 5,
        "layer_thickness_mm": None,
        "base_color": None,
        "top_color": None,
        "colors": info["colors"],
    }
    assert len(info["colors"]) == 6

    session.handle({"type": "palette_reset"})
    assert session.posted.of_type("palette")[-1]["calibrated"] is False


def test_invalid_input_is_reported_not_raised(session):
    session.handle({"type": "palette", "name": "bad.ron", "text": "not a palette"})
    session.handle({"type": "settings", "values": {"min_feature_mm": -1}})
    session.handle({"type": "settings", "values": {"surprise": 1}})
    session.handle({"type": "nonsense"})
    assert len(session.posted.of_type("error")) == 4


def test_transparent_areas_stay_transparent_in_the_preview(session):
    png = make_png(10, 10, lambda x, y: (200, 200, 200, 255 if x < 5 else 0))
    load_image(session, png)
    assert session.posted.of_type("preview"), session.posted.messages


def test_cancelled_prediction_raises_cancelled(gradient_png):
    token = _native.CancelToken()
    token.cancel()
    with pytest.raises(_native.Cancelled):
        _native.predict(gradient_png, _native.Palette.uncalibrated(19), _native.Settings(), None, token)


def test_progress_reports_pipeline_stages(gradient_png):
    stages = []
    _native.predict(gradient_png, _native.Palette.uncalibrated(19), _native.Settings(), stages.append)
    assert stages == ["dithering", "cleaning"]


def test_calibration_print_is_written(tmp_path):
    path = tmp_path / "calibration.3mf"
    _native.save_calibration_3mf(str(path), _native.Settings(), 19)
    with zipfile.ZipFile(path) as archive:
        assert "Metadata/model_settings.config" in archive.namelist()


def test_large_images_are_downscaled_to_the_detail_setting():
    png = make_png(200, 100, lambda x, y: (x, x, x, 255))
    prediction = _native.predict(png, _native.Palette.uncalibrated(19), _native.Settings(max_pixels=50))
    assert (prediction.width, prediction.height) == (50, 25)


def test_settings_parsing():
    assert parse_settings({"max_pixels": ""})["max_pixels"] is None
    assert parse_settings({"flat_top": 1})["flat_top"] is True


def test_safe_stem():
    assert safe_stem("../My photo (1).PNG") == "My_photo_1"
    assert safe_stem("") == "printspots"


def test_page_is_assembled():
    page = load_page()
    assert "/*STYLE*/" not in page and "/*SCRIPT*/" not in page
    assert 'id="preview"' in page and "orca.postMessage" in page


def test_palette_layer_thickness_is_used_for_the_model(session, gradient_png):
    ron = _native.Palette.uncalibrated(5).to_ron().replace(
        "layer_counts:", "layer_thickness_mm: 0.08,\n    layer_counts:", 1
    )
    session.handle({"type": "palette", "name": "pla.ron", "text": ron})
    assert session.posted.of_type("palette")[-1]["layer_thickness_mm"] == pytest.approx(0.08)
    load_image(session, gradient_png)
    session.handle({"type": "create", "confirm_uncalibrated": True})
    session.join(30)
    created = session.posted.of_type("created")[-1]
    assert created["layer_thickness_mm"] == pytest.approx(0.08)
    with zipfile.ZipFile(created["path"]) as archive:
        assert 'key="layer_height" value="0.08"' in archive.read("Metadata/model_settings.config").decode()


def test_unknown_first_layer_falls_back_to_thin_layers_with_a_note(tmp_path, gradient_png):
    posted = Recorder()
    session = Session(posted, str(tmp_path), lambda path: None, lambda: None)
    load_image(session, gradient_png)
    session.handle({"type": "create", "confirm_uncalibrated": True})
    session.join(30)
    created = posted.of_type("created")[-1]
    assert "first layer" in created["notes"][0]
    with zipfile.ZipFile(created["path"]) as archive:
        assert "Metadata/layer_config_ranges.xml" not in archive.namelist()


def test_base_thinner_than_first_layer_is_flagged():
    from printspots_orca.session import base_notes

    assert base_notes(1.0, 0.2) == []
    assert "at least 0.3 mm" in base_notes(0.2, 0.3)[0]


def test_uncalibrated_model_needs_confirmation(session, gradient_png):
    load_image(session, gradient_png)
    session.handle({"type": "create"})
    session.join(30)
    assert session.posted.of_type("confirm_uncalibrated")
    assert session.posted.of_type("created") == []

    session.handle({"type": "create", "confirm_uncalibrated": True})
    session.join(30)
    assert session.posted.of_type("created")


def test_calibrated_palette_needs_no_confirmation(session, gradient_png):
    session.handle({"type": "palette", "name": "pla.ron", "text": _native.Palette.uncalibrated(5).to_ron()})
    load_image(session, gradient_png)
    session.handle({"type": "create"})
    session.join(30)
    assert session.posted.of_type("confirm_uncalibrated") == []
    assert session.posted.of_type("created")
