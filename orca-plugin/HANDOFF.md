# OrcaSlicer plugin handoff

Context for continuing this work in a new session, for example on macOS or Windows.

## Decisions

- The plugin is a Python wheel containing a small PyO3 extension over `printspots-core`. It does not wrap the CLI.
- Version 1 is grayscale only, with calibration and generation with a WYSIWYG preview.
- Color stays out of the plugin for now. Its calibration still needs work on real hardware.
- Upstream OrcaSlicer patches must not block us. If automatic loading fails on a platform, show the `out.3mf` path and ask the user to import it.

## Current state

- `crates/core/src/grayscale/pipeline.rs` is the shared grayscale pipeline for the CLI, GUI and plugin.
- `export_to_3mf` writes `Metadata/model_settings.config`, so each part keeps its filament number.
- `orca-plugin/` is the real plugin (crate `printspots-orca`, Python package `printspots_orca`), part of the main Cargo workspace. The spike that proved the approach was removed; it is in git history.
  - `src/lib.rs`: the native API. `predict()` returns a `Prediction` that carries its palette and settings, and the 3MF is only built from it (`Prediction.save_3mf`), so the model always matches the preview.
  - `python/printspots_orca/session.py`: state and the page message protocol, testable without OrcaSlicer. `capability.py` is the thin OrcaSlicer adapter.
  - `python/printspots_orca/ui/`: the page (HTML, CSS, JS), inlined into one string at runtime.
  - `python/printspots_orca/plate_loader.py`: **Send to plate** for Linux and macOS.
- UI: a window opened from **File > Plugins**, not a main-window tab, because the OrcaCloud upload form does not list the Pages plugin type. Original and print preview are side by side; the preview is the image after small features are removed, as printed.
- Print settings travel in the 3MF as per-object overrides, so the user's presets are never changed: `layer_height` (the image layer thickness), `sparse_infill_density` 100%, and a height range (`Metadata/layer_config_ranges.xml`) that prints the base with thick layers. The base layer height is computed from the plate's first layer height, read with `orca.host.preset_bundle().full_config_value("initial_layer_print_height")` when the model is created, so the base ends exactly where the image layers start.
- `ColorPalette.layer_thickness_mm` (optional) records the calibration print's layer thickness. When present it overrides the entered value everywhere (CLI, GUI, plugin). Older palettes lack it; the GUI does not write it yet.
- Calibration (the **Calibrate filaments** tab): creates the stepped calibration print with the chosen layer thickness, steps and filament colors (and the same 3MF settings as a model), then turns a photo of it into a palette: rotate/flip, white balance, a draggable grid, per-square sampling of the middle half, auto-pick with "stop when the color stops changing". It works for any two filaments; the image is matched to the palette by brightness (`dither_to_palette`). Palettes are saved with layer thickness and filament colors to `<OrcaSlicer data dir>/printspots/palettes/` (stable across plugin versions) and picked from a dropdown. Creating a model warns when the plate's filament 1/2 colors differ from the palette's.
- Palettes: uncalibrated by default, or a `.ron` palette from the PrintSpots CLI/GUI loaded from a file. Calibration inside the plugin is the next step.

Verified on Linux x86_64 and macOS arm64 with an OrcaSlicer nightly (using the spike): the wheel installs, the native module loads (unsigned on macOS, no Gatekeeper issue), the HTML file picker works, generation works, and **Send to plate** loads the model. The real plugin has only been tested with `pytest` on Linux and macOS so far. On Windows x64 it installs, loads and opens in OrcaSlicer 2.5.3, and Send to plate from the plugin is verified (see "Windows status").

## Building and testing

```bash
uvx --python 3.12 maturin build --release --out orca-plugin/dist -m orca-plugin/Cargo.toml
uv run --no-project --python 3.12 --with pytest --with orca-plugin/dist/*.whl python -m pytest orca-plugin/tests -q
```

On Windows, build without the stable ABI (see "Windows status"), and give `uv run` the wheel path explicitly:

```powershell
uvx --python 3.12 maturin build --release --no-default-features -i (uv python find 3.12) --out orca-plugin/dist -m orca-plugin/Cargo.toml
```

In OrcaSlicer, use **Plugins > Install local plugin** and select the wheel. If the dialog says "No plugins match", clear its search box, because the file path was used as the filter. Run **PrintSpots** from **File > Plugins** (nightly), or from the play button on its capability row in the Plugins dialog (2.5.3 stable).

After changing the plugin, reinstall it and restart OrcaSlicer, because native modules stay loaded in the process. The build stamps the native module with a fingerprint of the Python files (`build.rs`, `version.py`); if they differ at startup, the plugin asks for a restart instead of failing halfway.

