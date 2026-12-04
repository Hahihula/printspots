//! Multi-filament color projects, built only with the `color` feature.
//! Without it, `color_disabled.rs` stands in for the helpers the shared commands call.
use std::fs;
use std::path::Path;

use image::{GrayImage, Rgb, RgbImage};
use printspots_core::color::{
    calibration::generate_step2_combinations,
    image_processing::{dither_to_multi_palette, generate_color_image_objects},
    ColorRecipe, Filament, MultiFilamentPalette, PaletteEntry,
};
use printspots_core::config::{PrintConfig, PrintingConstraints};
use printspots_core::grayscale::export_to_3mf;
use printspots_core::mesh::add_build_plate_padding;
use printspots_core::utils::PrintObjects;
use serde::{Deserialize, Serialize};

use crate::commands::{print_config, CalibrationSettings, PaletteData, PrinterProfile, ProjectConfig};

/// The palette at `path` as a multi-color `PaletteData`, or None if it is not a multi-color palette.
pub fn palette_data(path: &Path) -> Option<PaletteData> {
    let palette = MultiFilamentPalette::load_from_file(path).ok()?;
    Some(PaletteData {
        palette_type: "multicolor".to_string(),
        colors: palette.recipes.iter().map(|r| r.color.0).collect(),
        layer_counts: palette.recipes.iter().map(|r| r.recipe.layers.iter().sum::<u32>()).collect(),
        id: Some(path.file_stem()?.to_string_lossy().to_string()),
    })
}

fn load_palette(path: &Path) -> Result<MultiFilamentPalette, String> {
    MultiFilamentPalette::load_from_file(path).map_err(|e| format!("Failed to load multicolor palette: {}", e))
}

/// Dithers the image to the palette and removes features too small to print.
pub fn predict(
    rgb_img: &RgbImage,
    palette_path: &Path,
    project_config: &ProjectConfig,
    constraints: &PrintingConstraints,
) -> Result<RgbImage, String> {
    let multi_palette = load_palette(palette_path)?;
    let config = print_config(project_config, multi_palette.recipes.len() as f32);
    let dithered = dither_to_multi_palette(rgb_img, &multi_palette);

    let min_width = (constraints.min_feature_size_mm / config.image_size_mm * dithered.width() as f32).ceil() as u32;
    let min_height = (constraints.min_feature_size_mm / config.image_size_mm * dithered.height() as f32).ceil() as u32;
    let fallback_color = multi_palette.recipes.iter().next().map(|e| e.color).unwrap_or(Rgb([0, 0, 0]));

    // Run 3 passes of enforce_min_feature_size to fully merge small regions (same as CLI)
    let mut printable = dithered;
    for _pass in 0..3 {
        printable = printspots_core::common::enforce_min_feature_size(&printable, min_width, min_height, fallback_color);
    }
    Ok(printable)
}

/// The meshes for a prediction made by `predict`.
pub fn build_model(
    prediction: &RgbImage,
    palette_path: &Path,
    project_config: &ProjectConfig,
    mask: Option<&GrayImage>,
) -> Result<PrintObjects, String> {
    let multi_pal = load_palette(palette_path)?;
    let config = print_config(project_config, multi_pal.recipes.len() as f32);
    let mut image_objects = generate_color_image_objects(prediction, &multi_pal, &config, mask);
    if project_config.add_pads {
        if let Some(mesh) = image_objects.get_mesh_by_name_mut("Black Base") {
            add_build_plate_padding(mesh, 10.0);
        }
    }
    Ok(image_objects)
}

#[tauri::command]
pub fn generate_color_calibration(profile: PrinterProfile, settings: CalibrationSettings) -> Result<String, String> {
    let config_dir = dirs::config_dir()
        .ok_or("Could not determine config directory")?
        .join("printspots")
        .join("calibrations");

    if !config_dir.exists() {
        fs::create_dir_all(&config_dir).map_err(|e| e.to_string())?;
    }

    let filament_str = settings.filaments.iter()
        .map(|f| format!("{}_{}", f.brand.replace(" ", ""), f.color.replace(" ", "")))
        .collect::<Vec<_>>()
        .join("_");

    let filename = format!("{}_color_cal_{}.3mf", 
        profile.name.replace(" ", "_"),
        filament_str
    );
    let output_path = config_dir.join(filename);
    let output_path_str = output_path.to_string_lossy().to_string();

    let config = PrintConfig {
        base_thickness: settings.base_thickness,
        layer_thickness: settings.layer_thickness,
        image_size_mm: 100.0,
        max_layers: settings.max_layers, 
    };

    let filaments = settings.filaments.iter().map(|f| Filament {
        name: format!("{} {}", f.brand, f.color),
        color_hex: "#FFFFFF".to_string(), 
    }).collect::<Vec<_>>();

    let usable_layers = settings.usable_layers.unwrap_or_else(|| {
        vec![settings.max_layers as u32; filaments.len()]
    });

    let objects = generate_step2_combinations(&config, &filaments, &usable_layers, settings.square_size);

    export_to_3mf(&objects, &output_path_str)
        .map_err(|e| e.to_string())?;

    Ok(output_path_str)
}



#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MultiFilamentPaletteData {
    pub id: Option<String>,
    pub palette_type: String, // "grayscale" or "multicolor"
    pub filaments: Vec<Filament>,
    pub recipes: Vec<PaletteEntryData>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PaletteEntryData {
    pub recipe: ColorRecipe,
    pub color: [u8; 3],
}

#[tauri::command]
pub fn save_multi_filament_palette(data: MultiFilamentPaletteData, name: String) -> Result<String, String> {
    let recipes = data.recipes.into_iter().map(|re| {
        PaletteEntry {
            recipe: re.recipe,
            color: Rgb(re.color),
        }
    }).collect();

    let palette = MultiFilamentPalette {
        filaments: data.filaments,
        recipes,
    };
    
    let config_dir = dirs::config_dir()
        .ok_or("Could not determine config directory")?
        .join("printspots")
        .join("palettes");

    if !config_dir.exists() {
        fs::create_dir_all(&config_dir).map_err(|e| e.to_string())?;
    }
    
    let filename = format!("{}.ron", name.replace(" ", "_"));
    let path = config_dir.join(filename);
    
    palette.save_to_file(&path).map_err(|e| e.to_string())?;
    
    Ok(path.to_string_lossy().to_string())
}

#[tauri::command]
pub fn get_multi_filament_palettes() -> Result<Vec<MultiFilamentPaletteData>, String> {
    let config_dir = dirs::config_dir()
        .ok_or("Could not determine config directory")?
        .join("printspots")
        .join("palettes");

    if !config_dir.exists() {
        return Ok(Vec::new());
    }

    let mut palettes = Vec::new();
    let entries = fs::read_dir(config_dir).map_err(|e| e.to_string())?;

    for entry in entries {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        
        if path.extension().and_then(|s| s.to_str()) == Some("ron") {
            // Try loading as MultiFilamentPalette
            if let Ok(core_palette) = MultiFilamentPalette::load_from_file(&path) {
                let recipes = core_palette.recipes.into_iter().map(|pe| {
                    PaletteEntryData {
                        recipe: pe.recipe,
                        color: [pe.color.0[0], pe.color.0[1], pe.color.0[2]],
                    }
                }).collect();
                
                palettes.push(MultiFilamentPaletteData {
                    id: Some(path.file_stem().unwrap().to_string_lossy().to_string()),
                    palette_type: "multicolor".to_string(),
                    filaments: core_palette.filaments,
                    recipes,
                });
            }
        }
    }
    
    Ok(palettes)
}
