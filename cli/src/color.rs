//! Multi-filament color commands, built only with the `color` feature.
use std::path::PathBuf;

use clap::Subcommand;
use image::{DynamicImage, GrayImage, ImageReader, Luma, Rgb};
use printspots_core::color::{
    calibration::{generate_step1_transmissivity, generate_step2_combinations},
    image_processing::{dither_to_multi_palette, extract_palette_from_grid, generate_color_image_objects},
    Filament, MultiFilamentPalette,
};
use printspots_core::common::export_to_3mf;
use printspots_core::config::{load_config, PrintingConstraints};

#[derive(Subcommand)]
pub enum ColorCommands {
    /// Step 1: Generate transmissivity calibration pattern
    CalibrateTransmissivity {
        /// Filament colors in hex format (e.g., #FF0000,#00FF00)
        #[arg(short, long, value_delimiter = ',')]
        colors: Vec<String>,
        
        /// size of square in mm
        #[arg(short, long, default_value = "10")]
        size: u32,
        
        /// max layers to test
        #[arg(short, long, default_value = "12")]
        max_layers: u32,
        
        /// output filename
        #[arg(short, long, default_value = "transmissivity_calibration.3mf")]
        output: PathBuf,
    },

    /// Step 2: Generate color combinations grid
    CalibrateCombinations {
        /// Filament colors in hex format (e.g., #FF0000,#00FF00)
        #[arg(short, long, value_delimiter = ',')]
        colors: Vec<String>,

        /// Number of usable layers for each filament (comma separated)
        #[arg(short, long, value_delimiter = ',')]
        usable_layers: Vec<u32>,
        
        /// size of square in mm
        #[arg(short, long, default_value = "10")]
        size: u32,
        
        /// output filename
        #[arg(short, long, default_value = "combinations_calibration.3mf")]
        output: PathBuf,
    },

    /// Extract palette from scanned calibration image
    ExtractPalette {
        /// Input scanned image
        #[arg(short, long)]
        input: PathBuf,

        /// Output palette filename (RON)
        #[arg(short, long, default_value = "color_palette.ron")]
        output: PathBuf,

        /// Grid size (cols,rows)
        #[arg(short, long, value_delimiter = ',')]
        grid_size: Vec<u32>,

        /// Filament colors in hex format
        #[arg(long, value_delimiter = ',')]
        colors: Vec<String>,

        /// Usable layers for each filament (comma separated)
        #[arg(long, value_delimiter = ',')]
        usable_layers: Vec<u32>,
    },

    /// Generate 3D model from input image using color palette
    Generate {
        /// Input image
        #[arg(short, long)]
        input: PathBuf,

        /// Path to the color palette file (.ron)
        #[arg(short, long)]
        palette: PathBuf,

        /// Size of the image in mm
        #[arg(short = 's', long, default_value = "100")]
        size: u32,

        /// Output 3MF filename
        #[arg(short, long, default_value = "out_color.3mf")]
        output: PathBuf,
    },
}

pub fn run(command: ColorCommands) -> Result<(), Box<dyn std::error::Error>> {
    match command {
        ColorCommands::CalibrateTransmissivity { colors, size, max_layers, output } => {
            let config = load_config();
            let filaments = parse_filaments(&colors);
            let objects = generate_step1_transmissivity(&config, &filaments, size as f32, max_layers);
            export_to_3mf(&objects, output.to_str().unwrap())?;
            println!("✓ Transmissivity calibration pattern saved to {}", output.to_str().unwrap());
        }
        ColorCommands::CalibrateCombinations { colors, usable_layers, size, output } => {
            let config = load_config();
            let filaments = parse_filaments(&colors);
            let objects = generate_step2_combinations(&config, &filaments, &usable_layers, size as f32);
            export_to_3mf(&objects, output.to_str().unwrap())?;
            println!("✓ Combinations calibration pattern saved to {}", output.to_str().unwrap());
        }
        ColorCommands::ExtractPalette { input, output, grid_size, colors, usable_layers: _ } => {
            println!("Extracting palette from {}", input.to_str().unwrap());
            let img = ImageReader::open(input)?.decode()?.to_rgb8();
            let filaments = parse_filaments(&colors);
            let cols = grid_size.get(0).cloned().unwrap_or(2);
            let rows = grid_size.get(1).cloned().unwrap_or(2);
            
            let palette = extract_palette_from_grid(&img, &filaments, cols, rows);
            palette.save_to_file(&output)?;
            println!("✓ Color palette saved to {}", output.to_str().unwrap());
        }
        ColorCommands::Generate { input, palette, size, output } => {
            process_color_generate(input, palette, size, output)?;
        }
    }
    Ok(())
}

