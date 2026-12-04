use std::{fs, io::{self, Read, Write}, path::Path};
use image::{Rgb, RgbImage};
use serde::{Deserialize, Serialize};
use crate::{common::{export_to_3mf as common_export_to_3mf, export_to_stl as common_export_to_stl}, config::{PrintConfig, PrintingConstraints}, utils::PrintObjects};

/// Legacy format: colors were stored as raw byte sequences via serde_bytes,
/// producing RON like `(b"\x08\x0b\x19")` per color entry.
#[derive(Deserialize)]
struct LegacyRgb(#[serde(with = "serde_bytes")] Vec<u8>);

#[derive(Deserialize)]
struct LegacyColorPalette {
    colors: Vec<LegacyRgb>,
    layer_counts: Vec<u32>,
}

pub mod calibration;
pub mod image_processing;
pub mod generate;
pub mod pipeline;

/// Slicer settings a grayscale print needs. Every layer must be the calibrated thickness, and the
/// light only mixes as calibrated through solid material.
pub fn apply_print_settings(objects: &mut PrintObjects, config: &PrintConfig) {
    objects.set_setting("layer_height", config.layer_thickness.to_string());
    objects.set_setting("sparse_infill_density", "100%");
}

/// Show the base and top parts in their filaments' colors instead of black and white.
pub fn apply_filament_colors(objects: &mut PrintObjects, base: Option<&str>, top: Option<&str>) {
    for (name, color) in [("Black Layer", base), ("White Layer", top)] {
        if let (Some(color), Some(mesh)) = (color, objects.meshes.iter_mut().find(|m| m.name == name)) {
            mesh.color_hex = color.to_string();
        }
    }
}
#[cfg(test)]
mod tests;

// Note: SerializableRgb and vec_rgb_serde moved to common

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColorPalette {
    #[serde(with = "crate::common::vec_rgb_serde")]
    pub colors: Vec<Rgb<u8>>,
    pub layer_counts: Vec<u32>,
    /// Layer thickness of the calibration print. The colors are only valid at this thickness.
    /// Older palettes do not record it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer_thickness_mm: Option<f32>,
    /// Display colors of the two filaments the palette was measured with, as `#RRGGBB`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_color: Option<String>,
}


impl ColorPalette {
    pub fn fake(max_layers: u32) -> Self {
        let mut colors = Vec::new();
        let mut layer_counts = Vec::new();
        
        for i in 0..=max_layers {
            let intensity = (255.0 * i as f32 / max_layers as f32) as u8;
            colors.push(Rgb([intensity, intensity, intensity]));
            layer_counts.push(i);
        }
        
        Self { colors, layer_counts, layer_thickness_mm: None, base_color: None, top_color: None }
    }

    pub fn get_layer_count_for_color(&self, color: &Rgb<u8>) -> u32 {
        self.colors.iter()
            .zip(self.layer_counts.iter())
            .find(|(c, _)| **c == *color)
            .map(|(_, &count)| count)
            .unwrap_or(0)
    }

    pub fn get_color_for_layer_count(&self, layer_count: u32) -> Option<Rgb<u8>> {
        self.layer_counts.iter()
            .zip(self.colors.iter())
            .find(|&(&count, _)| count == layer_count)
            .map(|(_, &color)| color)
    }

    pub fn to_ron(&self) -> io::Result<String> {
        ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::default())
            .map_err(|e| io::Error::new(io::ErrorKind::Other, format!("Failed to serialize ColorPalette to RON: {}", e)))
    }

    pub fn save_to_file<P: AsRef<Path>>(&self, path: P) -> io::Result<()> {
        let ron_string = self.to_ron()?;
        let mut file = fs::File::create(path)?;
        file.write_all(ron_string.as_bytes())?;
        Ok(())
    }

    pub fn load_from_file<P: AsRef<Path>>(path: P) -> io::Result<Self> {
        let mut file = fs::File::open(path)?;
        let mut contents = String::new();
        file.read_to_string(&mut contents)?;
        Self::parse(&contents)
    }

    /// Parse a palette in the current RON format or either legacy format.
    pub fn parse(contents: &str) -> io::Result<Self> {
        let invalid = |reason: String| io::Error::new(io::ErrorKind::InvalidData, reason);
        if contents.starts_with("PK") || contents.contains('\0') {
            return Err(invalid(
                "this is a binary file (a 3MF or ZIP file, for example), not a palette. Palettes are .ron text files.".into(),
            ));
        }

        // Current format. Accept `layer_thickness_mm: 0.08` as well as `Some(0.08)`.
        let options = ron::Options::default()
            .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME);
        let current_error = match options.from_str::<ColorPalette>(contents) {
            Ok(palette) => return Ok(palette),
            Err(error) => error,
        };

        // Legacy format: colors stored as serde_bytes byte strings (b"\x..")
        if let Ok(legacy) = ron::from_str::<LegacyColorPalette>(contents) {
            return Ok(ColorPalette {
                colors: legacy.colors.into_iter()
                    .filter(|b| b.0.len() >= 3)
                    .map(|b| Rgb([b.0[0], b.0[1], b.0[2]]))
                    .collect(),
                layer_counts: legacy.layer_counts,
                layer_thickness_mm: None,
                base_color: None,
                top_color: None,
            });
        }

        // TOML fallback (oldest format). If that fails too, report the error of the current format,
        // which is what a palette file most likely is.
        toml::from_str::<ColorPalette>(contents)
            .map_err(|_| invalid(format!("this is not a valid palette file: {current_error}")))
    }
}

pub fn export_to_stl(objects: &PrintObjects, filename_prefix: &str) -> io::Result<()> {
    common_export_to_stl(objects, filename_prefix)
}


pub fn export_to_3mf(objects: &PrintObjects, filename: &str) -> Result<(), Box<dyn std::error::Error>> {
    common_export_to_3mf(objects, filename)
}

pub fn enforce_min_feature_size(
    image: &RgbImage,
    palette: &ColorPalette,
    constraints: &PrintingConstraints,
    config: &PrintConfig,
) -> RgbImage {
    let (min_width, min_height) = constraints.calculate_min_pixels(config, image.width(), image.height());

    crate::common::enforce_min_feature_size(image, min_width, min_height, palette.colors[0])
}
