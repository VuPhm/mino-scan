use std::collections::VecDeque;

use image::imageops::FilterType;
use image::{DynamicImage, GenericImageView, GrayImage, Rgb, RgbImage};
use serde::{Deserialize, Serialize};

use crate::types::PdfError;

const A4_RATIO: f32 = 1.414_213_56;
const DETECT_MAX_EDGE: u32 = 440;

/// Normalized 2D point in top-left coordinate space (`0.0..=1.0`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct QuadPoint {
    pub x: f32,
    pub y: f32,
}

impl QuadPoint {
    pub fn new(x: f32, y: f32) -> Self {
        Self {
            x: x.clamp(0.0, 1.0),
            y: y.clamp(0.0, 1.0),
        }
    }
}

/// Detected document quadrilateral in normalized `[0.0..=1.0]` coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DocumentQuad {
    pub top_left: QuadPoint,
    pub top_right: QuadPoint,
    pub bottom_right: QuadPoint,
    pub bottom_left: QuadPoint,
    pub confidence: f32,
}

impl DocumentQuad {
    pub fn full_frame(confidence: f32) -> Self {
        Self {
            top_left: QuadPoint::new(0.0, 0.0),
            top_right: QuadPoint::new(1.0, 0.0),
            bottom_right: QuadPoint::new(1.0, 1.0),
            bottom_left: QuadPoint::new(0.0, 1.0),
            confidence: confidence.clamp(0.0, 1.0),
        }
    }

    pub fn as_array(&self) -> [QuadPoint; 4] {
        [
            self.top_left,
            self.top_right,
            self.bottom_right,
            self.bottom_left,
        ]
    }
}

/// Orders 4 corner points as `[top_left, top_right, bottom_right, bottom_left]`.
pub fn order_quad_points(pts: [QuadPoint; 4]) -> [QuadPoint; 4] {
    let mut min_sum_idx = 0;
    let mut max_sum_idx = 0;
    for i in 1..4 {
        let s = pts[i].x + pts[i].y;
        if s < pts[min_sum_idx].x + pts[min_sum_idx].y {
            min_sum_idx = i;
        }
        if s > pts[max_sum_idx].x + pts[max_sum_idx].y {
            max_sum_idx = i;
        }
    }
    if min_sum_idx == max_sum_idx {
        return pts;
    }

    let mut remaining = Vec::with_capacity(2);
    for (i, &p) in pts.iter().enumerate() {
        if i != min_sum_idx && i != max_sum_idx {
            remaining.push(p);
        }
    }

    // `top_right` has smaller `y - x`, `bottom_left` has larger `y - x`.
    let (tr, bl) = if (remaining[0].y - remaining[0].x) <= (remaining[1].y - remaining[1].x) {
        (remaining[0], remaining[1])
    } else {
        (remaining[1], remaining[0])
    };

    [pts[min_sum_idx], tr, pts[max_sum_idx], bl]
}

fn gaussian_blur_3x3(gray: &GrayImage) -> GrayImage {
    let (w, h) = gray.dimensions();
    let mut out = GrayImage::new(w, h);
    let src = gray.as_raw();
    let dst = out.as_mut();
    let wu = w as usize;
    let hu = h as usize;

    for y in 0..hu {
        let y0 = y.saturating_sub(1);
        let y2 = (y + 1).min(hu - 1);
        for x in 0..wu {
            let x0 = x.saturating_sub(1);
            let x2 = (x + 1).min(wu - 1);
            let sum = src[y0 * wu + x0] as u32
                + 2 * src[y0 * wu + x] as u32
                + src[y0 * wu + x2] as u32
                + 2 * src[y * wu + x0] as u32
                + 4 * src[y * wu + x] as u32
                + 2 * src[y * wu + x2] as u32
                + src[y2 * wu + x0] as u32
                + 2 * src[y2 * wu + x] as u32
                + src[y2 * wu + x2] as u32;
            dst[y * wu + x] = (sum >> 4) as u8;
        }
    }
    out
}

