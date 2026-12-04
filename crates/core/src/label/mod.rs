pub mod color_extraction;
pub mod generate;
pub mod rasterize;

use std::path::Path;
use image::{DynamicImage, GrayImage, Luma, Rgb};
use crate::config::PrintingConstraints;
use crate::utils::PrintObjects;

/// Physical dimensions and extrusion depth for a label.
pub struct LabelConfig {
    pub width_mm: f32,
    pub height_mm: f32,
    pub thickness_mm: f32,
}

impl LabelConfig {
    /// Returns (pixel_width_mm, pixel_height_mm) for the given raster resolution.
    pub fn pixel_size(&self, img_width: u32, img_height: u32) -> (f32, f32) {
        (
            self.width_mm / img_width as f32,
            self.height_mm / img_height as f32,
        )
    }
}

/// Resolve physical (width, height) from user-supplied optional dimensions and native pixel size.
/// Maintains aspect ratio when only one dimension is given.
pub fn resolve_dimensions(
    native_width: u32,
    native_height: u32,
    width_mm: Option<f32>,
    height_mm: Option<f32>,
) -> Result<(f32, f32), String> {
    match (width_mm, height_mm) {
        (Some(w), Some(h)) => Ok((w, h)),
        (Some(w), None) => Ok((w, w * native_height as f32 / native_width as f32)),
        (None, Some(h)) => Ok((h * native_width as f32 / native_height as f32, h)),
        (None, None) => Err("at least one of --width or --height must be specified".into()),
    }
}

/// Pixels per mm used when rasterizing SVG to a mesh-ready bitmap.
const SVG_PX_PER_MM: f32 = 10.0;

/// Entry point: load an image or SVG, extract its color palette, snap pixels,
/// and return a `PrintObjects` with one flat-extruded mesh per color.
pub fn generate_label_from_file(
    input: &Path,
    width_mm: Option<f32>,
    height_mm: Option<f32>,
    thickness_mm: f32,
    n_colors: usize,
    doublesided: bool,
) -> Result<PrintObjects, Box<dyn std::error::Error>> {
    // doublesided: each color is extruded to thickness/2 (front), then a
    // Z-mirrored copy is appended (back), producing a label that looks
    // identical from both sides when the printed object is flipped in hand.

    let ext = input
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_lowercase)
        .unwrap_or_default();

    let (rgb_img, alpha_mask, palette, phys_w, phys_h) = if ext == "svg" {
        let svg_data = std::fs::read(input)?;

        // Resolve physical dimensions from SVG's natural size
        let (svg_native_w, svg_native_h) = rasterize::svg_natural_size(&svg_data)?;
        let (phys_w, phys_h) =
            resolve_dimensions(svg_native_w, svg_native_h, width_mm, height_mm)
                .map_err(|e| -> Box<dyn std::error::Error> { e.into() })?;

        // Rasterize at SVG_PX_PER_MM resolution
        let raster_w = (phys_w * SVG_PX_PER_MM).round().max(1.0) as u32;
        let raster_h = (phys_h * SVG_PX_PER_MM).round().max(1.0) as u32;

        // Extract exact fill/stroke colors from SVG tree, then rasterize
        let palette = color_extraction::extract_colors_from_svg(&svg_data)?;
        let (img, mask) = rasterize::rasterize_svg(&svg_data, raster_w, raster_h)?;

        (img, Some(mask), palette, phys_w, phys_h)
    } else {
        // PNG / JPG / any raster format
        let dyn_img = image::open(input)?;
        let has_alpha = dyn_img.color().has_alpha();
        let rgba = dyn_img.to_rgba8();
        let (img_w, img_h) = (rgba.width(), rgba.height());

        let (phys_w, phys_h) = resolve_dimensions(img_w, img_h, width_mm, height_mm)
            .map_err(|e| -> Box<dyn std::error::Error> { e.into() })?;

        let rgb = DynamicImage::ImageRgba8(rgba.clone()).to_rgb8();

        let alpha_mask = if has_alpha {
            Some(GrayImage::from_fn(img_w, img_h, |x, y| {
                Luma([rgba.get_pixel(x, y)[3]])
            }))
        } else {
            None
        };

        // Collect opaque pixels for k-means color extraction
        let opaque_pixels: Vec<Rgb<u8>> = rgba
            .enumerate_pixels()
            .filter(|(_, _, p)| !has_alpha || p[3] >= 128)
            .map(|(_, _, p)| Rgb([p[0], p[1], p[2]]))
            .collect();

        let palette = color_extraction::extract_dominant_colors(&opaque_pixels, n_colors);

        (rgb, alpha_mask, palette, phys_w, phys_h)
    };

    let config = LabelConfig {
        width_mm: phys_w,
        height_mm: phys_h,
        // For doublesided, front and back each take half the total thickness.
        thickness_mm: if doublesided { thickness_mm / 2.0 } else { thickness_mm },
    };

    let snapped = color_extraction::snap_to_palette(&rgb_img, &palette);

    // Remove features smaller than the printer's minimum printable size.
    // pixel_size = phys_mm / pixel_count, so min_pixels = min_feature_mm / pixel_size.
    let constraints = PrintingConstraints::default();
    let (img_w, img_h) = (snapped.width(), snapped.height());
    let min_pixels_x = (constraints.min_feature_size_mm * img_w as f32 / phys_w).ceil() as u32;
    let min_pixels_y = (constraints.min_feature_size_mm * img_h as f32 / phys_h).ceil() as u32;
    let fallback = palette.first().copied().unwrap_or(Rgb([0, 0, 0]));

    let mut printable = snapped;
    for _ in 0..3 {
        printable = crate::common::enforce_min_feature_size(
            &printable,
            min_pixels_x,
            min_pixels_y,
            fallback,
        );
    }

    let mut objects = generate::generate_label_objects(
        &printable,
        alpha_mask.as_ref(),
        &palette,
        &config,
    );

    if doublesided {
        generate::add_back_side(&mut objects, phys_w, thickness_mm);
    }

    Ok(objects)
}
