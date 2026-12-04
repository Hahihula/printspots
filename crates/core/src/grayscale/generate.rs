use std::collections::{BTreeMap, HashMap};

use image::{GrayImage, RgbImage};
use threemf::{model::Triangle, Mesh};

use crate::{common::{Rectangle}, config::PrintConfig, grayscale::ColorPalette, mesh::generate_box, utils::PrintObjects};

pub fn generate_image(
    image: &RgbImage,
    palette: &ColorPalette,
    config: &PrintConfig,
    flat_top: bool,
    mask: Option<&GrayImage>,
) -> PrintObjects {
    if flat_top {
        // Use existing vectorized approach for flat top
        generate_image_objects_vectorized(image, palette, config, flat_top, mask)
    } else {
        // For variable height, create optimized layer structure
        generate_variable_height_optimized(image, palette, config, mask)
    }
}

pub fn generate_image_objects_vectorized(
    image: &RgbImage,
    palette: &ColorPalette,
    config: &PrintConfig,
    flat_top: bool,
    mask: Option<&GrayImage>,
) -> PrintObjects {
    let regions = vectorize_image_to_regions(image, palette, mask);
    let (width, height) = image.dimensions();
    let (pixel_width, pixel_height) = config.pixel_size(width, height);
    
    let mut black_mesh = Mesh::new();
    let mut white_mesh = Mesh::new();
    
    for (&layer_count, rectangles) in &regions {
        for rect in rectangles {
            let world_x = rect.x as f32 * pixel_width;
            let world_y = rect.y as f32 * pixel_height;
            let rect_width = rect.width as f32 * pixel_width;
            let rect_height = rect.height as f32 * pixel_height;
            
            let black_height = config.calculate_black_thickness(layer_count, flat_top);
            
            generate_box(
                &mut black_mesh.vertices,
                &mut black_mesh.triangles,
                world_x, world_y, 0.0,
                rect_width, rect_height, black_height,
            );
            
            if layer_count > 0 {
                let white_height = layer_count as f32 * config.layer_thickness;
                generate_box(
                    &mut white_mesh.vertices,
                    &mut white_mesh.triangles,
                    world_x, world_y, black_height,
                    rect_width, rect_height, white_height,
                );
            }
        }
    }
    
    let mut objects = PrintObjects::new();
    objects.add_mesh(black_mesh, "Black Layer", "#000000");
    objects.add_mesh(white_mesh, "White Layer", "#FFFFFF");
    objects
}

/// Generate ultra-optimized variable height objects
fn generate_variable_height_optimized(
    image: &RgbImage,
    palette: &ColorPalette,
    config: &PrintConfig,
    mask: Option<&GrayImage>,
) -> PrintObjects {
    let (width, height) = image.dimensions();
    let (pixel_width, pixel_height) = config.pixel_size(width, height);
    
    // Group white regions by layer count and vectorize each group
    let layer_map = image_to_layer_map(image, palette, mask);
    let mut black_mesh = Mesh::new();
    let mut white_mesh = Mesh::new();
    
    // Collect all pixels that should have geometry (not masked out)
    let mut all_pixels: Vec<(u32, u32)> = Vec::new();
    let mut layer_groups: BTreeMap<u32, Vec<(u32, u32)>> = BTreeMap::new();

    for &(x, y, layer_count) in &layer_map {
        all_pixels.push((x, y));
        if layer_count > 0 {
            layer_groups.entry(layer_count).or_default().push((x, y));
        }
    }
    
    // Create vectorized black base from all non-masked pixels
    let black_rectangles = pixels_to_rectangles(&all_pixels);
    for rect in black_rectangles {
        let world_x = rect.x as f32 * pixel_width;
        let world_y = rect.y as f32 * pixel_height;
        let white_rect_width = rect.width as f32 * pixel_width;
        let rect_height = rect.height as f32 * pixel_height;
        
        generate_box(
            &mut black_mesh.vertices,
            &mut black_mesh.triangles,
            world_x, world_y, 0.0,
            white_rect_width, rect_height, config.base_thickness,
        );
    }
    
    // Create vectorized regions for each layer count
    for (&layer_count, pixels) in &layer_groups {
        let rectangles = pixels_to_rectangles(pixels);
        let z_offset = config.base_thickness;
        let layer_height = layer_count as f32 * config.layer_thickness;
        
        for rect in rectangles {
            let world_x = rect.x as f32 * pixel_width;
            let world_y = rect.y as f32 * pixel_height;
            let rect_width = rect.width as f32 * pixel_width;
            let rect_height = rect.height as f32 * pixel_height;
            
            generate_box(
                &mut white_mesh.vertices,
                &mut white_mesh.triangles,
                world_x, world_y, z_offset,
                rect_width, rect_height, layer_height,
            );
        }
    }
    
    let mut objects = PrintObjects::new();
    objects.add_mesh(black_mesh, "Black Layer", "#000000");
    objects.add_mesh(white_mesh, "White Layer", "#FFFFFF");
    objects
}

