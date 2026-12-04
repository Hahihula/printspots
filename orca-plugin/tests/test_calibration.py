import zipfile

import pytest

from printspots_orca import _native
from printspots_orca.session import Session, filament_notes, parse_calibration, safe_name

from test_session import Recorder, load_image


@pytest.fixture
def session(tmp_path):
    posted = Recorder()
    sent = []
    session = Session(
        posted,
        str(tmp_path / "output"),
        sent.append,
        lambda: 0.2,
        palette_dir=str(tmp_path / "palettes"),
        filament_colors=lambda: ["#000000", "#FFFFFF"],
    )
    session.posted = posted
    session.sent = sent
    return session


RED_ON_WHITE = {
    "type": "palette_save",
    "name": "Red / white PLA 1.75",
    "colors": [[150, 0, 0], [200, 90, 90], [240, 190, 190]],
    "layer_counts": [0, 1, 2],
    "layer_thickness_mm": 0.08,
    "base_color": "#aa0000",
    "top_color": "#ffffff",
}


def test_calibration_print_uses_the_filament_colors_and_settings(session):
    session.handle({"type": "calibration", "values": {"max_layers": 9, "base_color": "#aa0000"}})
    session.join(30)
    created = session.posted.of_type("calibration_created")[-1]
    with zipfile.ZipFile(created["path"]) as archive:
        model = archive.read("3D/model.model").decode()
        settings = archive.read("Metadata/model_settings.config").decode()
        ranges = archive.read("Metadata/layer_config_ranges.xml").decode()
    assert 'displaycolor="#AA0000"' in model
    assert 'key="layer_height" value="0.08"' in settings
    assert 'opt_key="layer_height"' in ranges
    assert created["notes"] == []

    session.handle({"type": "send", "path": created["path"]})
    assert session.sent == [created["path"]]


def test_only_printspots_files_can_be_sent(session, tmp_path):
    session.handle({"type": "send", "path": str(tmp_path / "elsewhere.3mf")})
    assert "PrintSpots" in session.posted.of_type("error")[-1]["message"]
    assert session.sent == []


def test_saved_palette_is_listed_selected_and_reloadable(session, tmp_path):
    session.handle(RED_ON_WHITE)
    palette = session.posted.of_type("palette")[-1]
    assert palette["name"] == "Red_white_PLA_1.75"
    assert palette["layer_thickness_mm"] == pytest.approx(0.08)
    assert (palette["base_color"], palette["top_color"]) == ("#AA0000", "#FFFFFF")
    assert session.posted.of_type("palettes")[-1] == {
        "type": "palettes",
        "names": ["Red_white_PLA_1.75"],
        "selected": "Red_white_PLA_1.75",
    }
    assert (tmp_path / "palettes" / "Red_white_PLA_1.75.ron").exists()

    session.handle({"type": "palette_select", "name": ""})
    assert session.posted.of_type("palette")[-1]["calibrated"] is False
    session.handle({"type": "palette_select", "name": "Red_white_PLA_1.75"})
    assert session.posted.of_type("palette")[-1]["colors"][0] == [150, 0, 0]


def test_model_from_a_colored_palette_warns_about_mismatched_filaments(session, gradient_png):
    session.handle(RED_ON_WHITE)
    load_image(session, gradient_png)
    session.handle({"type": "create"})
    session.join(30)
    created = session.posted.of_type("created")[-1]
    assert any("Filament 1" in note and "#AA0000" in note for note in created["notes"])
    assert not any("Filament 2" in note for note in created["notes"])
    with zipfile.ZipFile(created["path"]) as archive:
        assert 'displaycolor="#AA0000"' in archive.read("3D/model.model").decode()


def test_imported_palettes_are_kept_in_the_library(session, tmp_path):
    session.handle({"type": "palette", "name": "/x/my pla.ron", "text": _native.Palette.uncalibrated(3).to_ron()})
    assert (tmp_path / "palettes" / "my_pla.ron").exists()
    assert session.posted.of_type("palettes")[-1]["selected"] == "my_pla"


def test_bad_palette_and_calibration_input_is_reported(session):
    session.handle({**RED_ON_WHITE, "name": "  "})
    session.handle({**RED_ON_WHITE, "layer_counts": [0, 1, 1]})
    session.handle({**RED_ON_WHITE, "base_color": "red"})
    session.handle({"type": "palette_select", "name": "../../etc/passwd"})
    session.handle({"type": "calibration", "values": {"max_layers": 0}})
    session.handle({"type": "calibration", "values": {"top_color": "white"}})
    assert len(session.posted.of_type("error")) == 6


def test_filament_notes():
    assert filament_notes("#000000", "#FFFFFF", ["#050505", "#FAFAFA"]) == []
    assert filament_notes("#000000", "#FFFFFF", None) == []
    assert filament_notes(None, None, ["#FF0000"]) == []
    assert "only 1" in filament_notes("#000000", "#FFFFFF", ["#000000"])[0]
    notes = filament_notes("#000000", "#FFFFFF", ["#FFFFFF", "#000000"])
    assert len(notes) == 2


def test_calibration_defaults_and_names():
    assert parse_calibration({})["max_layers"] == 15
    assert parse_calibration({"base_color": "#abcdef"})["base_color"] == "#ABCDEF"
    assert safe_name(" PLA 1.75 / matte ") == "PLA_1.75_matte"


def test_importing_a_3mf_as_a_palette_explains_the_mistake(session):
    session.handle({"type": "palette", "name": "calibration.3mf", "text": "PK\x03\x04[Content_Types].xml"})
    message = session.posted.of_type("error")[-1]["message"]
    assert message.startswith("Could not import calibration.3mf:")
    assert "not a palette" in message
