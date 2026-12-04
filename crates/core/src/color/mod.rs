use std::{fs, io::{self, Read, Write}, path::Path};
use image::Rgb;
use serde::{Deserialize, Serialize};

pub mod calibration;
pub mod image_processing;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Filament {
    pub name: String,
    pub color_hex: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Eq, Hash)]
pub struct ColorRecipe {
    pub layers: Vec<u32>, // Index matches filament index in MultiFilamentPalette
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MultiFilamentPalette {
    pub filaments: Vec<Filament>,
    pub recipes: Vec<PaletteEntry>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PaletteEntry {
    pub recipe: ColorRecipe,
    #[serde(with = "crate::common::rgb_serde")]
    pub color: Rgb<u8>,
}

impl MultiFilamentPalette {
    pub fn new(filaments: Vec<Filament>) -> Self {
        Self {
            filaments,
            recipes: Vec::new(),
        }
    }

    pub fn save_to_file<P: AsRef<Path>>(&self, path: P) -> io::Result<()> {
        let ron_string = ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::default())
            .map_err(|e| io::Error::new(io::ErrorKind::Other, format!("Failed to serialize MultiFilamentPalette to RON: {}", e)))?;
        
        let mut file = fs::File::create(path)?;
        file.write_all(ron_string.as_bytes())?;
        Ok(())
    }

    pub fn load_from_file<P: AsRef<Path>>(path: P) -> io::Result<Self> {
        let mut file = fs::File::open(path)?;
        let mut contents = String::new();
        file.read_to_string(&mut contents)?;
        let palette: MultiFilamentPalette = ron::from_str(&contents)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("Failed to deserialize MultiFilamentPalette from RON: {}", e)))?;
        Ok(palette)
    }
}
