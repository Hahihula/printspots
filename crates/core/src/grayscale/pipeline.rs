//! The grayscale image-to-model pipeline shared by the CLI, the GUI and the OrcaSlicer plugin.
//!
//! It has two steps so a frontend can show the user exactly what will be printed: [`predict`]
//! produces the preview, and [`build_model`] turns that same preview into geometry.

use std::error::Error;
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};

use image::{DynamicImage, GrayImage, Luma, RgbImage};

use crate::config::{PrintConfig, PrintingConstraints};
use crate::grayscale::generate::generate_image;
use crate::grayscale::image_processing::dither_to_palette;
use crate::grayscale::{apply_filament_colors, apply_print_settings, enforce_min_feature_size, ColorPalette};
use crate::mesh::add_build_plate_padding;
use crate::utils::{LayerRange, PrintObjects};

/// Base layers aim for this height: thick enough to print the base quickly, thin enough for
/// common 0.4 mm nozzles.
const BASE_LAYER_TARGET_MM: f32 = 0.2;
const BLACK_MESH: &str = "Black Layer";
const WHITE_MESH: &str = "White Layer";
// Different margins keep the two filaments' pads from overlapping.
const BLACK_PAD_MARGIN_MM: f32 = 3.0;
const WHITE_PAD_MARGIN_MM: f32 = 5.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Dithering,
    CleaningFeatures,
    BuildingMesh,
    AddingPads,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PipelineError {
    Cancelled,
    EmptyImage,
    InvalidPalette(String),
    InvalidConfig(String),
    MaskSizeMismatch,
}

impl fmt::Display for PipelineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => write!(f, "generation was cancelled"),
            Self::EmptyImage => write!(f, "the image has no pixels"),
            Self::InvalidPalette(reason) => write!(f, "invalid palette: {reason}"),
            Self::InvalidConfig(reason) => write!(f, "invalid print settings: {reason}"),
            Self::MaskSizeMismatch => write!(f, "the transparency mask does not match the image size"),
        }
    }
}

impl Error for PipelineError {}

/// Optional progress reporting and cancellation. Cancellation is checked between stages.
#[derive(Clone, Copy, Default)]
pub struct Control<'a> {
    pub progress: Option<&'a (dyn Fn(Stage) + Sync)>,
    pub cancel: Option<&'a AtomicBool>,
}