fn otsu_threshold(gray: &GrayImage) -> u8 {
    let mut hist = [0u64; 256];
    for &p in gray.as_raw() {
        hist[p as usize] += 1;
    }
    let total = gray.as_raw().len() as f64;
    if total <= 0.0 {
        return 128;
    }
    let mut sum_all = 0.0f64;
    for (i, &c) in hist.iter().enumerate() {
        sum_all += (i as f64) * (c as f64);
    }

    let mut sum_bg = 0.0f64;
    let mut weight_bg = 0.0f64;
    let mut max_var = -1.0f64;
    let mut best_t = 128u8;

    for (t, &c) in hist.iter().enumerate() {
        weight_bg += c as f64;
        if weight_bg == 0.0 {
            continue;
        }
        let weight_fg = total - weight_bg;
        if weight_fg == 0.0 {
            break;
        }
        sum_bg += (t as f64) * (c as f64);
        let mean_bg = sum_bg / weight_bg;
        let mean_fg = (sum_all - sum_bg) / weight_fg;
        let diff = mean_bg - mean_fg;
        let between_var = weight_bg * weight_fg * diff * diff;
        if between_var > max_var {
            max_var = between_var;
            best_t = t as u8;
        }
    }
    best_t
}

fn dilate_3x3(mask: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut out = vec![0u8; w * h];
    for y in 0..h {
        let y0 = y.saturating_sub(1);
        let y1 = (y + 1).min(h - 1);
        for x in 0..w {
            let x0 = x.saturating_sub(1);
            let x1 = (x + 1).min(w - 1);
            let mut hit = 0u8;
            'outer: for ny in y0..=y1 {
                let row = ny * w;
                for nx in x0..=x1 {
                    if mask[row + nx] != 0 {
                        hit = 1;
                        break 'outer;
                    }
                }
            }
            out[y * w + x] = hit;
        }
    }
    out
}

fn erode_3x3(mask: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut out = vec![0u8; w * h];
    for y in 0..h {
        let y0 = y.saturating_sub(1);
        let y1 = (y + 1).min(h - 1);
        for x in 0..w {
            let x0 = x.saturating_sub(1);
            let x1 = (x + 1).min(w - 1);
            let mut all_set = 1u8;
            'outer: for ny in y0..=y1 {
                let row = ny * w;
                for nx in x0..=x1 {
                    if mask[row + nx] == 0 {
                        all_set = 0;
                        break 'outer;
                    }
                }
            }
            out[y * w + x] = all_set;
        }
    }
    out
}

fn cross(o: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0)
}

