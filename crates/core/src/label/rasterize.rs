use image::{GrayImage, Luma, Rgb, RgbImage};

/// Return the natural pixel dimensions declared in the SVG viewBox / width+height attributes.
pub fn svg_natural_size(svg_data: &[u8]) -> Result<(u32, u32), Box<dyn std::error::Error>> {
    let options = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_data(svg_data, &options)?;
    let size = tree.size();
    Ok((size.width().round() as u32, size.height().round() as u32))
}

/// Rasterize an SVG at the requested pixel dimensions.
///
/// Returns:
/// - `RgbImage`: RGB pixels (transparent areas are set to white but masked out)
/// - `GrayImage`: alpha mask — pixels with alpha < 128 should be skipped in mesh generation
pub fn rasterize_svg(
    svg_data: &[u8],
    width: u32,
    height: u32,
) -> Result<(RgbImage, GrayImage), Box<dyn std::error::Error>> {
    let options = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_data(svg_data, &options)?;

    // Pixmap is zero-initialized (transparent black).
    let mut pixmap = resvg::tiny_skia::Pixmap::new(width, height)
        .ok_or("SVG pixmap allocation failed (zero dimensions?)")?;

    let svg_size = tree.size();
    let scale_x = width as f32 / svg_size.width();
    let scale_y = height as f32 / svg_size.height();
    let transform = resvg::tiny_skia::Transform::from_scale(scale_x, scale_y);

    resvg::render(&tree, transform, &mut pixmap.as_mut());

    // tiny-skia stores pre-multiplied RGBA bytes (R, G, B, A order).
    let raw = pixmap.data();
    let mut rgb_img = RgbImage::new(width, height);
    let mut alpha_mask = GrayImage::new(width, height);

    for y in 0..height {
        for x in 0..width {
            let i = ((y * width + x) * 4) as usize;
            let a = raw[i + 3];
            let (r, g, b) = if a > 0 {
                // Un-premultiply alpha
                let inv = 255.0 / a as f32;
                (
                    (raw[i] as f32 * inv).min(255.0) as u8,
                    (raw[i + 1] as f32 * inv).min(255.0) as u8,
                    (raw[i + 2] as f32 * inv).min(255.0) as u8,
                )
            } else {
                (255, 255, 255) // fully transparent → white placeholder
            };
            rgb_img.put_pixel(x, y, Rgb([r, g, b]));
            alpha_mask.put_pixel(x, y, Luma([a]));
        }
    }

    Ok((rgb_img, alpha_mask))
}