impl Control<'_> {
    fn enter(&self, stage: Stage) -> Result<(), PipelineError> {
        if self.cancel.is_some_and(|cancel| cancel.load(Ordering::Relaxed)) {
            return Err(PipelineError::Cancelled);
        }
        if let Some(progress) = self.progress {
            progress(stage);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ModelOptions {
    pub flat_top: bool,
    pub add_pads: bool,
    /// The slicer's first layer height. When known, the base below the image prints with thick
    /// layers that end exactly where the calibrated layers start.
    pub first_layer_height_mm: Option<f32>,
}

pub struct Generated {
    pub prediction: RgbImage,
    pub mask: Option<GrayImage>,
    pub objects: PrintObjects,
}

/// Split an image into RGB pixels and, when it has an alpha channel, a transparency mask.
pub fn split_alpha(image: &DynamicImage) -> (RgbImage, Option<GrayImage>) {
    let mask = image.color().has_alpha().then(|| {
        let rgba = image.to_rgba8();
        GrayImage::from_fn(rgba.width(), rgba.height(), |x, y| Luma([rgba.get_pixel(x, y)[3]]))
    });
    (image.to_rgb8(), mask)
}

/// Produce the preview: the image as it will be printed with this palette.
pub fn predict(
    image: &RgbImage,
    palette: &ColorPalette,
    config: &PrintConfig,
    constraints: &PrintingConstraints,
    control: Control<'_>,
) -> Result<RgbImage, PipelineError> {
    validate(image, palette, config)?;
    let config = effective_config(config, palette);

    control.enter(Stage::Dithering)?;
    let dithered = dither_to_palette(image, palette);

    control.enter(Stage::CleaningFeatures)?;
    Ok(enforce_min_feature_size(&dithered, palette, constraints, &config))
}

/// Build the printable meshes from a preview returned by [`predict`].
pub fn build_model(
    prediction: &RgbImage,
    palette: &ColorPalette,
    config: &PrintConfig,
    options: ModelOptions,
    mask: Option<&GrayImage>,
    control: Control<'_>,
) -> Result<PrintObjects, PipelineError> {
    validate(prediction, palette, config)?;
    if mask.is_some_and(|mask| mask.dimensions() != prediction.dimensions()) {
        return Err(PipelineError::MaskSizeMismatch);
    }
    let config = effective_config(config, palette);

    control.enter(Stage::BuildingMesh)?;
    let mut objects = generate_image(prediction, palette, &config, options.flat_top, mask);
    apply_print_settings(&mut objects, &config);
    apply_filament_colors(&mut objects, palette.base_color.as_deref(), palette.top_color.as_deref());
    if let Some(range) = options.first_layer_height_mm.and_then(|first| base_layer_range(&config, first)) {
        objects.layer_ranges.push(range);
    }

    if options.add_pads {
        control.enter(Stage::AddingPads)?;
        for (name, margin) in [(BLACK_MESH, BLACK_PAD_MARGIN_MM), (WHITE_MESH, WHITE_PAD_MARGIN_MM)] {
            if let Some(mesh) = objects.get_mesh_by_name_mut(name) {
                if !mesh.vertices.vertex.is_empty() {
                    add_build_plate_padding(mesh, margin);
                }
            }
        }
    }
    Ok(objects)
}

/// Run the whole pipeline on a decoded image.
pub fn generate(
    image: &DynamicImage,
    palette: &ColorPalette,
    config: &PrintConfig,
    constraints: &PrintingConstraints,
    options: ModelOptions,
    control: Control<'_>,
) -> Result<Generated, PipelineError> {
    let (rgb, mask) = split_alpha(image);
    let prediction = predict(&rgb, palette, config, constraints, control)?;
    let objects = build_model(&prediction, palette, config, options, mask.as_ref(), control)?;
    Ok(Generated { prediction, mask, objects })
}

fn validate(image: &RgbImage, palette: &ColorPalette, config: &PrintConfig) -> Result<(), PipelineError> {
    if image.width() == 0 || image.height() == 0 {
        return Err(PipelineError::EmptyImage);
    }
    if palette.colors.is_empty() {
        return Err(PipelineError::InvalidPalette("it has no colors".into()));
    }
    if palette.colors.len() != palette.layer_counts.len() {
        return Err(PipelineError::InvalidPalette(format!(
            "{} colors but {} layer counts",
            palette.colors.len(),
            palette.layer_counts.len()
        )));
    }
    if !(config.image_size_mm.is_finite() && config.image_size_mm > 0.0) {
        return Err(PipelineError::InvalidConfig("image size must be above 0 mm".into()));
    }
    if !(config.layer_thickness.is_finite() && config.layer_thickness > 0.0) {
        return Err(PipelineError::InvalidConfig("layer thickness must be above 0 mm".into()));
    }
    if !(config.base_thickness.is_finite() && config.base_thickness >= 0.0) {
        return Err(PipelineError::InvalidConfig("base thickness cannot be negative".into()));
    }
    if palette.layer_thickness_mm.is_some_and(|t| !(t.is_finite() && t > 0.0)) {
        return Err(PipelineError::InvalidPalette("its layer thickness must be above 0 mm".into()));
    }
    Ok(())
}

/// Settings the palette decides. Its colors are only valid at the layer thickness it was
/// calibrated with, and the flat-top height depends on its tallest entry.
pub fn effective_config(config: &PrintConfig, palette: &ColorPalette) -> PrintConfig {
    let max_layers = palette.layer_counts.iter().copied().max().unwrap_or(0);
    PrintConfig {
        max_layers: max_layers as f32,
        layer_thickness: palette.layer_thickness_mm.unwrap_or(config.layer_thickness),
        ..config.clone()
    }
}

/// Thick layers from the plate up to the top of the base, sized to end exactly at the base.
pub fn base_layer_range(config: &PrintConfig, first_layer_mm: f32) -> Option<LayerRange> {
    let span = config.base_thickness - first_layer_mm;
    if !(first_layer_mm > 0.0) || span <= 1e-4 {
        return None;
    }
    let count = (span / BASE_LAYER_TARGET_MM - 1e-4).ceil().max(1.0);
    let height = span / count;
    if height <= config.layer_thickness {
        return None;
    }
    Some(LayerRange {
        min_z: 0.0,
        max_z: config.base_thickness,
        settings: vec![("layer_height".to_string(), format!("{height:.6}"))],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::export_to_3mf;
    use image::{Rgb, Rgba, RgbaImage};
    use std::io::Read;

    fn noisy_image(width: u32, height: u32) -> DynamicImage {
        let image = RgbImage::from_fn(width, height, |x, y| {
            let value = (x.wrapping_mul(73) ^ y.wrapping_mul(151) ^ (x * y)) as u8;
            Rgb([value, value, value])
        });
        DynamicImage::ImageRgb8(image)
    }

    fn run(image: &DynamicImage, options: ModelOptions) -> Generated {
        let config = PrintConfig { image_size_mm: 40.0, ..PrintConfig::default() };
        let palette = ColorPalette::fake(19);
        generate(image, &palette, &config, &PrintingConstraints::default(), options, Control::default())
            .unwrap()
    }

    fn export_bytes(objects: &PrintObjects) -> Vec<u8> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("out.3mf");
        export_to_3mf(objects, path.to_str().unwrap()).unwrap();
        std::fs::read(path).unwrap()
    }

    fn zip_text(bytes: &[u8], name: &str) -> String {
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let mut text = String::new();
        archive.by_name(name).unwrap().read_to_string(&mut text).unwrap();
        text
    }

    #[test]
    fn same_input_produces_identical_3mf() {
        let image = noisy_image(64, 48);
        for options in [
            ModelOptions::default(),
            ModelOptions { flat_top: true, ..ModelOptions::default() },
            ModelOptions { add_pads: true, first_layer_height_mm: Some(0.2), ..ModelOptions::default() },
        ] {
            let first = export_bytes(&run(&image, options).objects);
            for _ in 0..5 {
                assert_eq!(first, export_bytes(&run(&image, options).objects));
            }
        }
    }

    #[test]
    fn export_assigns_black_and_white_to_separate_filaments() {
        let bytes = export_bytes(&run(&noisy_image(32, 32), ModelOptions::default()).objects);
        let settings = zip_text(&bytes, "Metadata/model_settings.config");
        let black = settings.find(r#"value="Black Layer""#).unwrap();
        let white = settings.find(r#"value="White Layer""#).unwrap();
        assert!(settings[black..white].contains(r#"key="extruder" value="1""#));
        assert!(settings[white..].contains(r#"key="extruder" value="2""#));
        assert!(zip_text(&bytes, "[Content_Types].xml").contains(r#"Extension="config""#));
    }

    #[test]
    fn palette_layer_thickness_wins_over_settings() {
        let palette = ColorPalette { layer_thickness_mm: Some(0.08), ..ColorPalette::fake(19) };
        let config = PrintConfig { layer_thickness: 0.05, ..PrintConfig::default() };
        assert_eq!(effective_config(&config, &palette).layer_thickness, 0.08);

        let parsed = ColorPalette::parse(&palette.to_ron().unwrap()).unwrap();
        assert_eq!(parsed.layer_thickness_mm, Some(0.08));
        let hand_written = ColorPalette::fake(3)
            .to_ron()
            .unwrap()
            .replacen("layer_counts:", "layer_thickness_mm: 0.12,\n    layer_counts:", 1);
        assert_eq!(ColorPalette::parse(&hand_written).unwrap().layer_thickness_mm, Some(0.12));

        let without_thickness = ColorPalette::fake(3).to_ron().unwrap();
        assert!(!without_thickness.contains("layer_thickness_mm"));
        assert_eq!(ColorPalette::parse(&without_thickness).unwrap().layer_thickness_mm, None);
    }

    #[test]
    fn non_palette_files_get_a_clear_error() {
        let zip = ColorPalette::parse("PK\u{3}\u{4}[Content_Types].xml").unwrap_err().to_string();
        assert!(zip.contains("not a palette"), "{zip}");
        let text = ColorPalette::parse("hello").unwrap_err().to_string();
        assert!(text.starts_with("this is not a valid palette file"), "{text}");
    }

    #[test]
    fn base_prints_with_thick_layers_ending_at_the_base() {
        let config = PrintConfig { base_thickness: 1.0, layer_thickness: 0.05, ..PrintConfig::default() };
        let range = base_layer_range(&config, 0.2).unwrap();
        assert_eq!((range.min_z, range.max_z), (0.0, 1.0));
        assert_eq!(range.settings, vec![("layer_height".to_string(), "0.200000".to_string())]);

        let odd = base_layer_range(&PrintConfig { base_thickness: 0.9, ..config.clone() }, 0.24).unwrap();
        let height: f32 = odd.settings[0].1.parse().unwrap();
        let layers: f32 = (0.9 - 0.24) / height;
        assert!((layers - layers.round()).abs() < 1e-3 && height <= BASE_LAYER_TARGET_MM);

        assert!(base_layer_range(&PrintConfig { base_thickness: 0.2, ..config.clone() }, 0.2).is_none());
        assert!(base_layer_range(&PrintConfig { base_thickness: 0.1, ..config }, 0.2).is_none());
    }

    #[test]
    fn export_writes_the_base_layer_range() {
        let options = ModelOptions { first_layer_height_mm: Some(0.2), ..ModelOptions::default() };
        let bytes = export_bytes(&run(&noisy_image(16, 16), options).objects);
        let ranges = zip_text(&bytes, "Metadata/layer_config_ranges.xml");
        assert!(ranges.contains(r#"<range min_z="0" max_z="1">"#), "{ranges}");
        assert!(ranges.contains(r#"<option opt_key="layer_height">0.200000</option>"#));
        assert!(zip_text(&bytes, "[Content_Types].xml").contains(r#"Extension="xml""#));

        let without = export_bytes(&run(&noisy_image(16, 16), ModelOptions::default()).objects);
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(without)).unwrap();
        assert!(archive.by_name("Metadata/layer_config_ranges.xml").is_err());
    }

    #[test]
    fn parts_take_the_palette_filament_colors() {
        let palette = ColorPalette {
            base_color: Some("#AA0000".into()),
            top_color: Some("#FFFFFF".into()),
            ..ColorPalette::fake(19)
        };
        let generated = generate(
            &noisy_image(8, 8),
            &palette,
            &PrintConfig::default(),
            &PrintingConstraints::default(),
            ModelOptions::default(),
            Control::default(),
        )
        .unwrap();
        let colors: Vec<_> = generated.objects.meshes.iter().map(|m| m.color_hex.as_str()).collect();
        assert_eq!(colors, ["#AA0000", "#FFFFFF"]);
        let parsed = ColorPalette::parse(&palette.to_ron().unwrap()).unwrap();
        assert_eq!(parsed.base_color.as_deref(), Some("#AA0000"));
    }

    #[test]
    fn export_carries_layer_height_and_solid_infill_for_the_object() {
        let bytes = export_bytes(&run(&noisy_image(16, 16), ModelOptions::default()).objects);
        let settings = zip_text(&bytes, "Metadata/model_settings.config");
        let first_part = settings.find("<part").unwrap();
        assert!(settings[..first_part].contains(r#"key="layer_height" value="0.05""#));
        assert!(settings[..first_part].contains(r#"key="sparse_infill_density" value="100%""#));
    }

    #[test]
    fn repeated_colors_share_one_filament() {
        let mesh = run(&noisy_image(8, 8), ModelOptions::default()).objects.meshes.remove(0).mesh;
        let mut objects = PrintObjects::new();
        objects.add_mesh(mesh.clone(), "Base A", "#000000");
        objects.add_mesh(mesh.clone(), "Red & co", "#FF0000");
        objects.add_mesh(mesh, "Base B", "#000000");
        let settings = zip_text(&export_bytes(&objects), "Metadata/model_settings.config");
        let base_b = settings.find(r#"value="Base B""#).unwrap();
        assert!(settings[base_b..].contains(r#"key="extruder" value="1""#));
        assert!(settings.contains("Red &amp; co"));
    }

    #[test]
    fn transparent_pixels_produce_no_geometry() {
        let image = RgbaImage::from_fn(20, 20, |x, _| {
            Rgba([128, 128, 128, if x < 10 { 255 } else { 0 }])
        });
        let generated = run(&DynamicImage::ImageRgba8(image), ModelOptions::default());
        let black = generated.objects.get_mesh_by_name(BLACK_MESH).unwrap();
        let max_x = black.vertices.vertex.iter().map(|v| v.x).fold(f64::MIN, f64::max);
        assert!((max_x - 20.0).abs() < 0.001, "expected the left half only, got {max_x}");
    }

    #[test]
    fn cancelled_generation_stops() {
        let cancel = AtomicBool::new(true);
        let control = Control { progress: None, cancel: Some(&cancel) };
        let result = generate(
            &noisy_image(8, 8),
            &ColorPalette::fake(19),
            &PrintConfig::default(),
            &PrintingConstraints::default(),
            ModelOptions::default(),
            control,
        );
        assert_eq!(result.err(), Some(PipelineError::Cancelled));
    }

    #[test]
    fn invalid_palette_is_rejected() {
        let palette = ColorPalette { colors: vec![Rgb([0, 0, 0])], layer_counts: vec![], ..ColorPalette::fake(1) };
        let result = generate(
            &noisy_image(8, 8),
            &palette,
            &PrintConfig::default(),
            &PrintingConstraints::default(),
            ModelOptions::default(),
            Control::default(),
        );
        assert!(matches!(result.err(), Some(PipelineError::InvalidPalette(_))));
    }

    #[test]
    fn minimum_feature_uses_the_same_scale_on_both_axes() {
        let config = PrintConfig { image_size_mm: 100.0, ..PrintConfig::default() };
        let constraints = PrintingConstraints::default();
        assert_eq!(constraints.calculate_min_pixels(&config, 200, 100), (2, 2));
    }
}
