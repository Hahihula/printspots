use image::{GrayImage, Rgb, RgbImage};
use threemf::{model::{Triangle, Vertex}, Mesh};

use crate::common::Rectangle;
use crate::mesh::generate_box;
use crate::utils::PrintObjects;
use super::LabelConfig;

/// Build one flat-extruded `Mesh` per palette color and return them as a `PrintObjects`.
///
/// Each pixel becomes a box of size (pixel_w × pixel_h × thickness_mm) at z = 0.
/// Contiguous same-color pixels are merged into rectangles to keep mesh complexity low.
pub fn generate_label_objects(
    snapped_img: &RgbImage,
    alpha_mask: Option<&GrayImage>,
    palette: &[Rgb<u8>],
    config: &LabelConfig,
) -> PrintObjects {
    let (width, height) = snapped_img.dimensions();
    let (pixel_w, pixel_h) = config.pixel_size(width, height);

    let mut objects = PrintObjects::new();

    for color in palette {
        let color_val = *color;
        let mut pixels: Vec<(u32, u32)> = Vec::new();

        for y in 0..height {
            for x in 0..width {
                // Skip masked-out (transparent) pixels
                if let Some(mask) = alpha_mask {
                    if mask.get_pixel(x, y)[0] < 128 {
                        continue;
                    }
                }
                if *snapped_img.get_pixel(x, y) == color_val {
                    pixels.push((x, y));
                }
            }
        }

        if pixels.is_empty() {
            continue;
        }

        let rects = pixels_to_rectangles(&pixels, width, height);
        let mut mesh = Mesh::new();

        for rect in rects {
            generate_box(
                &mut mesh.vertices,
                &mut mesh.triangles,
                rect.x as f32 * pixel_w,
                rect.y as f32 * pixel_h,
                0.0,
                rect.width as f32 * pixel_w,
                rect.height as f32 * pixel_h,
                config.thickness_mm,
            );
        }

        let hex = format!("#{:02X}{:02X}{:02X}", color_val[0], color_val[1], color_val[2]);
        objects.add_mesh(mesh, &hex, &hex);
    }

    objects
}

/// Pack a set of pixels into non-overlapping axis-aligned rectangles.
///
/// Uses a grid-based scanline algorithm: O(width × height) time, which is
/// faster than the HashSet approach used in the grayscale generator.
fn pixels_to_rectangles(pixels: &[(u32, u32)], img_w: u32, img_h: u32) -> Vec<Rectangle> {
    if pixels.is_empty() {
        return Vec::new();
    }

    // Build a flat boolean grid bounded by the image dimensions.
    let mut grid = vec![false; (img_w * img_h) as usize];
    for &(x, y) in pixels {
        grid[(y * img_w + x) as usize] = true;
    }

    let mut visited = vec![false; (img_w * img_h) as usize];
    let mut rectangles = Vec::new();

    for y in 0..img_h {
        for x in 0..img_w {
            let idx = (y * img_w + x) as usize;
            if !grid[idx] || visited[idx] {
                continue;
            }

            // Expand right as far as possible
            let mut rect_w = 0u32;
            while x + rect_w < img_w {
                let i = (y * img_w + x + rect_w) as usize;
                if grid[i] && !visited[i] {
                    rect_w += 1;
                } else {
                    break;
                }
            }

            // Expand down as long as every cell in the current width is available
            let mut rect_h = 0u32;
            'expand: loop {
                if y + rect_h >= img_h {
                    break;
                }
                for dx in 0..rect_w {
                    let i = ((y + rect_h) * img_w + x + dx) as usize;
                    if !grid[i] || visited[i] {
                        break 'expand;
                    }
                }
                rect_h += 1;
            }

            // Mark the rectangle as visited
            for dy in 0..rect_h {
                for dx in 0..rect_w {
                    visited[((y + dy) * img_w + x + dx) as usize] = true;
                }
            }

            rectangles.push(Rectangle {
                x,
                y,
                width: rect_w,
                height: rect_h,
            });
        }
    }

    rectangles
}

// ── Double-sided support ──────────────────────────────────────────────────────

/// For each mesh in `objects`, create an X-mirrored copy placed in the back
/// half of the label (z = total_thickness/2 … total_thickness), then merge
/// front and back into one mesh per color.
///
/// The transform applied to every back vertex is:
///   x' = label_width_mm - x   (mirrors the design left↔right)
///   z' = total_thickness - z   (places it in the back half)
///
/// Two reflections together preserve winding order, so normals stay outward
/// with no triangle-index changes required.
///
/// Result: when you physically flip the printed object (rotating around the
/// vertical axis), the natural X-flip from the rotation undoes the X-mirror,
/// and you see the same design on both sides.
pub fn add_back_side(objects: &mut PrintObjects, label_width_mm: f32, total_thickness: f32) {
    for named in &mut objects.meshes {
        let back = mirror_mesh_for_back(&named.mesh, label_width_mm, total_thickness);
        named.mesh = merge_meshes(&named.mesh, &back);
    }
}

/// X-mirror every vertex and shift it into the back half of the label:
///   x' = label_width - x
///   y' = y
///   z' = z + total_thickness/2
///
/// A single X-reflection reverses triangle winding, so v2 and v3 are swapped
/// to restore outward-facing normals.
fn mirror_mesh_for_back(mesh: &Mesh, label_width_mm: f32, total_thickness: f32) -> Mesh {
    let half_t = total_thickness as f64 / 2.0;
    let mut out = Mesh::new();

    for v in &mesh.vertices.vertex {
        out.vertices.vertex.push(Vertex {
            x: label_width_mm as f64 - v.x,
            y: v.y,
            z: v.z + half_t,
        });
    }

    for t in &mesh.triangles.triangle {
        out.triangles.triangle.push(Triangle {
            v1: t.v1,
            v2: t.v3,
            v3: t.v2,
        });
    }

    out
}

/// Combine two meshes into one, offsetting the second mesh's vertex indices.
fn merge_meshes(a: &Mesh, b: &Mesh) -> Mesh {
    let mut out = Mesh::new();
    let offset = a.vertices.vertex.len();

    for v in &a.vertices.vertex {
        out.vertices.vertex.push(v.clone());
    }
    for t in &a.triangles.triangle {
        out.triangles.triangle.push(t.clone());
    }

    for v in &b.vertices.vertex {
        out.vertices.vertex.push(v.clone());
    }
    for t in &b.triangles.triangle {
        out.triangles.triangle.push(Triangle {
            v1: t.v1 + offset,
            v2: t.v2 + offset,
            v3: t.v3 + offset,
        });
    }

    out
}
