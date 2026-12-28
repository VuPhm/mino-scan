use std::io::Cursor;

use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, GenericImageView, Rgb, RgbImage};

use crate::types::{PdfBBox, PdfError, ScanFilterMode};

const MIN_PAPER_LUMA: f32 = 90.0;
const EDGE_LUMA: f32 = 25.0;

fn luma([r, g, b]: [f32; 3]) -> f32 {
    0.299 * r + 0.587 * g + 0.114 * b
}

fn estimate_local_illumination(rgb: &RgbImage) -> (usize, usize, Vec<[f32; 3]>) {
    let (w, h) = rgb.dimensions();
    let max_dim = w.max(h).max(1) as f32;
    let gw = ((w as f32 / max_dim) * 48.0).round().clamp(12.0, 48.0) as usize;
    let gh = ((h as f32 / max_dim) * 48.0).round().clamp(12.0, 48.0) as usize;

    let mut grid = vec![[0.0f32; 3]; gw * gh];
    let mut samples: Vec<(f32, [f32; 3])> = Vec::new();

    for gy in 0..gh {
        let y0 = ((gy as u64 * h as u64) / gh as u64) as u32;
        let y1 = ((((gy + 1) as u64 * h as u64) / gh as u64) as u32)
            .max(y0 + 1)
            .min(h);
        for gx in 0..gw {
            let x0 = ((gx as u64 * w as u64) / gw as u64) as u32;
            let x1 = ((((gx + 1) as u64 * w as u64) / gw as u64) as u32)
                .max(x0 + 1)
                .min(w);

            samples.clear();

            // Subsample large cells for speed while keeping accurate background estimation.
            let step_y = ((y1 - y0) / 16).max(1);
            let step_x = ((x1 - x0) / 16).max(1);

            let mut y = y0;
            while y < y1 {
                let mut x = x0;
                while x < x1 {
                    let [r, g, b] = rgb.get_pixel(x, y).0;
                    let rf = r as f32;
                    let gf = g as f32;
                    let bf = b as f32;
                    let luma = luma([rf, gf, bf]);
                    let max_c = r.max(g).max(b);
                    let min_c = r.min(g).min(b);
                    let chroma = max_c.saturating_sub(min_c);
                    if chroma < 32 && luma >= MIN_PAPER_LUMA {
                        samples.push((luma, [rf, gf, bf]));
                    }
                    x += step_x;
                }
                y += step_y;
            }

            if !samples.is_empty() {
                samples.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
                let take = ((samples.len() as f32 * 0.25).ceil() as usize).max(1);
                let mut sr = 0.0f32;
                let mut sg = 0.0f32;
                let mut sb = 0.0f32;
                for item in samples.iter().take(take) {
                    sr += item.1[0];
                    sg += item.1[1];
                    sb += item.1[2];
                }
                let inv = 1.0 / take as f32;
                grid[gy * gw + gx] = [sr * inv, sg * inv, sb * inv];
            }
        }
    }

    // Only fill cells with no paper samples. Never overwrite measured shadow levels.
    let mut dilated = grid.clone();
    for gy in 0..gh {
        let y0 = gy.saturating_sub(1);
        let y1 = (gy + 1).min(gh - 1);
        for gx in 0..gw {
            let x0 = gx.saturating_sub(1);
            let x1 = (gx + 1).min(gw - 1);
            if grid[gy * gw + gx] != [0.0; 3] {
                continue;
            }
            // If the entire neighborhood is ink, use a nominal white background.
            let mut best = [245.0; 3];
            let mut best_luma = 0.0;
            for ny in y0..=y1 {
                for nx in x0..=x1 {
                    let c = grid[ny * gw + nx];
                    let l = luma(c);
                    if l > best_luma {
                        best_luma = l;
                        best = c;
                    }
                }
            }
            dilated[gy * gw + gx] = best;
        }
    }

    // Smooth within each lighting region, excluding neighbors across a shadow edge.
    let mut cur = dilated;
    let mut next = vec![[0.0f32; 3]; gw * gh];
    for _ in 0..2 {
        for gy in 0..gh {
            let y0 = gy.saturating_sub(1);
            let y1 = (gy + 1).min(gh - 1);
            for gx in 0..gw {
                let x0 = gx.saturating_sub(1);
                let x1 = (gx + 1).min(gw - 1);
                let mut sr = 0.0f32;
                let mut sg = 0.0f32;
                let mut sb = 0.0f32;
                let center = luma(cur[gy * gw + gx]);
                let mut cnt = 0.0f32;
                for ny in y0..=y1 {
                    for nx in x0..=x1 {
                        let c = cur[ny * gw + nx];
                        if (luma(c) - center).abs() > EDGE_LUMA {
                            continue;
                        }
                        sr += c[0];
                        sg += c[1];
                        sb += c[2];
                        cnt += 1.0;
                    }
                }
                let inv = 1.0 / cnt;
                next[gy * gw + gx] = [sr * inv, sg * inv, sb * inv];
            }
        }
        std::mem::swap(&mut cur, &mut next);
    }

    (gw, gh, cur)
}

