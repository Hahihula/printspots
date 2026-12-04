//! Python bindings used by the PrintSpots OrcaSlicer plugin.
//!
//! The model is always built from a [`Prediction`], which carries its own palette and settings, so
//! the 3MF matches the preview the user saw.

use std::io::Cursor;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use image::{DynamicImage, GrayImage, ImageFormat, RgbImage};
use printspots_core::common::export_to_3mf;
use printspots_core::config::{PrintConfig, PrintingConstraints};
use printspots_core::grayscale::calibration::generate_calibration_objects;
use printspots_core::grayscale::pipeline::{self, Control, ModelOptions, PipelineError, Stage};
use printspots_core::grayscale::{apply_filament_colors, ColorPalette};
use pyo3::create_exception;
use pyo3::exceptions::{PyException, PyRuntimeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::PyBytes;

create_exception!(_native, Cancelled, PyException, "The operation was cancelled.");

fn to_py_err(error: PipelineError) -> PyErr {
    match error {
        PipelineError::Cancelled => Cancelled::new_err(error.to_string()),
        PipelineError::EmptyImage
        | PipelineError::InvalidPalette(_)
        | PipelineError::InvalidConfig(_)
        | PipelineError::MaskSizeMismatch => PyValueError::new_err(error.to_string()),
    }
}

fn stage_name(stage: Stage) -> &'static str {
    match stage {
        Stage::Dithering => "dithering",
        Stage::CleaningFeatures => "cleaning",
        Stage::BuildingMesh => "meshing",
        Stage::AddingPads => "pads",
    }
}