fn vectorize_image_to_regions(image: &RgbImage, palette: &ColorPalette, mask: Option<&GrayImage>) -> BTreeMap<u32, Vec<Rectangle>> {
    let mut layer_pixels: BTreeMap<u32, Vec<(u32, u32)>> = BTreeMap::new();

    for (x, y, layer_count) in image_to_layer_map(image, palette, mask) {
        layer_pixels.entry(layer_count).or_default().push((x, y));
    }

    layer_pixels
        .into_iter()
        .map(|(layer_count, pixels)| (layer_count, pixels_to_rectangles(&pixels)))
        .collect()
}

/// Visible pixels as (x, y, layers), in scan order so the generated mesh is reproducible.
fn image_to_layer_map(image: &RgbImage, palette: &ColorPalette, mask: Option<&GrayImage>) -> Vec<(u32, u32, u32)> {
    let (width, height) = image.dimensions();
    let mut layer_map = Vec::with_capacity((width * height) as usize);


    for y in 0..height {
        for x in 0..width {
            // Skip pixels that are masked (transparent)
            if let Some(mask_img) = mask {
                let alpha = mask_img.get_pixel(x, y)[0];
                if alpha < 128 {
                    // Skip transparent pixels
                    continue;
                }
            }
            
            let pixel = *image.get_pixel(x, y);
            let layer_count = palette.get_layer_count_for_color(&pixel);
            layer_map.push((x, y, layer_count));
        }
    }
    
    layer_map
}

// Helper function from existing code
fn pixels_to_rectangles(pixels: &[(u32, u32)]) -> Vec<Rectangle> {
    let mut rectangles = Vec::new();
    let Some(grid_width) = pixels.iter().map(|&(x, _)| x + 1).max() else {
        return rectangles;
    };
    let grid_height = pixels.iter().map(|&(_, y)| y + 1).max().unwrap_or(0);
    let index = |x: u32, y: u32| y as usize * grid_width as usize + x as usize;

    let mut free = vec![false; grid_width as usize * grid_height as usize];
    for &(x, y) in pixels {
        free[index(x, y)] = true;
    }

    // Scan from the top-left so the same pixels always produce the same rectangles.
    for start_y in 0..grid_height {
        for start_x in 0..grid_width {
            if !free[index(start_x, start_y)] {
                continue;
            }

            let mut width = 1;
            while start_x + width < grid_width && free[index(start_x + width, start_y)] {
                width += 1;
            }

            let mut height = 1;
            while start_y + height < grid_height
                && (start_x..start_x + width).all(|x| free[index(x, start_y + height)])
            {
                height += 1;
            }

            for y in start_y..start_y + height {
                for x in start_x..start_x + width {
                    free[index(x, y)] = false;
                }
            }
            rectangles.push(Rectangle { x: start_x, y: start_y, width, height });
        }
    }

    rectangles
}

/// Optimize meshes by consolidating layers of the same height
pub fn optimize_mesh_layers(objects: PrintObjects, flat_top: bool) -> PrintObjects {
    if flat_top {
        // For flat top, each color might have different heights per region, so use existing vectorization
        objects // TODO: Could still be optimized but more complex
    } else {
        // For variable height, we can create large consolidated layers
        optimize_variable_height_mesh(&objects)
    }
}