#[inline]
fn sample_grid_bilinear(
    gw: usize,
    gh: usize,
    grid: &[[f32; 3]],
    u: f32,
    v: f32,
    pixel: [u8; 3],
) -> [f32; 3] {
    let gx = (u * gw as f32 - 0.5).clamp(0.0, (gw - 1) as f32);
    let gy = (v * gh as f32 - 0.5).clamp(0.0, (gh - 1) as f32);
    let x0 = gx.floor() as usize;
    let y0 = gy.floor() as usize;
    let x1 = (x0 + 1).min(gw - 1);
    let y1 = (y0 + 1).min(gh - 1);
    let dx = gx - x0 as f32;
    let dy = gy - y0 as f32;

    let c00 = grid[y0 * gw + x0];
    let c10 = grid[y0 * gw + x1];
    let c01 = grid[y1 * gw + x0];
    let c11 = grid[y1 * gw + x1];

    let w00 = (1.0 - dx) * (1.0 - dy);
    let w10 = dx * (1.0 - dy);
    let w01 = (1.0 - dx) * dy;
    let w11 = dx * dy;

    let interpolated = [
        c00[0] * w00 + c10[0] * w10 + c01[0] * w01 + c11[0] * w11,
        c00[1] * w00 + c10[1] * w10 + c01[1] * w01 + c11[1] * w11,
        c00[2] * w00 + c10[2] * w10 + c01[2] * w01 + c11[2] * w11,
    ];

    // Interpolation can still straddle a step, especially in mixed diagonal cells.
    // Only correct neutral pixels corroborated by a nearby paper estimate.
    let [r, g, b] = pixel;
    if r.max(g).max(b) - r.min(g).min(b) < 32 {
        let level = luma(pixel.map(f32::from));
        if level >= MIN_PAPER_LUMA && luma(interpolated) - level > EDGE_LUMA {
            let x = gx.round() as usize;
            let y = gy.round() as usize;
            let mut best = interpolated;
            let mut distance = EDGE_LUMA;
            for ny in y.saturating_sub(1)..=(y + 1).min(gh - 1) {
                for nx in x.saturating_sub(1)..=(x + 1).min(gw - 1) {
                    let candidate = grid[ny * gw + nx];
                    let delta = (luma(candidate) - level).abs();
                    if delta < distance {
                        best = candidate;
                        distance = delta;
                    }
                }
            }
            return best;
        }
    }
    interpolated
}

fn apply_unsharp_mask_selective(rgb: &mut RgbImage, amount: f32) {
    let (w, h) = rgb.dimensions();
    if w < 3 || h < 3 {
        return;
    }
    let src = rgb.as_raw().clone();
    let dst = rgb.as_mut();
    let wu = w as usize;
    let hu = h as usize;
    let stride = wu * 3;

    for y in 1..(hu - 1) {
        let row_p = (y - 1) * stride;
        let row_c = y * stride;
        let row_n = (y + 1) * stride;
        for x in 1..(wu - 1) {
            let idx = row_c + x * 3;
            let cr = src[idx] as f32;
            let cg = src[idx + 1] as f32;
            let cb = src[idx + 2] as f32;
            let luma = 0.299 * cr + 0.587 * cg + 0.114 * cb;
            if luma >= 248.0 {
                continue;
            }
            for c in 0..3 {
                let sum = src[row_p + (x - 1) * 3 + c] as u32
                    + src[row_p + x * 3 + c] as u32
                    + src[row_p + (x + 1) * 3 + c] as u32
                    + src[row_c + (x - 1) * 3 + c] as u32
                    + src[row_c + x * 3 + c] as u32
                    + src[row_c + (x + 1) * 3 + c] as u32
                    + src[row_n + (x - 1) * 3 + c] as u32
                    + src[row_n + x * 3 + c] as u32
                    + src[row_n + (x + 1) * 3 + c] as u32;
                let blur = sum as f32 / 9.0;
                let orig = src[idx + c] as f32;
                let sharpened = (orig + amount * (orig - blur)).clamp(0.0, 255.0);
                dst[idx + c] = sharpened.round() as u8;
            }
        }
    }
}