/// Run `work` without the GIL, reporting stages to an optional Python callable.
fn run_detached<T: Send>(
    py: Python<'_>,
    progress: Option<Py<PyAny>>,
    cancel: Option<&CancelToken>,
    work: impl FnOnce(Control<'_>) -> Result<T, PipelineError> + Send,
) -> PyResult<T> {
    let cancel = cancel.map(|token| token.flag.clone());
    py.detach(|| {
        // Progress callbacks are best effort; an exception in one must not abort generation.
        let report = |stage: Stage| {
            if let Some(callback) = &progress {
                Python::attach(|py| {
                    if let Err(error) = callback.call1(py, (stage_name(stage),)) {
                        error.print(py);
                    }
                });
            }
        };
        let control = Control {
            progress: Some(&report),
            cancel: cancel.as_deref(),
        };
        work(control)
    })
    .map_err(to_py_err)
}

#[pyclass(frozen)]
struct CancelToken {
    flag: Arc<AtomicBool>,
}

#[pymethods]
impl CancelToken {
    #[new]
    fn new() -> Self {
        Self { flag: Arc::new(AtomicBool::new(false)) }
    }

    fn cancel(&self) {
        self.flag.store(true, Ordering::Relaxed);
    }

    #[getter]
    fn cancelled(&self) -> bool {
        self.flag.load(Ordering::Relaxed)
    }
}

#[pyclass(frozen)]
#[derive(Clone)]
struct Palette {
    inner: ColorPalette,
}

#[pymethods]
impl Palette {
    /// Parse a palette saved by the PrintSpots CLI or GUI (RON, or the legacy formats).
    #[staticmethod]
    fn parse(text: &str) -> PyResult<Self> {
        let inner = ColorPalette::parse(text).map_err(|e| PyValueError::new_err(e.to_string()))?;
        if inner.colors.is_empty() || inner.colors.len() != inner.layer_counts.len() {
            return Err(PyValueError::new_err("the palette must have one layer count per color"));
        }
        Ok(Self { inner })
    }

    /// An evenly spaced palette for use before the user has calibrated their filaments.
    #[staticmethod]
    fn uncalibrated(max_layers: u32) -> PyResult<Self> {
        if max_layers == 0 {
            return Err(PyValueError::new_err("max_layers must be at least 1"));
        }
        Ok(Self { inner: ColorPalette::fake(max_layers) })
    }

    fn to_ron(&self) -> PyResult<String> {
        self.inner.to_ron().map_err(|e| PyRuntimeError::new_err(e.to_string()))
    }

    #[getter]
    fn colors(&self) -> Vec<(u8, u8, u8)> {
        self.inner.colors.iter().map(|c| (c[0], c[1], c[2])).collect()
    }

    #[getter]
    fn layer_counts(&self) -> Vec<u32> {
        self.inner.layer_counts.clone()
    }

    #[getter]
    fn max_layers(&self) -> u32 {
        self.inner.layer_counts.iter().copied().max().unwrap_or(0)
    }

    /// Layer thickness of the calibration print, when the palette records it.
    #[getter]
    fn layer_thickness_mm(&self) -> Option<f32> {
        self.inner.layer_thickness_mm
    }

    #[getter]
    fn base_color(&self) -> Option<String> {
        self.inner.base_color.clone()
    }

    #[getter]
    fn top_color(&self) -> Option<String> {
        self.inner.top_color.clone()
    }

    /// A palette measured from a photo of the calibration print: the color of each square and
    /// the number of top layers it was printed with.
    #[staticmethod]
    #[pyo3(signature = (colors, layer_counts, layer_thickness_mm, base_color = None, top_color = None))]
    fn measured(
        colors: Vec<(u8, u8, u8)>,
        layer_counts: Vec<u32>,
        layer_thickness_mm: f32,
        base_color: Option<String>,
        top_color: Option<String>,
    ) -> PyResult<Self> {
        if colors.is_empty() || colors.len() != layer_counts.len() {
            return Err(PyValueError::new_err("pick at least one square, with one layer count per color"));
        }
        if !(layer_thickness_mm.is_finite() && layer_thickness_mm > 0.0) {
            return Err(PyValueError::new_err("layer_thickness_mm must be above 0"));
        }
        for color in [&base_color, &top_color].into_iter().flatten() {
            if !is_hex_color(color) {
                return Err(PyValueError::new_err(format!("{color:?} is not a #RRGGBB color")));
            }
        }
        let mut entries: Vec<_> = layer_counts.into_iter().zip(colors).collect();
        entries.sort_by_key(|(layers, _)| *layers);
        if entries.windows(2).any(|pair| pair[0].0 == pair[1].0) {
            return Err(PyValueError::new_err("each layer count can only appear once"));
        }
        Ok(Self {
            inner: ColorPalette {
                colors: entries.iter().map(|(_, (r, g, b))| image::Rgb([*r, *g, *b])).collect(),
                layer_counts: entries.iter().map(|(layers, _)| *layers).collect(),
                layer_thickness_mm: Some(layer_thickness_mm),
                base_color: base_color.map(|c| c.to_ascii_uppercase()),
                top_color: top_color.map(|c| c.to_ascii_uppercase()),
            },
        })
    }

    /// Write the palette as RON, creating the folder if needed.
    fn save(&self, py: Python<'_>, path: String) -> PyResult<()> {
        py.detach(|| {
            if let Some(parent) = std::path::Path::new(&path).parent() {
                std::fs::create_dir_all(parent)?;
            }
            self.inner.save_to_file(&path)
        })
        .map_err(|e| PyRuntimeError::new_err(format!("could not save {path}: {e}")))
    }
}

fn is_hex_color(text: &str) -> bool {
    text.len() == 7 && text.starts_with('#') && text[1..].chars().all(|c| c.is_ascii_hexdigit())
}

#[pyclass(frozen)]
#[derive(Clone)]
struct Settings {
    /// Size of the image's larger side, in mm.
    #[pyo3(get)]
    image_size_mm: f32,
    #[pyo3(get)]
    base_thickness_mm: f32,
    #[pyo3(get)]
    layer_thickness_mm: f32,
    #[pyo3(get)]
    min_feature_mm: f32,
    #[pyo3(get)]
    flat_top: bool,
    #[pyo3(get)]
    add_pads: bool,
    /// Downscale the image so its larger side has at most this many pixels.
    #[pyo3(get)]
    max_pixels: Option<u32>,
}

#[pymethods]
impl Settings {
    #[new]
    #[pyo3(signature = (
        image_size_mm = 100.0,
        base_thickness_mm = 1.0,
        layer_thickness_mm = 0.05,
        min_feature_mm = 0.8,
        flat_top = false,
        add_pads = false,
        max_pixels = None,
    ))]
    fn new(
        image_size_mm: f32,
        base_thickness_mm: f32,
        layer_thickness_mm: f32,
        min_feature_mm: f32,
        flat_top: bool,
        add_pads: bool,
        max_pixels: Option<u32>,
    ) -> PyResult<Self> {
        if !(min_feature_mm.is_finite() && min_feature_mm >= 0.0) {
            return Err(PyValueError::new_err("min_feature_mm cannot be negative"));
        }
        if max_pixels == Some(0) {
            return Err(PyValueError::new_err("max_pixels must be at least 1"));
        }
        Ok(Self {
            image_size_mm,
            base_thickness_mm,
            layer_thickness_mm,
            min_feature_mm,
            flat_top,
            add_pads,
            max_pixels,
        })
    }
}

