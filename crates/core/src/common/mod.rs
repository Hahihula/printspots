use image::{Rgb, RgbImage};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Cursor, Read, Write};
use crate::utils::{LayerRange, PrintObjects};
use crate::mesh::calculate_normal;
use threemf::model::{Base, BaseMaterials, Item, Model, Object};
use zip::{write::SimpleFileOptions, CompressionMethod, ZipArchive, ZipWriter};

// Helper struct for serializing/deserializing Rgb<u8>
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SerializableRgb(pub [u8; 3]);

impl From<Rgb<u8>> for SerializableRgb {
    fn from(rgb: Rgb<u8>) -> Self {
        SerializableRgb(rgb.0)
    }
}

impl From<SerializableRgb> for Rgb<u8> {
    fn from(s_rgb: SerializableRgb) -> Self {
        Rgb(s_rgb.0)
    }
}

// Custom serialization/deserialization for Vec<Rgb<u8>>
pub mod vec_rgb_serde {
    use super::{Rgb, SerializableRgb};
    use serde::{Serializer, Deserializer, Serialize, Deserialize};

    pub fn serialize<S>(colors: &Vec<Rgb<u8>>, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let serializable_colors: Vec<SerializableRgb> = colors.iter().cloned().map(SerializableRgb::from).collect();
        serializable_colors.serialize(serializer)
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<Vec<Rgb<u8>>, D::Error>
    where
        D: Deserializer<'de>,
    {
        let serializable_colors = Vec::<SerializableRgb>::deserialize(deserializer)?;
        Ok(serializable_colors.into_iter().map(Rgb::from).collect())
    }
}

pub mod rgb_serde {
    use super::{Rgb, SerializableRgb};
    use serde::{Serializer, Deserializer, Serialize, Deserialize};

