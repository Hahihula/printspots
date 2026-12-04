use std::collections::HashSet;
use image::{Rgb, RgbImage};

// ── SVG color extraction ─────────────────────────────────────────────────────

/// Walk a usvg node tree and collect every solid fill/stroke color.
/// Gradient / pattern paints are intentionally skipped; the rasterized pixels
/// that result from them will be snapped to the nearest solid color.
pub fn extract_colors_from_svg(
    svg_data: &[u8],
) -> Result<Vec<Rgb<u8>>, Box<dyn std::error::Error>> {
    let options = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_data(svg_data, &options)?;

    let mut seen: HashSet<[u8; 3]> = HashSet::new();
    collect_group_colors(tree.root(), &mut seen);

    Ok(seen.into_iter().map(Rgb).collect())
}

fn collect_group_colors(group: &resvg::usvg::Group, out: &mut HashSet<[u8; 3]>) {
    for node in group.children() {
        match node {
            resvg::usvg::Node::Path(path) => {
                if let Some(fill) = path.fill() {
                    if let resvg::usvg::Paint::Color(c) = fill.paint() {
                        out.insert([c.red, c.green, c.blue]);
                    }
                }
                if let Some(stroke) = path.stroke() {
                    if let resvg::usvg::Paint::Color(c) = stroke.paint() {
                        out.insert([c.red, c.green, c.blue]);
                    }
                }
            }
            resvg::usvg::Node::Group(g) => collect_group_colors(g, out),
            _ => {}
        }
    }
}

// ── Raster color extraction (k-means) ────────────────────────────────────────

/// Extract `k` dominant colors from a pixel list using Lloyd's k-means algorithm.
/// Uses a greedy spread initialization (similar to k-means++) for stable results.
pub fn extract_dominant_colors(pixels: &[Rgb<u8>], k: usize) -> Vec<Rgb<u8>> {
    if pixels.is_empty() {
        return vec![];
    }
    let k = k.clamp(1, pixels.len());

    // Subsample for speed: target at most 10 000 representative pixels.
    let step = (pixels.len() / 10_000).max(1);
    let samples: Vec<[f32; 3]> = pixels
        .iter()
        .step_by(step)
        .map(|p| [p[0] as f32, p[1] as f32, p[2] as f32])
        .collect();

    let mut centroids = spread_init(&samples, k);

    // Lloyd's iterations
    for _ in 0..25 {
        let mut sums = vec![[0.0f64; 3]; k];
        let mut counts = vec![0u64; k];

        for px in &samples {
            let i = nearest_idx(px, &centroids);
            sums[i][0] += px[0] as f64;
            sums[i][1] += px[1] as f64;
            sums[i][2] += px[2] as f64;
            counts[i] += 1;
        }

        for i in 0..k {
            if counts[i] > 0 {
                centroids[i] = [
                    (sums[i][0] / counts[i] as f64) as f32,
                    (sums[i][1] / counts[i] as f64) as f32,
                    (sums[i][2] / counts[i] as f64) as f32,
                ];
            }
        }
    }

    centroids
        .iter()
        .map(|c| Rgb([c[0].round() as u8, c[1].round() as u8, c[2].round() as u8]))
        .collect()
}

// ── Pixel snapping ────────────────────────────────────────────────────────────

/// Replace every pixel in `img` with the nearest color in `palette`.
pub fn snap_to_palette(img: &RgbImage, palette: &[Rgb<u8>]) -> RgbImage {
    if palette.is_empty() {
        return img.clone();
    }
    RgbImage::from_fn(img.width(), img.height(), |x, y| {
        snap_pixel(img.get_pixel(x, y), palette)
    })
}

/// Return the palette color closest to `pixel` by squared Euclidean RGB distance.
pub fn snap_pixel(pixel: &Rgb<u8>, palette: &[Rgb<u8>]) -> Rgb<u8> {
    *palette
        .iter()
        .min_by_key(|c| rgb_dist_sq(pixel, c))
        .unwrap()
}

// ── Internals ─────────────────────────────────────────────────────────────────

fn rgb_dist_sq(a: &Rgb<u8>, b: &Rgb<u8>) -> u32 {
    let dr = a[0] as i32 - b[0] as i32;
    let dg = a[1] as i32 - b[1] as i32;
    let db = a[2] as i32 - b[2] as i32;
    (dr * dr + dg * dg + db * db) as u32
}

fn dist_sq_f32(a: &[f32; 3], b: &[f32; 3]) -> f32 {
    let dr = a[0] - b[0];
    let dg = a[1] - b[1];
    let db = a[2] - b[2];
    dr * dr + dg * dg + db * db
}

fn nearest_idx(px: &[f32; 3], centroids: &[[f32; 3]]) -> usize {
    centroids
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| {
            dist_sq_f32(px, a)
                .partial_cmp(&dist_sq_f32(px, b))
                .unwrap()
        })
        .map(|(i, _)| i)
        .unwrap()
}

/// Greedy spread initialization: each new centroid is the sample farthest
/// from all already-chosen centroids.
fn spread_init(samples: &[[f32; 3]], k: usize) -> Vec<[f32; 3]> {
    let mut centroids = vec![samples[0]];
    for _ in 1..k {
        let next = *samples
            .iter()
            .max_by(|a, b| {
                // min distance from a (resp. b) to any existing centroid
                let da = centroids
                    .iter()
                    .map(|c| dist_sq_f32(a, c))
                    .fold(f32::MAX, f32::min);
                let db = centroids
                    .iter()
                    .map(|c| dist_sq_f32(b, c))
                    .fold(f32::MAX, f32::min);
                da.partial_cmp(&db).unwrap()
            })
            .unwrap();
        centroids.push(next);
    }
    centroids
}