impl Settings {
    fn config(&self, max_layers: u32) -> PrintConfig {
        PrintConfig {
            base_thickness: self.base_thickness_mm,
            layer_thickness: self.layer_thickness_mm,
            image_size_mm: self.image_size_mm,
            max_layers: max_layers as f32,
        }
    }

    fn constraints(&self) -> PrintingConstraints {
        PrintingConstraints {
            min_feature_size_mm: self.min_feature_mm,
            ..PrintingConstraints::default()
        }
    }

    fn options(&self, first_layer_height_mm: Option<f32>) -> ModelOptions {
        ModelOptions { flat_top: self.flat_top, add_pads: self.add_pads, first_layer_height_mm }
    }
}

/// The image exactly as it will be printed. Build the model from it with `save_3mf`.
#[pyclass(frozen)]
struct Prediction {
    image: RgbImage,
    mask: Option<GrayImage>,
    palette: ColorPalette,
    settings: Settings,
}

#[pymethods]
impl Prediction {
    #[getter]
    fn width(&self) -> u32 {
        self.image.width()
    }

    #[getter]
    fn height(&self) -> u32 {
        self.image.height()
    }

    /// The layer thickness the model is built with: the palette's, else the settings'.
    #[getter]
    fn layer_thickness_mm(&self) -> f32 {
        pipeline::effective_config(&self.settings.config(0), &self.palette).layer_thickness
    }

    #[getter]
    fn base_thickness_mm(&self) -> f32 {
        self.settings.base_thickness_mm
    }

    /// Printed size in mm as (width, height).
    #[getter]
    fn size_mm(&self) -> (f32, f32) {
        let (pixel_width, pixel_height) = self
            .settings
            .config(0)
            .pixel_size(self.image.width(), self.image.height());
        (pixel_width * self.image.width() as f32, pixel_height * self.image.height() as f32)
    }

    /// The preview as PNG bytes. Transparent areas stay transparent.
    fn png<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyBytes>> {
        let image = match &self.mask {
            None => DynamicImage::ImageRgb8(self.image.clone()),
            Some(mask) => {
                let mut rgba = DynamicImage::ImageRgb8(self.image.clone()).to_rgba8();
                for (pixel, alpha) in rgba.pixels_mut().zip(mask.pixels()) {
                    pixel[3] = if alpha[0] < 128 { 0 } else { 255 };
                }
                DynamicImage::ImageRgba8(rgba)
            }
        };
        let mut bytes = Vec::new();
        image
            .write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png)
            .map_err(|e| PyRuntimeError::new_err(format!("could not encode the preview: {e}")))?;
        Ok(PyBytes::new(py, &bytes))
    }

    /// Build the model and write it as a 3MF. Returns [(part name, triangle count)].
    ///
    /// With `first_layer_height_mm`, the base prints with thick layers that end where the
    /// calibrated layers start.
    #[pyo3(signature = (path, first_layer_height_mm = None, progress = None, cancel = None))]
    fn save_3mf(
        &self,
        py: Python<'_>,
        path: String,
        first_layer_height_mm: Option<f32>,
        progress: Option<Py<PyAny>>,
        cancel: Option<PyRef<'_, CancelToken>>,
    ) -> PyResult<Vec<(String, usize)>> {
        let objects = run_detached(py, progress, cancel.as_deref(), |control| {
            let config = self.settings.config(0);
            pipeline::build_model(
                &self.image,
                &self.palette,
                &config,
                self.settings.options(first_layer_height_mm),
                self.mask.as_ref(),
                control,
            )
        })?;
        py.detach(|| export_to_3mf(&objects, &path).map_err(|e| e.to_string()))
            .map_err(|e| PyRuntimeError::new_err(format!("could not write {path}: {e}")))?;
        Ok(objects
            .meshes
            .iter()
            .map(|m| (m.name.clone(), m.mesh.triangles.triangle.len()))
            .collect())
    }
}