    pub fn serialize<S>(rgb: &Rgb<u8>, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        SerializableRgb::from(*rgb).serialize(serializer)
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<Rgb<u8>, D::Error>
    where
        D: Deserializer<'de>,
    {
        let s_rgb = SerializableRgb::deserialize(deserializer)?;
        Ok(Rgb::from(s_rgb))
    }
}

#[derive(Clone)]
pub struct Rectangle {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

pub fn export_to_stl(objects: &PrintObjects, filename_prefix: &str) -> io::Result<()> {
    for named_mesh in &objects.meshes {
        let filename = format!("{}_{}.stl", filename_prefix, named_mesh.name.replace(" ", "_").to_lowercase());
        let mut file = File::create(filename)?;
        writeln!(file, "solid {}", named_mesh.name)?;
        
        for triangle in &named_mesh.mesh.triangles.triangle {
            let v0 = &named_mesh.mesh.vertices.vertex[triangle.v1];
            let v1 = &named_mesh.mesh.vertices.vertex[triangle.v2];
            let v2 = &named_mesh.mesh.vertices.vertex[triangle.v3];
            let normal = calculate_normal(v0, v1, v2);
            
            writeln!(file, "  facet normal {} {} {}", normal.x, normal.y, normal.z)?;
            writeln!(file, "    outer loop")?;
            writeln!(file, "      vertex {} {} {}", v0.x, v0.y, v0.z)?;
            writeln!(file, "      vertex {} {} {}", v1.x, v1.y, v1.z)?;
            writeln!(file, "      vertex {} {} {}", v2.x, v2.y, v2.z)?;
            writeln!(file, "    endloop")?;
            writeln!(file, "  endfacet")?;
        }
        writeln!(file, "endsolid {}", named_mesh.name)?;
    }
    Ok(())
}

pub fn export_to_3mf(objects: &PrintObjects, filename: &str) -> Result<(), Box<dyn std::error::Error>> {
    let mut model = Model::default();
    model.unit = threemf::model::Unit::Millimeter;
    let mut object_id = 1;

    // Define materials/colors
    let mut base_vec = Vec::new();
    for (_i, named_mesh) in objects.meshes.iter().enumerate() {
        base_vec.push(Base {
            name: named_mesh.name.clone(),
            displaycolor: named_mesh.color_hex.clone(),
        });
    }

    let materials = BaseMaterials {
        id: 1,
        base: base_vec,
    };

    model.resources.basematerials = Some(vec![materials]);
    
    let filaments = filament_numbers(objects);
    let mut mesh_object_ids = Vec::new();
    let mut settings_parts = Vec::new();

    for (i, named_mesh) in objects.meshes.iter().enumerate() {
        if !named_mesh.mesh.vertices.vertex.is_empty() {
            let object = Object {
                id: object_id,
                mesh: Some(threemf::Mesh {
                    vertices: named_mesh.mesh.vertices.clone(),
                    triangles: named_mesh.mesh.triangles.clone(),
                }),
                name: Some(named_mesh.name.clone()),
                partnumber: None,
                pid: Some(1),           // Reference to basematerials group
                pindex: Some(i), // Reference to the material
                components: None,
            };
            
            model.resources.object.push(object);
            mesh_object_ids.push(object_id);
            settings_parts.push((object_id, named_mesh.name.as_str(), filaments[i]));
            object_id += 1;
        }
    }
    
    // Create parent object with components referencing all meshes
    if !mesh_object_ids.is_empty() {
        let mut component_vec = Vec::new();
        
        for &id in &mesh_object_ids {
            component_vec.push(threemf::model::Component {
                objectid: id,
                transform: None,
            });
        }
        
        let parent_object = Object {
            id: object_id,
            mesh: None,
            name: Some("Print Object".to_string()),
            partnumber: None,
            pid: None,
            pindex: None,
            components: Some(threemf::model::Components {
                component: component_vec,
            }),
        };
        
        model.resources.object.push(parent_object);
        
        // Add ONLY the parent object to the build
        model.build.item.push(Item {
            objectid: object_id,
            transform: None,
            partnumber: None,
        });
    }
    
    let mut archive = Cursor::new(Vec::new());
    threemf::write(&mut archive, model)?;
    let mut bytes = archive.into_inner();
    if !settings_parts.is_empty() {
        let mut files = vec![(
            "Metadata/model_settings.config",
            model_settings_xml(object_id, "Print Object", &objects.settings, &settings_parts),
        )];
        if !objects.layer_ranges.is_empty() {
            files.push(("Metadata/layer_config_ranges.xml", layer_ranges_xml(&objects.layer_ranges)));
        }
        bytes = add_metadata_files(&bytes, &files)?;
    }
    std::fs::write(filename, bytes)?;

    Ok(())
}

/// Number the meshes' filaments from 1. Meshes with the same color share a filament.
fn filament_numbers(objects: &PrintObjects) -> Vec<usize> {
    let mut colors: Vec<String> = Vec::new();
    objects.meshes.iter().map(|named_mesh| {
        let color = named_mesh.color_hex.to_ascii_lowercase();
        match colors.iter().position(|known| *known == color) {
            Some(index) => index + 1,
            None => {
                colors.push(color);
                colors.len()
            }
        }
    }).collect()
}

fn escape_xml(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// OrcaSlicer and Bambu Studio read each part's filament from this file.
fn model_settings_xml(
    parent_id: usize,
    parent_name: &str,
    object_settings: &[(String, String)],
    parts: &[(usize, &str, usize)],
) -> String {
    let mut xml = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<config>\n");
    xml += &format!("  <object id=\"{parent_id}\">\n");
    xml += &format!("    <metadata key=\"name\" value=\"{}\"/>\n", escape_xml(parent_name));
    xml += "    <metadata key=\"extruder\" value=\"1\"/>\n";
    for (key, value) in object_settings {
        xml += &format!("    <metadata key=\"{}\" value=\"{}\"/>\n", escape_xml(key), escape_xml(value));
    }
    for (id, name, filament) in parts {
        xml += &format!("    <part id=\"{id}\" subtype=\"normal_part\">\n");
        xml += &format!("      <metadata key=\"name\" value=\"{}\"/>\n", escape_xml(name));
        xml += &format!("      <metadata key=\"extruder\" value=\"{filament}\"/>\n");
        xml += "    </part>\n";
    }
    xml += "  </object>\n</config>\n";
    xml
}

/// Height ranges with their own settings. The 3MF holds one object, so its index is 1.
fn layer_ranges_xml(ranges: &[LayerRange]) -> String {
    let mut xml = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<objects>\n <object id=\"1\">\n");
    for range in ranges {
        xml += &format!("  <range min_z=\"{}\" max_z=\"{}\">\n", range.min_z, range.max_z);
        for (key, value) in &range.settings {
            xml += &format!("   <option opt_key=\"{}\">{}</option>\n", escape_xml(key), escape_xml(value));
        }
        xml += "  </range>\n";
    }
    xml += " </object>\n</objects>\n";
    xml
}

fn add_metadata_files(archive_bytes: &[u8], files: &[(&str, String)]) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    const CONTENT_TYPES: &str = "[Content_Types].xml";

    let mut extensions: Vec<&str> = files.iter().filter_map(|(name, _)| name.rsplit_once('.').map(|(_, ext)| ext)).collect();
    extensions.dedup();

