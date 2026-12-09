use anyhow::{Result, anyhow, ensure};
use cpui::Bitmap;
use image::{ImageDecoder, RgbaImage};
use std::{fs::File, io::BufReader, path::Path};

const MAX_WIDTH: u32 = 1024;
const MAX_HEIGHT: u32 = 384;

pub fn decode_bitmap(path: &Path) -> Result<Bitmap> {
    let image = decode(path)?;
    let (width, height) = image.dimensions();
    Bitmap::from_rgba(width, height, image.into_raw())
        .ok_or_else(|| anyhow!("invalid decoded preview dimensions"))
}

pub fn contain_size(bitmap: &Bitmap, max_w: f32, max_h: f32) -> (f32, f32) {
    let (bw, bh) = bitmap.size();
    if bw == 0 || bh == 0 || max_w <= 0.0 || max_h <= 0.0 {
        return (max_w.max(1.0), max_h.max(1.0));
    }
    let scale = (max_w / bw as f32).min(max_h / bh as f32).min(1.0);
    (
        (bw as f32 * scale).round().max(1.0),
        (bh as f32 * scale).round().max(1.0),
    )
}

fn decode(path: &Path) -> Result<RgbaImage> {
    let reader = image::ImageReader::open(path)?.with_guessed_format()?;
    if reader.format() == Some(image::ImageFormat::Png)
        && let Some(preview) = decode_png(path)?
    {
        return Ok(preview);
    }
    let mut decoder = reader.into_decoder()?;
    let orientation = decoder.orientation()?;
    let mut decoded = image::DynamicImage::from_decoder(decoder)?;
    decoded.apply_orientation(orientation);
    Ok(decoded.thumbnail(MAX_WIDTH, MAX_HEIGHT).into_rgba8())
}

fn decode_png(path: &Path) -> Result<Option<RgbaImage>> {
    let mut decoder = png::Decoder::new(BufReader::new(File::open(path)?));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info()?;
    let info = reader.info();
    if info.interlaced {
        return Ok(None);
    }
    let (width, height) = (info.width, info.height);
    let factor = (MAX_WIDTH as f64 / f64::from(width))
        .min(MAX_HEIGHT as f64 / f64::from(height))
        .min(1.0);
    let output_width = (f64::from(width) * factor).round().max(1.0) as u32;
    let output_height = (f64::from(height) * factor).round().max(1.0) as u32;
    let (color, _) = reader.output_color_type();
    let mut preview = RgbaImage::new(output_width, output_height);
    let samples: Vec<_> = (0..output_width)
        .map(|x| sample(x, width, output_width) as usize * color.samples())
        .collect();
    let mut y = 0;
    // Desktop captures are non-interlaced PNGs. Only a scanline and the preview
    // need to be in memory, even when the capture spans several monitors.
    for input_y in 0..height {
        let row = reader
            .next_row()?
            .ok_or_else(|| anyhow!("incomplete PNG preview"))?;
        if input_y != sample(y, height, output_height) {
            continue;
        }
        for (output_x, &x) in samples.iter().enumerate() {
            let row = &row.data()[x..];
            let pixel = match color {
                png::ColorType::Grayscale => [row[0], row[0], row[0], 255],
                png::ColorType::GrayscaleAlpha => [row[0], row[0], row[0], row[1]],
                png::ColorType::Rgb => [row[0], row[1], row[2], 255],
                png::ColorType::Rgba => [row[0], row[1], row[2], row[3]],
                png::ColorType::Indexed => unreachable!("normalize_to_color8 expands palettes"),
            };
            preview.put_pixel(output_x as u32, y, image::Rgba(pixel));
        }
        y += 1;
    }
    ensure!(y == output_height, "incomplete PNG preview");
    Ok(Some(preview))
}

fn sample(pixel: u32, input: u32, output: u32) -> u32 {
    (((u64::from(pixel) * 2 + 1) * u64::from(input)) / (u64::from(output) * 2)) as u32
}
