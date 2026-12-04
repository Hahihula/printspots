use std::collections::HashMap;
use image::{GrayImage, Rgb, RgbImage};
use threemf::Mesh;

use crate::config::PrintConfig;
use crate::mesh::{generate_box};
use crate::common::{Rectangle};
use crate::utils::{PrintObjects};
use crate::color::{MultiFilamentPalette, ColorRecipe, Filament};

// 4x4 Bayer matrix for ordered dithering
const BAYER_MATRIX: [[f32; 4]; 4] = [
    [ 0.0/16.0,  8.0/16.0,  2.0/16.0, 10.0/16.0],
    [12.0/16.0,  4.0/16.0, 14.0/16.0,  6.0/16.0],
    [ 3.0/16.0, 11.0/16.0,  1.0/16.0,  9.0/16.0],
    [15.0/16.0,  7.0/16.0, 13.0/16.0,  5.0/16.0],
];

pub fn dither_to_multi_palette(input_image: &RgbImage, palette: &MultiFilamentPalette) -> RgbImage {
    let (width, height) = input_image.dimensions();
    let mut output = RgbImage::new(width, height);

    // Ordered dithering with Bayer matrix - preserves edges better than Floyd-Steinberg
    for y in 0..height {
        for x in 0..width {
            let pixel = *input_image.get_pixel(x, y);

            // Get threshold from Bayer matrix
            let threshold = BAYER_MATRIX[(y % 4) as usize][(x % 4) as usize];

            // Convert to float and apply threshold
            let mut adjusted = [
                pixel[0] as f32 + threshold * 30.0,
                pixel[1] as f32 + threshold * 30.0,
                pixel[2] as f32 + threshold * 30.0,
            ];

            // Clamp to valid range
            for i in 0..3 {
                adjusted[i] = adjusted[i].clamp(0.0, 255.0);
            }

            let adjusted_rgb = Rgb([adjusted[0] as u8, adjusted[1] as u8, adjusted[2] as u8]);
            let best_entry = find_closest_palette_entry(&adjusted_rgb, palette);
            output.put_pixel(x, y, best_entry.color);
        }
    }

    output
}

fn find_closest_palette_entry<'a>(pixel: &Rgb<u8>, palette: &'a MultiFilamentPalette) -> &'a crate::color::PaletteEntry {
    palette.recipes.iter()
        .min_by(|a, b| {
            color_distance(pixel, &a.color).partial_cmp(&color_distance(pixel, &b.color)).unwrap()
        })
        .unwrap() // Palette should not be empty
}

fn color_distance(c1: &Rgb<u8>, c2: &Rgb<u8>) -> f32 {
    // Use simple Euclidean RGB distance - may work better for palette mixing
    let dr = c1[0] as f32 - c2[0] as f32;
    let dg = c1[1] as f32 - c2[1] as f32;
    let db = c1[2] as f32 - c2[2] as f32;
    (dr * dr + dg * dg + db * db).sqrt()
}

pub fn generate_color_image_objects(
    image: &RgbImage,
    palette: &MultiFilamentPalette,
    config: &PrintConfig,
    mask: Option<&GrayImage>,
) -> PrintObjects {
    let (width, height) = image.dimensions();
    let (pixel_width, pixel_height) = config.pixel_size(width, height);

    // Map colors to recipes - use exact matching since ordered dithering gives exact palette colors
    let mut color_to_recipe_idx: HashMap<Rgb<u8>, usize> = HashMap::new();
    for (idx, entry) in palette.recipes.iter().enumerate() {
        color_to_recipe_idx.insert(entry.color, idx);
    }

    let mut recipe_pixels: HashMap<usize, Vec<(u32, u32)>> = HashMap::new();
    let mut all_geom_pixels = Vec::new();

    for y in 0..height {
        for x in 0..width {
            if let Some(mask_img) = mask {
                if mask_img.get_pixel(x, y)[0] < 128 { continue; }
            }

            let pixel = *image.get_pixel(x, y);

            // Exact match - ordered dithering produces exact palette colors
            if let Some(&idx) = color_to_recipe_idx.get(&pixel) {
                recipe_pixels.entry(idx).or_default().push((x, y));
                all_geom_pixels.push((x, y));
            }
        }
    }

    let mut objects = PrintObjects::new();

    // 1. Black base for everything
    let mut black_mesh = Mesh::new();
    let black_rects = pixels_to_rectangles(&all_geom_pixels);
    for rect in black_rects {
        generate_box(
            &mut black_mesh.vertices,
            &mut black_mesh.triangles,
            rect.x as f32 * pixel_width, rect.y as f32 * pixel_height, 0.0,
            rect.width as f32 * pixel_width, rect.height as f32 * pixel_height, config.base_thickness,
        );
    }
    objects.add_mesh(black_mesh, "Black Base", "#000000");

    // 2. Mesh for each filament
    for (f_idx, filament) in palette.filaments.iter().enumerate() {
        let mut filament_mesh = Mesh::new();

        // This is tricky: recipes contain multiple filaments stacked.
        // We need to iterate over all recipes that include this filament and generate geometry at the correct Z-offset.
        // Wait, the order of filaments in the recipe determines the stacking order.

        for (&recipe_idx, pixels) in &recipe_pixels {
            let entry = &palette.recipes[recipe_idx];
            if entry.recipe.layers.len() > f_idx && entry.recipe.layers[f_idx] > 0 {
                // Determine Z-offset for this filament in this recipe
                // Assuming they stack in order 0, 1, 2...
                let mut z_offset = config.base_thickness;
                for i in 0..f_idx {
                    if entry.recipe.layers.len() > i {
                        z_offset += entry.recipe.layers[i] as f32 * config.layer_thickness;
                    }
                }

                let layer_height = entry.recipe.layers[f_idx] as f32 * config.layer_thickness;
                let rects = pixels_to_rectangles(pixels);
                for rect in rects {
                    generate_box(
                        &mut filament_mesh.vertices,
                        &mut filament_mesh.triangles,
                        rect.x as f32 * pixel_width, rect.y as f32 * pixel_height, z_offset,
                        rect.width as f32 * pixel_width, rect.height as f32 * pixel_height, layer_height,
                    );
                }
            }
        }
        
        if !filament_mesh.vertices.vertex.is_empty() {
            objects.add_mesh(filament_mesh, &format!("{} ({})", filament.name, filament.color_hex), &filament.color_hex);
        }
    }

    objects
}

