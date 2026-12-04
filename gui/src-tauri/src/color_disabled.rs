//! Stands in for `color.rs` when the `color` feature is off: multi-color projects and palettes
//! are rejected, and the color commands are not registered at all.
use std::path::Path;

use image::{GrayImage, RgbImage};
use printspots_core::config::PrintingConstraints;
use printspots_core::utils::PrintObjects;

use crate::commands::{PaletteData, ProjectConfig};

const DISABLED: &str = "Multi-color projects are not supported in this build of PrintSpots.";

pub fn palette_data(_path: &Path) -> Option<PaletteData> {
    None
}

pub fn predict(
    _rgb_img: &RgbImage,
    _palette_path: &Path,
    _project_config: &ProjectConfig,
    _constraints: &PrintingConstraints,
) -> Result<RgbImage, String> {
    Err(DISABLED.to_string())
}

pub fn build_model(
    _prediction: &RgbImage,
    _palette_path: &Path,
    _project_config: &ProjectConfig,
    _mask: Option<&GrayImage>,
) -> Result<PrintObjects, String> {
    Err(DISABLED.to_string())
}