**Rule: `execute()` must not import modules or touch the filesystem beyond plain reads in the plugin folder.** OrcaSlicer runs it on a worker thread, where any blocked access, even the `.pyc` cache write of a first-time standard-library import, queues a permission dialog, and the hidden dialogs freeze the window. `importlib.resources` did this. `tests/test_capability.py` fails if opening the window imports anything. Reinstalling a plugin resets its permissions, so this can appear only on a fresh install.

CI: `.github/workflows/orca-plugin.yml` runs the tests, builds wheels for Linux x86_64/arm64, macOS universal and Windows x64/arm64, and uploads them with OrcaCloud file names (`scripts/hub_wheel_names.py`).

## Windows status

Tested on Windows 11 x64 (a VM without OpenGL) with **OrcaSlicer 2.5.3 stable from the Microsoft Store**, built with Rust stable (MSVC), Visual Studio Build Tools and uv's Python 3.12.

### Done

- [x] `cargo test -p printspots-core` passes.
- [x] `pytest` passes against the Windows wheel (50 tests, including the Windows-only ones below).
- [x] **Plugins > Install local plugin** accepts the wheel, with a `cp312-cp312-win_amd64` tag as well as `cp312-abi3`.
- [x] **The abi3 wheel does not load.** It links `python3.dll`, the stable-ABI forwarder, but OrcaSlicer's bundled Python ships only `python312.dll`. OrcaSlicer then logs only "Failed to import module:" with an empty reason, writes no Python log, and leaves the Plugins dialog on "Loading". Fix: Windows builds turn off the `abi3` cargo feature (on by default), so they link `python312.dll` (see "Building and testing" and the CI matrix). On Windows, `tests/test_packaging.py` fails if the module imports `python3.dll`. pytest alone does not catch this, because uv's Python has `python3.dll`.
- [x] The other DLL dependencies are the system CRT and `vcruntime140.dll`, which OrcaSlicer ships next to its Python. No static CRT is needed.
- [x] Defender and SmartScreen did not block the unsigned `.pyd`.
- [x] The fingerprint check passes. `build.rs` hashes the files on disk and writes `_build.py` in the same build, so CRLF checkouts from `autocrlf` cannot cause a mismatch.
- [x] Activation asks for one permission, "create a thread" (from `request_permissions(threading=True)`), and then loads: one capability registered.
- [x] **Opening the window**: OrcaSlicer 2.5.3 stable has no **File > Plugins** menu. Run the plugin from the Plugins dialog (main menu > **Plugins**): expand the plugin row and press the play button on the **PrintSpots** capability row. The window opens without freezing and without further permission prompts.
- [x] **Inside the plugin window**: picking an image (done by hand; automation cannot drive the WebView2 file picker), the preview, and **Create model** writing `vlnky.3mf` to the plugin's output folder all work.
- [x] **Send to plate from the plugin**: **Calibrate filaments > Create calibration print > Send to plate** loaded the calibration print into the plate, with Black Layer on filament 1, White Layer on filament 2 and the height range. `session.py` had turned Send to plate on only for Linux and macOS. It is now on for Windows too (`can_send`, tested in `test_session.py`).
- [x] **Send to plate from another process** (`plate_loader._send_win`):
  - Test: `Prediction.save_3mf` wrote a 3MF to a folder whose name has a space and Czech characters. A separate Python process then called `_send_win`, with `os.getpid` patched to OrcaSlicer's PID.
  - Result: OrcaSlicer loaded it into the open project as one object, with "Black Layer" on filament 1, "White Layer" on filament 2, the "Layers" height range and the per-object settings.
  - Script: `send_external.py` in the session scratchpad, not in the repo. It creates the 3MF with the native module and calls the plugin's sender.

### How the Windows sender works

It follows OrcaSlicer's own code:

- Sender (`InstanceCheck.cpp`, `EnumWindowsProc` and `send_message`): it finds a window of class `wxWindowNR` with the window properties `Instance_Hash_Minor`/`Instance_Hash_Major` (the low and high 32 bits of `std::hash("<exe>|<data_dir>")`). Then it calls `SendMessage(WM_COPYDATA)` with `dwData = 1`, `lpData` the message as NUL-terminated UTF-16, and `cbData` its size in bytes including the NUL. `SetProp` is called on the main frame in `GUI_App::post_init`.
- Receiver (`GUI_App.cpp`, `MSWRegisterMessageHandler(WM_COPYDATA, ...)` for every wx window): it checks `dwData == 1`, reads `lpData` up to the NUL, converts it to UTF-8 and calls `handle_message`. That unescapes the list, skips the first entry, keeps the arguments that exist on disk, and posts `EVT_LOAD_MODEL_OTHER_INSTANCE`.
- We cannot reproduce the hash. Instead, `_send_win` takes the top-level window of our own process (`GetWindowThreadProcessId == os.getpid()`) that has that class and both properties. It sends with `SendMessageTimeoutW` (`SMTO_ABORTIFHUNG`, 5 s). `_on_message` runs on the UI thread, which owns the window, so the call goes straight to the window procedure.
- With single instance off (the default here), every OrcaSlicer process has its own main window with these properties. The PID filter keeps the model from going to another window.
- `tests/test_plate_loader.py` registers a real `wxWindowNR` window in the test process and decodes `WM_COPYDATA` the way OrcaSlicer does.