// Fast rectangle finding using scanline algorithm - O(width * height) instead of O(n²)
fn pixels_to_rectangles(pixels: &[(u32, u32)]) -> Vec<Rectangle> {
    if pixels.is_empty() {
        return Vec::new();
    }

    // Find bounds
    let mut max_x = 0u32;
    let mut max_y = 0u32;
    for &(x, y) in pixels {
        max_x = max_x.max(x);
        max_y = max_y.max(y);
    }

    // Create 2D grid
    let width = max_x + 1;
    let height = max_y + 1;
    let mut grid = vec![vec![false; width as usize]; height as usize];
    for &(x, y) in pixels {
        grid[y as usize][x as usize] = true;
    }

    let mut rectangles = Vec::new();
    let mut visited = vec![vec![false; width as usize]; height as usize];

    for y in 0..height {
        for x in 0..width {
            if grid[y as usize][x as usize] && !visited[y as usize][x as usize] {
                // Find rectangle starting at (x, y)
                let mut rect_width = 0;
                while x + rect_width < width && grid[y as usize][(x + rect_width) as usize] && !visited[y as usize][(x + rect_width) as usize] {
                    rect_width += 1;
                }

                let mut rect_height = 0;
                let mut can_extend = true;
                while y + rect_height < height && can_extend {
                    for dx in 0..rect_width {
                        if !grid[(y + rect_height) as usize][(x + dx) as usize] || visited[(y + rect_height) as usize][(x + dx) as usize] {
                            can_extend = false;
                            break;
                        }
                    }
                    if can_extend {
                        rect_height += 1;
                    }
                }

                // Mark as visited
                for dy in 0..rect_height {
                    for dx in 0..rect_width {
                        visited[(y + dy) as usize][(x + dx) as usize] = true;
                    }
                }

                rectangles.push(Rectangle {
                    x,
                    y,
                    width: rect_width,
                    height: rect_height,
                });
            }
        }
    }

    rectangles
}

pub fn extract_palette_from_grid(
    image: &RgbImage,
    filaments: &[Filament],
    cols: u32,
    rows: u32,
) -> MultiFilamentPalette {
    let (width, height) = image.dimensions();
    let cell_width = width / cols;
    let cell_height = height / rows;
    
    let mut palette = MultiFilamentPalette::new(filaments.to_vec());
    
    for r in 0..rows {
        for c in 0..cols {
            // Sample center of cell with a small average
            let center_x = c * cell_width + cell_width / 2;
            let center_y = r * cell_height + cell_height / 2;
            
            let mut sum_r = 0u32;
            let mut sum_g = 0u32;
            let mut sum_b = 0u32;
            let mut count = 0u32;
            
            let sample_radius = (cell_width.min(cell_height) / 10).max(1);
            
            for dy in -(sample_radius as i32)..=sample_radius as i32 {
                for dx in -(sample_radius as i32)..=sample_radius as i32 {
                    let nx = center_x as i32 + dx;
                    let ny = center_y as i32 + dy;
                    if nx >= 0 && nx < width as i32 && ny >= 0 && ny < height as i32 {
                        let p = image.get_pixel(nx as u32, ny as u32);
                        sum_r += p[0] as u32;
                        sum_g += p[1] as u32;
                        sum_b += p[2] as u32;
                        count += 1;
                    }
                }
            }
            
            let avg_pixel = Rgb([
                (sum_r / count) as u8,
                (sum_g / count) as u8,
                (sum_b / count) as u8,
            ]);
            
            // Reconstruct recipe: c layers of filament 0, r layers of filament 1
            // (Assumes 2-filament grid for now)
            let recipe = ColorRecipe { layers: vec![c, r] };
            palette.recipes.push(crate::color::PaletteEntry {
                recipe,
                color: avg_pixel,
            });
        }
    }
    
    palette
}
