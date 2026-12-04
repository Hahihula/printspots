use clap::{Parser, Subcommand};
use std::path::{PathBuf};

#[derive(Parser)]
#[command(name = "printspots")]
#[command(author, version, about, long_about = None)]
#[command(arg_required_else_help = true)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Commands>,
}

#[derive(Subcommand)]
pub enum Commands {

    /// Generate calibration patters
    Calibration {
        /// size of single square of the pattern in mm
        #[arg(short, long, default_value = "10")]
        size: u32,
        
        /// Should the calibration pattern have flat top
        #[arg(long, default_value_t = false)]
        flat_top: bool,

        /// Optional output filename, defaults to calibration.3mf
        #[arg(short, long)]
        filename: Option<PathBuf>,
    },

    /// Generate 3D model from input image
    Generate {
        /// Input image
        #[arg(short, long)]
        input: PathBuf,

        /// Size of the image's larger dimension in mm (defaults to the configured size)
        #[arg(short = 's', long)]
        size: Option<u32>,

        /// Should the output mesh have flat top
        #[arg(long)]
        flat_top: bool,

        /// Also export individual STL files for black and white meshes
        #[arg(long, default_value_t = false)]
        stl: bool,

        /// Add small pad on the build plate to every color object so the slicer let it float in the air
        #[arg(long, default_value_t = false)]
        add_pads: bool,

        /// Path to the palette file
        #[arg(short, long)]
        palette: PathBuf,

        /// Output 3MF filename
        #[arg(short, long, default_value = "out.3mf")]
        output: PathBuf,
    },

    /// Generate a flat multi-color label from an image or SVG
    GenerateLabel {
        /// Input file: PNG, JPG, or SVG
        #[arg(short, long)]
        input: PathBuf,

        /// Label width in mm (required if --height is not given)
        #[arg(long)]
        width: Option<f32>,

        /// Label height in mm (required if --width is not given)
        #[arg(long)]
        height: Option<f32>,

        /// Extrusion depth of the label in mm
        #[arg(short, long, default_value = "3.0")]
        thickness: f32,

        /// Number of dominant colors to extract (PNG/JPG only; SVG uses exact fill colors)
        #[arg(short, long, default_value = "5")]
        colors: usize,

        /// Generate a double-sided label (not yet implemented)
        #[arg(long, default_value_t = false)]
        doublesided: bool,

        /// Output 3MF filename
        #[arg(short, long, default_value = "label.3mf")]
        output: PathBuf,
    },

    /// Configure default print settings - run this before any other command
    Configure,

    /// Color related commands
    #[cfg(feature = "color")]
    Color {
        #[command(subcommand)]
        command: crate::color::ColorCommands,
    },
}