fn convex_hull(mut pts: Vec<(i32, i32)>) -> Vec<(f32, f32)> {
    if pts.len() < 3 {
        return pts.into_iter().map(|(x, y)| (x as f32, y as f32)).collect();
    }
    pts.sort_unstable();
    pts.dedup();
    if pts.len() < 3 {
        return pts.into_iter().map(|(x, y)| (x as f32, y as f32)).collect();
    }

    let mut lower: Vec<(f32, f32)> = Vec::new();
    for &(px, py) in &pts {
        let p = (px as f32, py as f32);
        while lower.len() >= 2 && cross(lower[lower.len() - 2], lower[lower.len() - 1], p) <= 0.0 {
            lower.pop();
        }
        lower.push(p);
    }

    let mut upper: Vec<(f32, f32)> = Vec::new();
    for &(px, py) in pts.iter().rev() {
        let p = (px as f32, py as f32);
        while upper.len() >= 2 && cross(upper[upper.len() - 2], upper[upper.len() - 1], p) <= 0.0 {
            upper.pop();
        }
        upper.push(p);
    }

    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

fn polygon_area(poly: &[(f32, f32)]) -> f32 {
    let n = poly.len();
    if n < 3 {
        return 0.0;
    }
    let mut sum = 0.0f32;
    for i in 0..n {
        let j = (i + 1) % n;
        sum += poly[i].0 * poly[j].1 - poly[j].0 * poly[i].1;
    }
    sum.abs() * 0.5
}

fn triangle_area(a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> f32 {
    ((b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)).abs() * 0.5
}

fn simplify_hull_to_quad(mut hull: Vec<(f32, f32)>) -> Option<[(f32, f32); 4]> {
    if hull.len() < 4 {
        return None;
    }
    while hull.len() > 4 {
        let n = hull.len();
        let mut min_idx = 0usize;
        let mut min_area = f32::MAX;
        for i in 0..n {
            let prev = hull[(i + n - 1) % n];
            let curr = hull[i];
            let next = hull[(i + 1) % n];
            let a = triangle_area(prev, curr, next);
            if a < min_area {
                min_area = a;
                min_idx = i;
            }
        }
        hull.remove(min_idx);
    }
    Some([hull[0], hull[1], hull[2], hull[3]])
}

/// Automatically detects the 4 corners of a document page against a desk/background surface.
/// Returns normalized `[top_left, top_right, bottom_right, bottom_left]` coordinates in `0.0..=1.0`,
/// or a safe full-frame fallback when no clear document boundary is detected.
pub fn detect_document_quad(img: &DynamicImage) -> DocumentQuad {
    let (orig_w, orig_h) = img.dimensions();
    if orig_w < 16 || orig_h < 16 {
        return DocumentQuad::full_frame(0.15);
    }

    let longest = orig_w.max(orig_h);
    let scale = if longest > DETECT_MAX_EDGE {
        DETECT_MAX_EDGE as f32 / longest as f32
    } else {
        1.0
    };
    let w = ((orig_w as f32 * scale).round() as u32).max(16);
    let h = ((orig_h as f32 * scale).round() as u32).max(16);
    let small = img.resize_exact(w, h, FilterType::Triangle).to_luma8();
    let blurred = gaussian_blur_3x3(&small);

    let wu = w as usize;
    let hu = h as usize;
    let total_px = wu * hu;
    let raw = blurred.as_raw();

    // Estimate outer border brightness (desk/surface) vs interior bright percentile (paper).
    let pad_x = ((wu as f32 * 0.04).round() as usize).max(1);
    let pad_y = ((hu as f32 * 0.04).round() as usize).max(1);
    let mut border_sum = 0u64;
    let mut border_cnt = 0u64;
    let mut interior_hist = [0u32; 256];
    let mut interior_cnt = 0u32;

    for y in 0..hu {
        let on_y_border = y < pad_y || y >= hu - pad_y;
        let row = y * wu;
        for x in 0..wu {
            let v = raw[row + x];
            if on_y_border || x < pad_x || x >= wu - pad_x {
                border_sum += v as u64;
                border_cnt += 1;
            } else {
                interior_hist[v as usize] += 1;
                interior_cnt += 1;
            }
        }
    }

    let border_mean = if border_cnt > 0 {
        border_sum as f32 / border_cnt as f32
    } else {
        0.0
    };

    let target_p75 = (interior_cnt as f32 * 0.75) as u32;
    let mut acc = 0u32;
    let mut interior_p75 = 255.0f32;
    for (i, &c) in interior_hist.iter().enumerate() {
        acc += c;
        if acc >= target_p75 {
            interior_p75 = i as f32;
            break;
        }
    }

    if interior_p75 - border_mean < 16.0 {
        return DocumentQuad::full_frame(0.15);
    }

    let t_otsu = otsu_threshold(&blurred) as f32;
    // Cap Otsu upward drift slightly if part of the page is under shadow while still above desk.
    let threshold = t_otsu.max(border_mean + 14.0).clamp(35.0, 235.0) as u8;

    let mut mask = vec![0u8; total_px];
    for (i, &v) in raw.iter().enumerate() {
        if v >= threshold {
            mask[i] = 1;
        }
    }

    // Morphological closing (2 iterations) to bridge text/stamps touching paper edges.
    for _ in 0..2 {
        mask = dilate_3x3(&mask, wu, hu);
    }
    for _ in 0..2 {
        mask = erode_3x3(&mask, wu, hu);
    }

    // 4-connected component BFS to find the largest valid paper region.
    let min_area = (total_px as f32 * 0.18) as usize;
    let max_area = (total_px as f32 * 0.96) as usize;
    let mut visited = vec![false; total_px];
    let mut queue = VecDeque::new();
    let mut best_boundary: Vec<(i32, i32)> = Vec::new();
    let mut best_area = 0usize;

    for start_y in 0..hu {
        for start_x in 0..wu {
            let start = start_y * wu + start_x;
            if mask[start] == 0 || visited[start] {
                continue;
            }
            visited[start] = true;
            queue.clear();
            queue.push_back((start_x, start_y));
            let mut comp_area = 0usize;
            let mut boundary: Vec<(i32, i32)> = Vec::new();

            while let Some((x, y)) = queue.pop_front() {
                comp_area += 1;
                let mut is_boundary = x == 0 || y == 0 || x + 1 == wu || y + 1 == hu;

                if x > 0 {
                    let n = y * wu + (x - 1);
                    if mask[n] == 0 {
                        is_boundary = true;
                    } else if !visited[n] {
                        visited[n] = true;
                        queue.push_back((x - 1, y));
                    }
                }
                if x + 1 < wu {
                    let n = y * wu + (x + 1);
                    if mask[n] == 0 {
                        is_boundary = true;
                    } else if !visited[n] {
                        visited[n] = true;
                        queue.push_back((x + 1, y));
                    }
                }
                if y > 0 {
                    let n = (y - 1) * wu + x;
                    if mask[n] == 0 {
                        is_boundary = true;
                    } else if !visited[n] {
                        visited[n] = true;
                        queue.push_back((x, y - 1));
                    }
                }
                if y + 1 < hu {
                    let n = (y + 1) * wu + x;
                    if mask[n] == 0 {
                        is_boundary = true;
                    } else if !visited[n] {
                        visited[n] = true;
                        queue.push_back((x, y + 1));
                    }
                }

                if is_boundary {
                    boundary.push((x as i32, y as i32));
                }
            }

            if comp_area >= min_area && comp_area <= max_area && comp_area > best_area {
                best_area = comp_area;
                best_boundary = boundary;
            }
        }
    }

    if best_area == 0 || best_boundary.len() < 4 {
        return DocumentQuad::full_frame(0.2);
    }

    let hull = convex_hull(best_boundary);
    let hull_area = polygon_area(&hull);
    if hull_area <= 1.0 {
        return DocumentQuad::full_frame(0.2);
    }

    let Some(quad_px) = simplify_hull_to_quad(hull) else {
        return DocumentQuad::full_frame(0.2);
    };
    let quad_area = polygon_area(&quad_px);
    let norm_quad_area = quad_area / (total_px as f32);
    let quad_hull_ratio = (quad_area / hull_area).min(1.0);
    let fill_ratio = (best_area as f32 / quad_area.max(1.0)).min(1.0);

    if norm_quad_area < 0.18 || quad_hull_ratio < 0.75 || best_area as f32 / quad_area.max(1.0) < 0.62 {
        return DocumentQuad::full_frame(0.2);
    }

    let wf = (w - 1).max(1) as f32;
    let hf = (h - 1).max(1) as f32;
    let norm_pts = [
        QuadPoint::new(quad_px[0].0 / wf, quad_px[0].1 / hf),
        QuadPoint::new(quad_px[1].0 / wf, quad_px[1].1 / hf),
        QuadPoint::new(quad_px[2].0 / wf, quad_px[2].1 / hf),
        QuadPoint::new(quad_px[3].0 / wf, quad_px[3].1 / hf),
    ];
    let [tl, tr, br, bl] = order_quad_points(norm_pts);
    let confidence = (fill_ratio * 0.6 + quad_hull_ratio * 0.4).clamp(0.0, 1.0);

    DocumentQuad {
        top_left: tl,
        top_right: tr,
        bottom_right: br,
        bottom_left: bl,
        confidence,
    }
}

fn dist(a: (f32, f32), b: (f32, f32)) -> f32 {
    let dx = a.0 - b.0;
    let dy = a.1 - b.1;
    (dx * dx + dy * dy).sqrt()
}

/// Solves an 8x8 linear system `A x = b` using Gaussian elimination with partial pivoting.
fn solve_8x8(mut a: [[f64; 8]; 8], mut b: [f64; 8]) -> Option<[f64; 8]> {
    for col in 0..8 {
        let mut pivot_row = col;
        let mut max_val = a[col][col].abs();
        for row in (col + 1)..8 {
            let v = a[row][col].abs();
            if v > max_val {
                max_val = v;
                pivot_row = row;
            }
        }
        if max_val < 1e-12 {
            return None;
        }
        if pivot_row != col {
            a.swap(col, pivot_row);
            b.swap(col, pivot_row);
        }
        let pivot = a[col][col];
        for row in (col + 1)..8 {
            let factor = a[row][col] / pivot;
            if factor == 0.0 {
                continue;
            }
            for k in col..8 {
                a[row][k] -= factor * a[col][k];
            }
            b[row] -= factor * b[col];
        }
    }

    let mut x = [0.0f64; 8];
    for row in (0..8).rev() {
        let mut sum = b[row];
        for col in (row + 1)..8 {
            sum -= a[row][col] * x[col];
        }
        x[row] = sum / a[row][row];
    }
    Some(x)
}

/// Computes 3x3 inverse projective homography mapping `dst[i] -> src[i]`.
fn compute_homography(dst: [(f64, f64); 4], src: [(f64, f64); 4]) -> Option<[f64; 9]> {
    let mut a = [[0.0f64; 8]; 8];
    let mut b = [0.0f64; 8];

    for i in 0..4 {
        let (u, v) = dst[i];
        let (x, y) = src[i];
        let r0 = i * 2;
        let r1 = r0 + 1;
        a[r0] = [u, v, 1.0, 0.0, 0.0, 0.0, -u * x, -v * x];
        b[r0] = x;
        a[r1] = [0.0, 0.0, 0.0, u, v, 1.0, -u * y, -v * y];
        b[r1] = y;
    }

    let h = solve_8x8(a, b)?;
    Some([h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7], 1.0])
}

fn sample_bilinear(rgb: &RgbImage, x: f32, y: f32) -> Rgb<u8> {
    let (w, h) = rgb.dimensions();
    let max_x = (w - 1) as f32;
    let max_y = (h - 1) as f32;
    let cx = x.clamp(0.0, max_x);
    let cy = y.clamp(0.0, max_y);

    let x0 = cx.floor() as u32;
    let y0 = cy.floor() as u32;
    let x1 = (x0 + 1).min(w - 1);
    let y1 = (y0 + 1).min(h - 1);
    let dx = cx - x0 as f32;
    let dy = cy - y0 as f32;

    let p00 = rgb.get_pixel(x0, y0).0;
    let p10 = rgb.get_pixel(x1, y0).0;
    let p01 = rgb.get_pixel(x0, y1).0;
    let p11 = rgb.get_pixel(x1, y1).0;

    let w00 = (1.0 - dx) * (1.0 - dy);
    let w10 = dx * (1.0 - dy);
    let w01 = (1.0 - dx) * dy;
    let w11 = dx * dy;

    let r = (p00[0] as f32 * w00 + p10[0] as f32 * w10 + p01[0] as f32 * w01 + p11[0] as f32 * w11)
        .round()
        .clamp(0.0, 255.0) as u8;
    let g = (p00[1] as f32 * w00 + p10[1] as f32 * w10 + p01[1] as f32 * w01 + p11[1] as f32 * w11)
        .round()
        .clamp(0.0, 255.0) as u8;
    let b = (p00[2] as f32 * w00 + p10[2] as f32 * w10 + p01[2] as f32 * w01 + p11[2] as f32 * w11)
        .round()
        .clamp(0.0, 255.0) as u8;

    Rgb([r, g, b])
}

/// Applies a 4-point projective perspective warp with bilinear interpolation.
/// Automatically snaps pages close to A4 proportions (`±12%`) to exact A4 ratio.
pub fn warp_perspective(
    img: &DynamicImage,
    quad: [QuadPoint; 4],
    max_edge_px: Option<u32>,
) -> Result<RgbImage, PdfError> {
    let rgb = img.to_rgb8();
    let (src_w, src_h) = rgb.dimensions();
    if src_w < 2 || src_h < 2 {
        return Err(PdfError::InvalidInput("Source image too small to warp".into()));
    }

    let ordered = order_quad_points(quad);
    let max_sx = (src_w - 1) as f32;
    let max_sy = (src_h - 1) as f32;

    let tl = (ordered[0].x.clamp(0.0, 1.0) * max_sx, ordered[0].y.clamp(0.0, 1.0) * max_sy);
    let tr = (ordered[1].x.clamp(0.0, 1.0) * max_sx, ordered[1].y.clamp(0.0, 1.0) * max_sy);
    let br = (ordered[2].x.clamp(0.0, 1.0) * max_sx, ordered[2].y.clamp(0.0, 1.0) * max_sy);
    let bl = (ordered[3].x.clamp(0.0, 1.0) * max_sx, ordered[3].y.clamp(0.0, 1.0) * max_sy);

    let mut out_wf = dist(tl, tr).max(dist(bl, br)).max(16.0);
    let mut out_hf = dist(tl, bl).max(dist(tr, br)).max(16.0);

    // Snap near-A4 aspect ratios (`±12%`) to exact A4 proportions (`1 : 1.4142`).
    if out_hf >= out_wf {
        let ratio = out_hf / out_wf;
        if (ratio - A4_RATIO).abs() / A4_RATIO <= 0.12 {
            out_hf = out_wf * A4_RATIO;
        }
    } else {
        let ratio = out_wf / out_hf;
        if (ratio - A4_RATIO).abs() / A4_RATIO <= 0.12 {
            out_wf = out_hf * A4_RATIO;
        }
    }

    if let Some(max_e) = max_edge_px {
        let longest = out_wf.max(out_hf);
        if max_e > 0 && longest > max_e as f32 {
            let s = max_e as f32 / longest;
            out_wf *= s;
            out_hf *= s;
        }
    }

    let out_w = (out_wf.round() as u32).max(16);
    let out_h = (out_hf.round() as u32).max(16);

    let dw = (out_w - 1) as f64;
    let dh = (out_h - 1) as f64;
    let dst_corners = [(0.0, 0.0), (dw, 0.0), (dw, dh), (0.0, dh)];
    let src_corners = [
        (tl.0 as f64, tl.1 as f64),
        (tr.0 as f64, tr.1 as f64),
        (br.0 as f64, br.1 as f64),
        (bl.0 as f64, bl.1 as f64),
    ];

    let h_mat = compute_homography(dst_corners, src_corners)
        .ok_or_else(|| PdfError::InvalidInput("Degenerate quadrilateral for perspective warp".into()))?;

    let mut out = RgbImage::new(out_w, out_h);
    for v in 0..out_h {
        let vf = v as f64;
        for u in 0..out_w {
            let uf = u as f64;
            let denom = h_mat[6] * uf + h_mat[7] * vf + h_mat[8];
            let sx = if denom.abs() > 1e-12 {
                (h_mat[0] * uf + h_mat[1] * vf + h_mat[2]) / denom
            } else {
                0.0
            };
            let sy = if denom.abs() > 1e-12 {
                (h_mat[3] * uf + h_mat[4] * vf + h_mat[5]) / denom
            } else {
                0.0
            };
            out.put_pixel(u, v, sample_bilinear(&rgb, sx as f32, sy as f32));
        }
    }

    Ok(out)
}