/// Applies the requested scanner filter (`MagicColor`, `Original`, or `BlackAndWhite`).
pub fn apply_scan_filter(img: &DynamicImage, mode: ScanFilterMode) -> DynamicImage {
    let mut rgb = img.to_rgb8();
    if mode == ScanFilterMode::Original {
        return DynamicImage::ImageRgb8(rgb);
    }

    let (w, h) = rgb.dimensions();
    if w == 0 || h == 0 {
        return DynamicImage::ImageRgb8(rgb);
    }

    let (gw, gh, grid) = estimate_local_illumination(&rgb);
    let inv_w = 1.0 / w as f32;
    let inv_h = 1.0 / h as f32;

    for y in 0..h {
        let vf = (y as f32 + 0.5) * inv_h;
        for x in 0..w {
            let uf = (x as f32 + 0.5) * inv_w;
            let [r, g, b] = rgb.get_pixel(x, y).0;
            let bg = sample_grid_bilinear(gw, gh, &grid, uf, vf, [r, g, b]);

            let nr = ((r as f32 / bg[0].max(45.0)) * 255.0).clamp(0.0, 255.0);
            let ng = ((g as f32 / bg[1].max(45.0)) * 255.0).clamp(0.0, 255.0);
            let nb = ((b as f32 / bg[2].max(45.0)) * 255.0).clamp(0.0, 255.0);

            let out_px = match mode {
                ScanFilterMode::Original => Rgb([r, g, b]),
                ScanFilterMode::MagicColor => {
                    let max_c = nr.max(ng).max(nb);
                    let min_c = nr.min(ng).min(nb);
                    let chroma = max_c - min_c;
                    let luma = 0.299 * nr + 0.587 * ng + 0.114 * nb;

                    if luma > 215.0 && chroma < 26.0 {
                        Rgb([255, 255, 255])
                    } else if chroma >= 26.0 {
                        // Preserve colored stamps (red seals) and blue signatures with mild saturation boost.
                        let avg = (nr + ng + nb) / 3.0;
                        let boost = |c: f32| -> u8 {
                            let sat = avg + (c - avg) * 1.18;
                            let con = (sat - 135.0) * 1.10 + 135.0;
                            con.round().clamp(0.0, 255.0) as u8
                        };
                        Rgb([boost(nr), boost(ng), boost(nb)])
                    } else {
                        // Crisp contrast curve for dark printed text on whitened paper.
                        let t = (luma / 215.0).clamp(0.0, 1.0);
                        let scale = (t.powf(1.65) * 215.0) / luma.max(1.0);
                        Rgb([
                            (nr * scale).round().clamp(0.0, 255.0) as u8,
                            (ng * scale).round().clamp(0.0, 255.0) as u8,
                            (nb * scale).round().clamp(0.0, 255.0) as u8,
                        ])
                    }
                }
                ScanFilterMode::BlackAndWhite => {
                    let luma = 0.299 * nr + 0.587 * ng + 0.114 * nb;
                    let v = if luma > 205.0 {
                        255u8
                    } else {
                        let t = (luma / 205.0).clamp(0.0, 1.0);
                        (t.powf(1.85) * 205.0).round().clamp(0.0, 255.0) as u8
                    };
                    Rgb([v, v, v])
                }
            };
            rgb.put_pixel(x, y, out_px);
        }
    }

    if mode == ScanFilterMode::MagicColor {
        apply_unsharp_mask_selective(&mut rgb, 0.30);
    }

    DynamicImage::ImageRgb8(rgb)
}

/// Optional document cleanup: removes uneven shadows while preserving colored stamps and crisp text.
pub fn enhance_document_image(img: &DynamicImage) -> DynamicImage {
    apply_scan_filter(img, ScanFilterMode::MagicColor)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn magic_color_whitens_sharp_shadow_edges_and_preserves_ink() {
        for diagonal in [false, true] {
            let boundary = |y: u32| if diagonal { 360 + y / 2 } else { 480 };
            let page = RgbImage::from_fn(960, 480, |x, y| {
                Rgb(match (x, y) {
                    (680..=699, 200..=239) => [30, 30, 30],
                    (740..=779, 200..=239) => [180, 35, 30],
                    _ if x < boundary(y) => [245, 245, 242],
                    _ => [150, 150, 145],
                })
            });
            let out = enhance_document_image(&DynamicImage::ImageRgb8(page)).into_rgb8();
            for y in 0..out.height() {
                for offset in 4..=10 {
                    let x = boundary(y) + offset;
                    let pixel = out.get_pixel(x, y).0;
                    assert!(
                        pixel.iter().all(|&c| c >= 240),
                        "diagonal={diagonal}, ({x}, {y}): {pixel:?}"
                    );
                }
            }
            assert!(out.get_pixel(690, 220).0.iter().all(|&c| c <= 50));
            let [r, g, b] = out.get_pixel(760, 220).0.map(u16::from);
            assert!(r > g + 80 && r > b + 80);
        }
    }
}