fn parse_filaments(hex_colors: &[String]) -> Vec<Filament> {
    hex_colors.iter().enumerate().map(|(i, hex)| {
        Filament {
            name: format!("Filament {}", i + 1),
            color_hex: hex.clone(),
        }
    }).collect()
}

fn process_color_generate(
    input: PathBuf, palette_path: PathBuf, _size: u32, output: PathBuf
) -> Result<(), Box<dyn std::error::Error>> {
    println!("Processing color image: {}", input.to_str().unwrap());
    let config = load_config();
    let img = ImageReader::open(input)?.decode()?;
    
    let (rgb_img, mask) = if img.color().has_alpha() {
        let rgba_img = img.to_rgba8();
        let rgb_img = DynamicImage::ImageRgba8(rgba_img.clone()).to_rgb8();
        let mask = GrayImage::from_fn(rgba_img.width(), rgba_img.height(), |x, y| {
            Luma([rgba_img.get_pixel(x, y)[3]])
        });
        (rgb_img, Some(mask))
    } else {
        (img.to_rgb8(), None)
    };
    
    let palette = MultiFilamentPalette::load_from_file(palette_path)?;

    // Debug: Show first few palette colors
    println!("DEBUG: First 10 palette colors:");
    for (i, entry) in palette.recipes.iter().take(10).enumerate() {
        println!("  {}: ({},{},{}) layers={:?}", i, entry.color[0], entry.color[1], entry.color[2], entry.recipe.layers);
    }

    let dithered = dither_to_multi_palette(&rgb_img, &palette);

    // Debug: count unique colors in dithered image
    let mut unique_colors: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut color_counts: std::collections::HashMap<String, u32> = std::collections::HashMap::new();
    for pixel in dithered.pixels() {
        let key = format!("({},{},{})", pixel[0], pixel[1], pixel[2]);
        unique_colors.insert(key.clone());
        *color_counts.entry(key).or_insert(0) += 1;
    }
    println!("DEBUG: Unique colors in dithered image: {}", unique_colors.len());
    println!("DEBUG: Palette has {} recipes", palette.recipes.len());
    println!("DEBUG: Top 5 most common colors: {:?}", {
        let mut counts: Vec<_> = color_counts.iter().collect();
        counts.sort_by(|a, b| b.1.cmp(a.1));
        counts.iter().take(5).map(|(k, v)| format!("{}:{}", k, v)).collect::<Vec<_>>()
    });

    dithered.save("dithered_color.png")?;
    println!("✓ Saved dithered image to dithered_color.png");
    
    // Use enforce_min_feature_size to remove small unprintable features
    // Run multiple passes to fully merge small regions
    let constraints = PrintingConstraints::default();
    let min_width = (constraints.min_feature_size_mm / config.image_size_mm * dithered.width() as f32).ceil() as u32;
    let min_height = (constraints.min_feature_size_mm / config.image_size_mm * dithered.height() as f32).ceil() as u32;
    let fallback_color = palette.recipes.iter().next().map(|e| e.color).unwrap_or(Rgb([0, 0, 0]));

    // Run 3 passes of enforce_min_feature_size to fully merge small regions
    let mut printable = dithered.clone();
    for pass in 0..3 {
        printable = printspots_core::common::enforce_min_feature_size(&printable, min_width, min_height, fallback_color);
        println!("  Pass {} done", pass + 1);
    }
    printable.save("printable_color.png")?;
    println!("✓ Saved printable image to printable_color.png");
    
    let image_objects = generate_color_image_objects(&printable, &palette, &config, mask.as_ref());
    export_to_3mf(&image_objects, output.to_str().unwrap())?;
    
    println!("✓ Color model saved to {}", output.to_str().unwrap());
    Ok(())
}
