use image::{ImageBuffer, Rgb, RgbImage};

use crate::grayscale::ColorPalette;

/// Perceived brightness (ITU-R BT.601 luma), 0 to 255.
pub fn luminance(pixel: &Rgb<u8>) -> f32 {
    0.299 * pixel[0] as f32 + 0.587 * pixel[1] as f32 + 0.114 * pixel[2] as f32
}

/// Floyd-Steinberg dither an image onto the palette's colors by brightness.
///
/// Matching by brightness rather than RGB distance works for any two filaments, for example a
/// palette from red to pink, where the photo's colors are nowhere near the palette's.
pub fn dither_to_palette(input_image: &RgbImage, palette: &ColorPalette) -> RgbImage {
    let (width, height) = input_image.dimensions();
    let levels: Vec<(f32, Rgb<u8>)> = palette.colors.iter().map(|color| (luminance(color), *color)).collect();
    let mut brightness: Vec<f32> = input_image.pixels().map(luminance).collect();
    let mut output = RgbImage::new(width, height);
    let index = |x: u32, y: u32| (y * width + x) as usize;

    for y in 0..height {
        for x in 0..width {
            let value = brightness[index(x, y)];
            // The first of equally close levels wins, so the result is reproducible.
            let Some(&(level, color)) = levels
                .iter()
                .min_by(|a, b| (a.0 - value).abs().total_cmp(&(b.0 - value).abs()))
            else {
                return output;
            };
            output.put_pixel(x, y, color);

            let error = value - level;
            let mut spread = |dx: i32, dy: i32, factor: f32| {
                let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                if nx >= 0 && nx < width as i32 && ny >= 0 && ny < height as i32 {
                    let target = &mut brightness[index(nx as u32, ny as u32)];
                    *target = (*target + error * factor).clamp(0.0, 255.0);
                }
            };
            spread(1, 0, 7.0 / 16.0);
            spread(-1, 1, 3.0 / 16.0);
            spread(0, 1, 5.0 / 16.0);
            spread(1, 1, 1.0 / 16.0);
        }
    }

    output
}

pub fn to_grayscale(image: &RgbImage) -> RgbImage {
    let (width, height) = image.dimensions();
    let mut grayscale = ImageBuffer::new(width, height);

    for (x, y, pixel) in image.enumerate_pixels() {
        let gray = luminance(pixel) as u8;
        grayscale.put_pixel(x, y, Rgb([gray, gray, gray]));
    }

    grayscale
}

pub fn mirror_image(image: &RgbImage) -> RgbImage {
    let (width, height) = image.dimensions();
    let mut mirrored_image = ImageBuffer::new(width, height);

    for y in 0..height {
        for x in 0..width {
            let p = image.get_pixel(x, y);
            mirrored_image.put_pixel(width - 1 - x, y, *p);
        }
    }
    mirrored_image
}

#[cfg(test)]
mod tests {
    use super::*;

    fn palette(colors: &[[u8; 3]]) -> ColorPalette {
        ColorPalette {
            colors: colors.iter().map(|c| Rgb(*c)).collect(),
            layer_counts: (0..colors.len() as u32).collect(),
            ..ColorPalette::fake(1)
        }
    }

    #[test]
    fn colored_palettes_match_by_brightness() {
        // Red filament under white: more layers of white look lighter.
        let red_to_pink = palette(&[[150, 0, 0], [200, 90, 90], [250, 200, 200]]);
        let image = RgbImage::from_fn(3, 1, |x, _| match x {
            0 => Rgb([10, 10, 10]),
            1 => Rgb([110, 110, 110]),
            _ => Rgb([240, 240, 240]),
        });
        let dithered = dither_to_palette(&image, &red_to_pink);
        assert_eq!(dithered.get_pixel(0, 0), &Rgb([150, 0, 0]));
        assert_eq!(dithered.get_pixel(2, 0), &Rgb([250, 200, 200]));
    }

    #[test]
    fn a_light_base_under_a_dark_top_also_works() {
        let white_to_black = palette(&[[250, 250, 250], [120, 120, 120], [20, 20, 20]]);
        let image = RgbImage::from_pixel(1, 1, Rgb([25, 25, 25]));
        assert_eq!(dither_to_palette(&image, &white_to_black).get_pixel(0, 0), &Rgb([20, 20, 20]));
    }

    #[test]
    fn dithering_keeps_average_brightness() {
        let black_white = palette(&[[0, 0, 0], [255, 255, 255]]);
        let image = RgbImage::from_pixel(32, 32, Rgb([64, 64, 64]));
        let dithered = dither_to_palette(&image, &black_white);
        let white = dithered.pixels().filter(|p| p[0] == 255).count() as f32 / (32.0 * 32.0);
        assert!((white - 0.25).abs() < 0.03, "{white}");
    }
}
