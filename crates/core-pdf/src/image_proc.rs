use std::io::Cursor;

use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, GenericImageView, Rgb, RgbImage};

use crate::types::{PdfBBox, PdfError};

/// Optional document cleanup: brightens uneven paper background and increases contrast for dark text.
pub fn enhance_document_image(img: &DynamicImage) -> DynamicImage {
    let mut rgb = img.to_rgb8();
    for pixel in rgb.pixels_mut() {
        let [r, g, b] = pixel.0;
        let luma = (0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32) as u8;
        // Soft paper whitening for near-white background pixels while preserving colored stamps/seals.
        if luma > 205 {
            let max_c = r.max(g).max(b);
            let min_c = r.min(g).min(b);
            if max_c.saturating_sub(min_c) < 28 {
                *pixel = Rgb([255, 255, 255]);
                continue;
            }
        }
        // Mild contrast stretch for mid/dark ink pixels.
        let stretch = |v: u8| -> u8 {
            let f = (v as f32 - 128.0) * 1.12 + 128.0;
            f.clamp(0.0, 255.0) as u8
        };
        *pixel = Rgb([stretch(r), stretch(g), stretch(b)]);
    }
    DynamicImage::ImageRgb8(rgb)
}

/// Resizes image proportionally if its longest side exceeds `max_edge`.
pub fn downscale_if_needed(img: DynamicImage, max_edge: u32) -> DynamicImage {
    let (w, h) = img.dimensions();
    let longest = w.max(h);
    if longest <= max_edge || max_edge == 0 {
        return img;
    }
    let scale = max_edge as f32 / longest as f32;
    let new_w = ((w as f32 * scale).round() as u32).max(1);
    let new_h = ((h as f32 * scale).round() as u32).max(1);
    img.resize_exact(new_w, new_h, FilterType::Lanczos3)
}

/// Permanently burns solid black `(0, 0, 0)` pixels over every redaction box (with a 2px safety pad
/// so JPEG 8x8 DCT blocks cannot bleed edge pixels back out).
pub fn burn_redaction_boxes(img: &DynamicImage, boxes: &[PdfBBox]) -> RgbImage {
    let mut rgb = img.to_rgb8();
    let (w, h) = rgb.dimensions();
    let wf = w as f32;
    let hf = h as f32;
    let pad_px: u32 = 2;

    for b in boxes {
        if b.width <= 0.0 || b.height <= 0.0 {
            continue;
        }
        let x0 = ((b.x * wf).floor() as i64 - pad_px as i64).clamp(0, w as i64) as u32;
        let y0 = ((b.y * hf).floor() as i64 - pad_px as i64).clamp(0, h as i64) as u32;
        let x1 = (((b.x + b.width) * wf).ceil() as i64 + pad_px as i64).clamp(0, w as i64) as u32;
        let y1 = (((b.y + b.height) * hf).ceil() as i64 + pad_px as i64).clamp(0, h as i64) as u32;

        for y in y0..y1 {
            for x in x0..x1 {
                rgb.put_pixel(x, y, Rgb([0, 0, 0]));
            }
        }
    }

    rgb
}

/// Encodes an RGB image to JPEG bytes at the specified quality (`1..=100`).
pub fn encode_rgb_jpeg(rgb: &RgbImage, quality: u8) -> Result<Vec<u8>, PdfError> {
    let mut buf = Vec::new();
    let mut cursor = Cursor::new(&mut buf);
    let q = quality.clamp(1, 100);
    let mut encoder = JpegEncoder::new_with_quality(&mut cursor, q);
    encoder.encode(
        rgb.as_raw(),
        rgb.width(),
        rgb.height(),
        image::ExtendedColorType::Rgb8,
    )?;
    Ok(buf)
}
