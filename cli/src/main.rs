mod cli;
#[cfg(feature = "color")]
mod color;
use std::path::PathBuf;

use image::ImageReader;

use clap::Parser;
use cli::{Cli, Commands};
use printspots_core::common::{export_to_3mf, export_to_stl};
use printspots_core::config::{load_config, save_config, PrintConfig, PrintingConstraints};
use printspots_core::grayscale::ColorPalette;
use printspots_core::grayscale::calibration::generate_calibration_objects as generate_grayscale_calibration;
use printspots_core::grayscale::pipeline::{self, Control, ModelOptions};

use dialoguer::{theme::ColorfulTheme, Input, Confirm};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();

    println!("PrintSpots - Convert images to 3D printable grayscale/color models");
    println!("");

    match cli.command {
        Some(Commands::Calibration { size, flat_top, filename }) => {
            let config = load_config();
            let calibration_objects = generate_grayscale_calibration(&config, size as f32, flat_top);
            let filename = filename.unwrap_or_else(|| "calibration.3mf".into());
            export_to_3mf(&calibration_objects, filename.to_str().unwrap())?;
            println!("✓ Calibration pattern saved to {}", filename.to_str().unwrap());
        }

        Some(Commands::Generate { input, size, flat_top, stl, add_pads, palette, output }) => {
            process_grayscale_generate(input, size, flat_top, stl, add_pads, palette, output)?;
        }

        #[cfg(feature = "color")]
        Some(Commands::Color { command }) => {
            color::run(command)?;
        }

        Some(Commands::GenerateLabel { input, width, height, thickness, colors, doublesided, output }) => {
            if width.is_none() && height.is_none() {
                eprintln!("✗ At least one of --width or --height must be specified.");
                std::process::exit(1);
            }
            println!("Generating label from: {}", input.display());
            let objects = printspots_core::label::generate_label_from_file(
                &input,
                width,
                height,
                thickness,
                colors,
                doublesided,
            )?;
            println!("✓ Generated {} color object(s)", objects.meshes.len());
            for m in &objects.meshes {
                println!("  {} — {} vertices", m.name, m.mesh.vertices.vertex.len());
            }
            export_to_3mf(&objects, output.to_str().unwrap())?;
            println!("✓ Label saved to {}", output.display());
        }

        Some(Commands::Configure) => {
            interactive_configure()?;
        }
        
        None => unreachable!()
    }
    
    Ok(())
}

fn process_grayscale_generate(
    input: PathBuf, size: Option<u32>, flat_top: bool, stl: bool, add_pads: bool, palette_path: PathBuf, output: PathBuf
) -> Result<(), Box<dyn std::error::Error>> {
    println!("Processing image: {}", input.to_str().unwrap());
    let mut config = load_config();
    if let Some(size) = size {
        config.image_size_mm = size as f32;
    }
    let img = ImageReader::open(input)?.decode()?;
    let palette = ColorPalette::load_from_file(&palette_path)
        .map_err(|e| format!("Could not load palette {}: {e}", palette_path.display()))?;

    let generated = pipeline::generate(
        &img,
        &palette,
        &config,
        &PrintingConstraints::default(),
        ModelOptions { flat_top, add_pads, ..ModelOptions::default() },
        Control::default(),
    )?;

    export_to_3mf(&generated.objects, output.to_str().unwrap())?;
    if stl {
        export_to_stl(&generated.objects, "out")?;
    }
    
    println!("✓ Complete! Saved to {}", output.to_str().unwrap());
    Ok(())
}

pub fn interactive_configure() -> Result<PrintConfig, Box<dyn std::error::Error>> {
    let current_config = load_config();
    let theme = ColorfulTheme::default();
    
    println!("\n╔═══════════════════════════════════════╗");
    println!("║   PrintSpots Configuration Wizard    ║");
    println!("╚═══════════════════════════════════════╝\n");
    
    let base_thickness: f32 = Input::with_theme(&theme)
        .with_prompt("Base thickness (mm)")
        .with_initial_text(current_config.base_thickness.to_string())
        .default(current_config.base_thickness)
        .interact_text()?;
    
    let layer_thickness: f32 = Input::with_theme(&theme)
        .with_prompt("Layer thickness (mm)")
        .with_initial_text(current_config.layer_thickness.to_string())
        .default(current_config.layer_thickness)
        .interact_text()?;
    
    let image_size_mm: f32 = Input::with_theme(&theme)
        .with_prompt("Image size (mm)")
        .with_initial_text(current_config.image_size_mm.to_string())
        .default(current_config.image_size_mm)
        .interact_text()?;
    
    let max_layers: f32 = Input::with_theme(&theme)
        .with_prompt("Maximum layers")
        .with_initial_text(current_config.max_layers.to_string())
        .default(current_config.max_layers)
        .interact_text()?;
    
    let new_config = PrintConfig {
        base_thickness,
        layer_thickness,
        image_size_mm,
        max_layers,
    };
    
    if Confirm::with_theme(&theme)
        .with_prompt("Save this configuration?")
        .default(true)
        .interact()?
    {
        save_config(&new_config)?;
        Ok(new_config)
    } else {
        Ok(current_config)
    }
}