/// Decode an image and produce the print preview.
#[pyfunction]
#[pyo3(signature = (image, palette, settings, progress = None, cancel = None))]
fn predict(
    py: Python<'_>,
    image: &[u8],
    palette: &Palette,
    settings: &Settings,
    progress: Option<Py<PyAny>>,
    cancel: Option<PyRef<'_, CancelToken>>,
) -> PyResult<Prediction> {
    let mut decoded = py
        .detach(|| image::load_from_memory(image))
        .map_err(|e| PyValueError::new_err(format!("could not read the image: {e}")))?;
    if let Some(max_pixels) = settings.max_pixels {
        if decoded.width().max(decoded.height()) > max_pixels {
            decoded = py.detach(|| decoded.thumbnail(max_pixels, max_pixels));
        }
    }

    let (rgb, mask) = pipeline::split_alpha(&decoded);
    let prediction = run_detached(py, progress, cancel.as_deref(), |control| {
        let config = settings.config(0);
        pipeline::predict(&rgb, &palette.inner, &config, &settings.constraints(), control)
    })?;

    Ok(Prediction {
        image: prediction,
        mask,
        palette: palette.inner.clone(),
        settings: settings.clone(),
    })
}

/// Write the stepped calibration print: squares with 0 to `max_layers` layers of the top
/// filament, in rows from the first. It uses the same slicer settings as a model, so the photo
/// shows exactly what a model printed with these settings will look like.
#[pyfunction]
#[pyo3(signature = (
    path,
    settings,
    max_layers,
    square_size_mm = 10.0,
    first_layer_height_mm = None,
    base_color = None,
    top_color = None,
))]
#[allow(clippy::too_many_arguments)]
fn save_calibration_3mf(
    py: Python<'_>,
    path: String,
    settings: &Settings,
    max_layers: u32,
    square_size_mm: f32,
    first_layer_height_mm: Option<f32>,
    base_color: Option<String>,
    top_color: Option<String>,
) -> PyResult<()> {
    if max_layers == 0 || !(square_size_mm.is_finite() && square_size_mm > 0.0) {
        return Err(PyValueError::new_err("max_layers and square_size_mm must be above 0"));
    }
    for color in [&base_color, &top_color].into_iter().flatten() {
        if !is_hex_color(color) {
            return Err(PyValueError::new_err(format!("{color:?} is not a #RRGGBB color")));
        }
    }
    let config = settings.config(max_layers);
    py.detach(|| {
        let mut objects = generate_calibration_objects(&config, square_size_mm, settings.flat_top);
        apply_filament_colors(&mut objects, base_color.as_deref(), top_color.as_deref());
        if let Some(range) = first_layer_height_mm.and_then(|first| pipeline::base_layer_range(&config, first)) {
            objects.layer_ranges.push(range);
        }
        export_to_3mf(&objects, &path).map_err(|e| e.to_string())
    })
    .map_err(|e| PyRuntimeError::new_err(format!("could not write {path}: {e}")))
}

#[pymodule]
fn _native(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add("__version__", env!("CARGO_PKG_VERSION"))?;
    module.add("PY_FINGERPRINT", env!("PRINTSPOTS_PY_FINGERPRINT"))?;
    module.add("Cancelled", module.py().get_type::<Cancelled>())?;
    module.add_class::<CancelToken>()?;
    module.add_class::<Palette>()?;
    module.add_class::<Settings>()?;
    module.add_class::<Prediction>()?;
    module.add_function(wrap_pyfunction!(predict, module)?)?;
    module.add_function(wrap_pyfunction!(save_calibration_3mf, module)?)?;
    Ok(())
}