### Still open on Windows

- [ ] **Updating the plugin while it is loaded fails on Windows.** OrcaSlicer's installer tries to move the old plugin folder aside ("Failed to back up existing plugin ...: Access is denied"), and Windows locks the loaded `_native` DLL, so the plugin row then shows "Error". Updating works after a restart, before the plugin is activated: reinstall, then activate. This probably affects OrcaCloud updates too, so the fingerprint check in `version.py` never runs on Windows. Possible fixes are upstream (stage the update and apply it at the next start) or on our side (load the native module from a copy with a versioned file name). Check how the OrcaCloud update path behaves first.
- [ ] After a failed overwrite, OrcaSlicer auto-loaded the other installed copy of the same package on the next start. Keep only one copy of the plugin installed when testing.
- [ ] Send to plate from the **Create** tab after **Create model**. It is the same code path as the calibration print, which works.
- [ ] When the file goes to an empty project, OrcaSlicer imports only the geometry ("3MF project config not loaded, importing geometry only") and names the project after the file. Check whether the per-object overrides (layer height, 100% infill, height range) survive this or only the height range does.
- [ ] `.ron` palette import, calibration (photo to palette, the draggable grid) and the palette folder (`%APPDATA%\OrcaSlicer\printspots\palettes\`, kept across reinstalls).
- [ ] Slicing, and reading the first layer height through the host API. This VM has no OpenGL, so OrcaSlicer cannot show the 3D view.
- [ ] Send to plate while the main window is busy (mid-slice).
- [ ] CI: run the workflow and smoke-test the CI-built x64 wheel. The arm64 wheel builds in CI but is untested.

## How plate loading works

The plugin API cannot add models. OrcaSlicer does accept an "open these files" message from a second OrcaSlicer process, and the plugin sends that same message to its own process.

- The sender and receiver are in `src/slic3r/GUI/InstanceCheck.cpp` in the OrcaSlicer repository. Read the macOS sender (`send_message_mac`) and its Objective-C counterpart before implementing.
- The message is a C-style escaped list, for example `"printspots";"/path/out.3mf"`. The receiver skips the first entry.
- On Linux it is the D-Bus method `AnotherInstance`. Windows finds the main window and sends it a message.
- On macOS it is the distributed notification `OtherOrcaSlicerInstanceMessage<hash>` with the message under the `data` key of `userInfo`. `<hash>` is `std::hash` of the executable path, which Python cannot reproduce, so the plugin reads it from the `<data_dir>/cache/<hash>.lock` file the first instance keeps open (found via `F_GETPATH` on the process's descriptors). It posts with `ctypes` over the Objective-C runtime; the posting process does receive its own notification. A second instance (`single_instance` off) holds no lock and falls back to manual import.
- This is an internal mechanism and can change in any OrcaSlicer release, so manual import must remain available.

## Packaging notes

- OrcaSlicer embeds Python 3.12. Wheel tags must start with `cp312`, because its install check requires the tag to start with the running ABI. Linux and macOS wheels are `cp312-abi3-<platform>`. Windows wheels are `cp312-cp312-win_*`, because the bundled Python has no `python3.dll`.
- Portable Linux wheels: `uvx --python 3.12 --with ziglang maturin build --release --zig --compatibility manylinux_2_28 --out dist`
- OrcaCloud expects OS suffixes in filenames: `macosx_arm64`, `macosx_x86_64`, `macosx_universal`, `linux_x86_64`, `linux_arm64`, `win_x86_64`, `win_arm64`. CI must rename the standard wheel names. OrcaSlicer rebuilds the proper name from the wheel's metadata when installing.

## Still unverified

- Slicing with the height range: verified on Linux (thick base layers, then the image layers).
- Reading the first layer height through the host API: verified on Linux.
- Windows: see "Still open on Windows".
- macOS x86_64 / universal wheels, and the CI workflow as a whole (it has not run yet).
- Flatpak: whether `dbus-send` is available in the sandbox.
- Stable OrcaSlicer: 2.5.3 (Windows, Microsoft Store) supports plugins but has no **File > Plugins** menu. Not checked on Linux or macOS stable.
- The 3MF assigns filament numbers but no colors. The plugin should compare the loaded filament slots with the calibrated filaments and warn on a mismatch.