/// Optimize variable height meshes by creating consolidated layers
fn optimize_variable_height_mesh(objects: &PrintObjects) -> PrintObjects {
    let black_mesh = objects.get_mesh_by_name("Black Layer").unwrap_or(&Mesh::new()).clone();
    let white_mesh = objects.get_mesh_by_name("White Layer").unwrap_or(&Mesh::new()).clone();
    
    let opt_black = consolidate_uniform_layer(&black_mesh);
    let opt_white = consolidate_by_height(&white_mesh);
    
    let mut new_objects = PrintObjects::new();
    new_objects.add_mesh(opt_black, "Black Layer", "#000000");
    new_objects.add_mesh(opt_white, "White Layer", "#FFFFFF");
    new_objects
}

/// Consolidate mesh where all geometry is at the same height (like black base)
fn consolidate_uniform_layer(mesh: &Mesh) -> Mesh {
    if mesh.vertices.vertex.is_empty() {
        return Mesh::new();
    }
    
    // Find the Z-level and bounds of all geometry
    let mut min_x = f64::MAX;
    let mut max_x = f64::MIN;
    let mut min_y = f64::MAX;
    let mut max_y = f64::MIN;
    let mut z_bottom = f64::MAX;
    let mut z_top = f64::MIN;
    
    for vertex in &mesh.vertices.vertex {
        min_x = min_x.min(vertex.x);
        max_x = max_x.max(vertex.x);
        min_y = min_y.min(vertex.y);
        max_y = max_y.max(vertex.y);
        z_bottom = z_bottom.min(vertex.z);
        z_top = z_top.max(vertex.z);
    }
    
    // Create a single large box covering the entire area
    let mut optimized_mesh = Mesh::new();
    let thickness = z_top - z_bottom;
    
    if thickness > 0.0 {
        generate_box(
            &mut optimized_mesh.vertices,
            &mut optimized_mesh.triangles,
            min_x as f32, min_y as f32, z_bottom as f32,
            (max_x - min_x) as f32, (max_y - min_y) as f32, thickness as f32,
        );
    }
    
    optimized_mesh
}

/// Consolidate mesh by grouping regions of the same height
fn consolidate_by_height(mesh: &Mesh) -> Mesh {
    if mesh.vertices.vertex.is_empty() {
        return Mesh::new();
    }
    
    // Group triangles by their Z-levels (height)
    let mut height_groups: HashMap<(i32, i32), Vec<&Triangle>> = HashMap::new(); // (z_bottom, z_top) -> triangles
    
    for triangle in &mesh.triangles.triangle {
        let v0 = &mesh.vertices.vertex[triangle.v1];
        let v1 = &mesh.vertices.vertex[triangle.v2];
        let v2 = &mesh.vertices.vertex[triangle.v3];
        
        // Find the Z-range of this triangle
        let min_z = v0.z.min(v1.z).min(v2.z);
        let max_z = v0.z.max(v1.z).max(v2.z);
        
        // Quantize Z values to group similar heights (0.01mm precision)
        let z_bottom_key = (min_z * 100.0).round() as i32;
        let z_top_key = (max_z * 100.0).round() as i32;
        
        height_groups.entry((z_bottom_key, z_top_key)).or_default().push(triangle);
    }
    
    // For each height group, find the bounding rectangle and create one box
    let mut optimized_mesh = Mesh::new();
    
    for ((z_bottom_key, z_top_key), triangles) in height_groups {
        let z_bottom = z_bottom_key as f64 / 100.0;
        let z_top = z_top_key as f64 / 100.0;
        let thickness = z_top - z_bottom;
        
        if thickness <= 0.001 { // Skip very thin layers (likely artifacts)
            continue;
        }
        
        // Find bounding rectangle for this height group
        let mut min_x = f64::MAX;
        let mut max_x = f64::MIN;
        let mut min_y = f64::MAX;
        let mut max_y = f64::MIN;
        
        for triangle in &triangles {
            for &vertex_idx in [triangle.v1, triangle.v2, triangle.v3].iter() {
                let vertex = &mesh.vertices.vertex[vertex_idx];
                min_x = min_x.min(vertex.x);
                max_x = max_x.max(vertex.x);
                min_y = min_y.min(vertex.y);
                max_y = max_y.max(vertex.y);
            }
        }
        
        // Create one box for this height level
        generate_box(
            &mut optimized_mesh.vertices,
            &mut optimized_mesh.triangles,
            min_x as f32, min_y as f32, z_bottom as f32,
            (max_x - min_x) as f32, (max_y - min_y) as f32, thickness as f32,
        );
    }
    
    optimized_mesh
}