    let mut source = ZipArchive::new(Cursor::new(archive_bytes))?;
    let mut target = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    for index in 0..source.len() {
        let is_content_types = source.by_index_raw(index)?.name() == CONTENT_TYPES;
        if is_content_types {
            let mut content_types = String::new();
            source.by_index(index)?.read_to_string(&mut content_types)?;
            let mut declarations = String::new();
            for extension in &extensions {
                if !content_types.contains(&format!("Extension=\"{extension}\"")) {
                    declarations += &format!("<Default Extension=\"{extension}\" ContentType=\"text/xml\"/>");
                }
            }
            let content_types = content_types.replacen("</Types>", &format!("{declarations}</Types>"), 1);
            target.start_file(CONTENT_TYPES, options)?;
            target.write_all(content_types.as_bytes())?;
        } else {
            target.raw_copy_file(source.by_index_raw(index)?)?;
        }
    }

    for (name, contents) in files {
        target.start_file(*name, options)?;
        target.write_all(contents.as_bytes())?;
    }
    Ok(target.finish()?.into_inner())
}

pub fn enforce_min_feature_size(
    image: &RgbImage,
    min_width: u32,
    min_height: u32,
    fallback_color: Rgb<u8>,
) -> RgbImage {
    let (width, height) = image.dimensions();
    let mut result = image.clone();
    let mut visited = vec![vec![false; width as usize]; height as usize];
    
    for y in 0..height {
        for x in 0..width {
            if !visited[y as usize][x as usize] {
                let pixel = *image.get_pixel(x, y);
                let (feature_pixels, bounds) = flood_fill_get_feature(image, x, y, &pixel, &mut visited);
                
                let feature_width = bounds.2 - bounds.0 + 1;
                let feature_height = bounds.3 - bounds.1 + 1;
                
                if feature_width < min_width || feature_height < min_height {
                    let replacement_color = get_surrounding_average_color(image, &feature_pixels, fallback_color);
                    for (fx, fy) in feature_pixels {
                        result.put_pixel(fx, fy, replacement_color);
                    }
                }
            }
        }
    }
    
    result
}

fn flood_fill_get_feature(
    image: &RgbImage,
    start_x: u32, start_y: u32,
    target_color: &Rgb<u8>,
    visited: &mut Vec<Vec<bool>>,
) -> (Vec<(u32, u32)>, (u32, u32, u32, u32)) {
    let (width, height) = image.dimensions();
    let mut pixels = Vec::new();
    let mut stack = vec![(start_x, start_y)];
    let mut bounds = (start_x, start_y, start_x, start_y);
    
    while let Some((x, y)) = stack.pop() {
        if x >= width || y >= height || visited[y as usize][x as usize] || 
           *image.get_pixel(x, y) != *target_color {
            continue;
        }
        
        visited[y as usize][x as usize] = true;
        pixels.push((x, y));
        
        bounds.0 = bounds.0.min(x);
        bounds.1 = bounds.1.min(y);
        bounds.2 = bounds.2.max(x);
        bounds.3 = bounds.3.max(y);
        
        if x > 0 { stack.push((x - 1, y)); }
        if x < width - 1 { stack.push((x + 1, y)); }
        if y > 0 { stack.push((x, y - 1)); }
        if y < height - 1 { stack.push((x, y + 1)); }
    }
    
    (pixels, bounds)
}

fn get_surrounding_average_color(image: &RgbImage, feature_pixels: &[(u32, u32)], fallback_color: Rgb<u8>) -> Rgb<u8> {
    let mut color_counts = HashMap::new();
    let (width, height) = image.dimensions();
    
    for &(x, y) in feature_pixels {
        for dy in -1i32..=1 {
            for dx in -1i32..=1 {
                if dx == 0 && dy == 0 { continue; }
                
                let nx = x as i32 + dx;
                let ny = y as i32 + dy;
                
                if nx >= 0 && nx < width as i32 && ny >= 0 && ny < height as i32 {
                    let neighbor_pixel = *image.get_pixel(nx as u32, ny as u32);
                    if !feature_pixels.contains(&(nx as u32, ny as u32)) {
                        *color_counts.entry(neighbor_pixel).or_insert(0) += 1;
                    }
                }
            }
        }
    }
    
    color_counts.into_iter()
        // The color breaks ties, so the result does not depend on HashMap order.
        .max_by_key(|(color, count)| (*count, color.0))
        .map(|(color, _)| color)
        .unwrap_or(fallback_color)
}
