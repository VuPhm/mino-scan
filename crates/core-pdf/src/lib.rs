pub mod builder;
pub mod image_proc;
pub mod ops;
pub mod redactor;
pub mod scanner_cv;
pub mod types;

pub use builder::build_searchable_pdf;
pub use image_proc::{
    apply_scan_filter, burn_redaction_boxes, downscale_if_needed, encode_rgb_jpeg,
    enhance_document_image,
};
pub use ops::{extract_pages, merge_pdfs, rotate_page};
pub use redactor::{extract_page_images, extract_page_ocr_blocks, extract_page_text, redact_pdf};
pub use scanner_cv::{detect_document_quad, order_quad_points, warp_perspective, DocumentQuad, QuadPoint};
pub use types::{
    OcrTextLayerBlock, PageRedaction, PdfBBox, PdfBuildOptions, PdfError, ScanFilterMode,
    ScanPageInput,
};

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageFormat, Rgb, RgbImage};
    use lopdf::Document;
    use std::io::Cursor;

    fn make_synthetic_scan_png(width: u32, height: u32, ink_box: PdfBBox) -> Vec<u8> {
        let mut img = RgbImage::from_pixel(width, height, Rgb([250, 250, 250]));
        // Draw dark blue-ish ink strokes simulating printed text inside `ink_box`
        let x0 = (ink_box.x * width as f32) as u32;
        let y0 = (ink_box.y * height as f32) as u32;
        let x1 = ((ink_box.x + ink_box.width) * width as f32) as u32;
        let y1 = ((ink_box.y + ink_box.height) * height as f32) as u32;
        for y in y0..y1 {
            for x in x0..x1 {
                if (x + y) % 5 == 0 {
                    img.put_pixel(x, y, Rgb([20, 40, 120]));
                }
            }
        }
        let mut buf = Vec::new();
        img.write_to(&mut Cursor::new(&mut buf), ImageFormat::Png)
            .expect("png encode must succeed");
        buf
    }

    #[test]
    fn builds_searchable_pdf_and_performs_true_redaction() {
        let cccd_bbox = PdfBBox::new(0.15, 0.25, 0.50, 0.06);
        let header_bbox = PdfBBox::new(0.10, 0.08, 0.70, 0.07);
        let total_bbox = PdfBBox::new(0.10, 0.50, 0.60, 0.06);

        let png = make_synthetic_scan_png(600, 800, cccd_bbox);
        let page = ScanPageInput {
            image_bytes: png,
            ocr_blocks: vec![
                OcrTextLayerBlock {
                    text: "CĂN CƯỚC CÔNG DÂN".to_string(),
                    bbox: header_bbox,
                },
                OcrTextLayerBlock {
                    text: "079095012345".to_string(),
                    bbox: cccd_bbox,
                },
                OcrTextLayerBlock {
                    text: "Tổng thanh toán: 1.250.000đ".to_string(),
                    bbox: total_bbox,
                },
            ],
        };

        let pdf_bytes = build_searchable_pdf(&[page], PdfBuildOptions::default())
            .expect("searchable pdf build must succeed");

        // Verify text and OCR blocks are searchable with Vietnamese diacritics before redaction.
        let before_text = extract_page_text(&pdf_bytes, 1).expect("extract text before redaction");
        assert!(before_text.contains("CĂN CƯỚC CÔNG DÂN"));
        assert!(before_text.contains("079095012345"));
        assert!(before_text.contains("1.250.000đ"));

        let before_blocks =
            extract_page_ocr_blocks(&pdf_bytes, 1).expect("extract blocks before redaction");
        assert_eq!(before_blocks.len(), 3);
        assert_eq!(before_blocks[1].text, "079095012345");
        assert!((before_blocks[1].bbox.x - cccd_bbox.x).abs() < 1e-4);

        // Perform True Redaction over the CCCD bbox.
        let redacted_pdf = redact_pdf(
            &pdf_bytes,
            &[PageRedaction {
                page_number: 1,
                boxes: vec![cccd_bbox],
            }],
        )
        .expect("true redaction must succeed");

        // 1. Verify hidden text node for CCCD is 100% gone while other lines remain.
        let after_text = extract_page_text(&redacted_pdf, 1).expect("extract text after redaction");
        assert!(
            !after_text.contains("079095012345"),
            "redacted CCCD text still present: {after_text}"
        );
        assert!(after_text.contains("CĂN CƯỚC CÔNG DÂN"));
        assert!(after_text.contains("1.250.000đ"));

        let after_blocks =
            extract_page_ocr_blocks(&redacted_pdf, 1).expect("extract blocks after redaction");
        assert_eq!(after_blocks.len(), 2);
        assert!(!after_blocks.iter().any(|b| b.text.contains("079095012345")));

        // 2. Verify raw uncompressed PDF content stream bytes also do NOT contain UTF-16BE of CCCD.
        let doc = Document::load_mem(&redacted_pdf).unwrap();
        let (_, page_id) = doc.get_pages().into_iter().next().unwrap();
        let raw_content = doc.get_page_content(page_id).unwrap();
        let cccd_utf16be = builder::encode_utf16be("079095012345");
        let hex_needle = cccd_utf16be
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect::<String>();
        let raw_lossy = String::from_utf8_lossy(&raw_content).to_uppercase();
        assert!(
            !raw_lossy.contains(&hex_needle),
            "raw PDF content stream still contains redacted UTF-16BE hex!"
        );

        // 3. Verify embedded image pixels inside CCCD bbox are burned solid black, outside stay white.
        let images = extract_page_images(&redacted_pdf, 1).expect("extract image after redaction");
        assert_eq!(images.len(), 1);
        let img = image::load_from_memory(&images[0])
            .expect("decode embedded jpeg")
            .to_rgb8();

        let center_x = ((cccd_bbox.x + cccd_bbox.width * 0.5) * img.width() as f32) as u32;
        let center_y = ((cccd_bbox.y + cccd_bbox.height * 0.5) * img.height() as f32) as u32;
        let burned_px = img.get_pixel(center_x, center_y).0;
        assert!(
            burned_px[0] <= 5 && burned_px[1] <= 5 && burned_px[2] <= 5,
            "pixel inside redacted box was not burned black: {:?}",
            burned_px
        );

        let safe_px = img.get_pixel(20, 20).0;
        assert!(
            safe_px[0] >= 240 && safe_px[1] >= 240 && safe_px[2] >= 240,
            "unredacted background pixel corrupted: {:?}",
            safe_px
        );
    }

    #[test]
    fn merges_extracts_and_rotates_pages() {
        let png1 = make_synthetic_scan_png(300, 400, PdfBBox::new(0.2, 0.2, 0.2, 0.1));
        let png2 = make_synthetic_scan_png(300, 400, PdfBBox::new(0.3, 0.3, 0.2, 0.1));

        let pdf1 = build_searchable_pdf(
            &[ScanPageInput {
                image_bytes: png1,
                ocr_blocks: vec![OcrTextLayerBlock {
                    text: "Trang 1".into(),
                    bbox: PdfBBox::new(0.1, 0.1, 0.3, 0.05),
                }],
            }],
            PdfBuildOptions::default(),
        )
        .unwrap();

        let pdf2 = build_searchable_pdf(
            &[ScanPageInput {
                image_bytes: png2,
                ocr_blocks: vec![OcrTextLayerBlock {
                    text: "Trang 2".into(),
                    bbox: PdfBBox::new(0.1, 0.1, 0.3, 0.05),
                }],
            }],
            PdfBuildOptions::default(),
        )
        .unwrap();

        let merged = merge_pdfs(&[&pdf1, &pdf2]).expect("merge must succeed");
        let merged_doc = Document::load_mem(&merged).unwrap();
        assert_eq!(merged_doc.get_pages().len(), 2);
        assert!(extract_page_text(&merged, 1).unwrap().contains("Trang 1"));
        assert!(extract_page_text(&merged, 2).unwrap().contains("Trang 2"));

        let extracted = extract_pages(&merged, &[2]).expect("extract page 2");
        let ext_doc = Document::load_mem(&extracted).unwrap();
        assert_eq!(ext_doc.get_pages().len(), 1);
        assert!(extract_page_text(&extracted, 1).unwrap().contains("Trang 2"));

        let rotated = rotate_page(&extracted, 1, 90).expect("rotate page");
        let rot_doc = Document::load_mem(&rotated).unwrap();
        let (_, page_id) = rot_doc.get_pages().into_iter().next().unwrap();
        assert!(
            rot_doc
                .get_dictionary(page_id)
                .unwrap()
                .get(b"Rotate")
                .is_err(),
            "raster page rotation should bake rotation into pixels, not /Rotate"
        );
        let rot_imgs = extract_page_images(&rotated, 1).expect("extract rotated image");
        let rot_img = image::load_from_memory(&rot_imgs[0]).unwrap();
        assert_eq!(rot_img.width(), 400);
        assert_eq!(rot_img.height(), 300);

        let rot_blocks = extract_page_ocr_blocks(&rotated, 1).expect("extract rotated blocks");
        assert_eq!(rot_blocks.len(), 1);
        let b = rot_blocks[0].bbox;
        // Original bbox (0.1, 0.1, 0.3, 0.05) rotated 90 deg CW => (0.85, 0.1, 0.05, 0.3)
        assert!((b.x - 0.85).abs() < 1e-3, "got x={}", b.x);
        assert!((b.y - 0.10).abs() < 1e-3, "got y={}", b.y);
        assert!((b.width - 0.05).abs() < 1e-3, "got w={}", b.width);
        assert!((b.height - 0.30).abs() < 1e-3, "got h={}", b.height);
    }

    fn point_in_convex_quad(px: f32, py: f32, quad: [(f32, f32); 4]) -> bool {
        let mut sign = 0.0f32;
        for i in 0..4 {
            let a = quad[i];
            let b = quad[(i + 1) % 4];
            let cross = (b.0 - a.0) * (py - a.1) - (b.1 - a.1) * (px - a.0);
            if cross.abs() > 1e-5 {
                if sign == 0.0 {
                    sign = cross.signum();
                } else if cross.signum() != sign {
                    return false;
                }
            }
        }
        true
    }

    fn make_tilted_desk_document() -> (image::DynamicImage, [QuadPoint; 4]) {
        let w = 600u32;
        let h = 800u32;
        let mut img = RgbImage::from_pixel(w, h, Rgb([72, 52, 36])); // dark wooden desk

        let quad = [
            (0.18f32, 0.09f32), // tl
            (0.80f32, 0.12f32), // tr
            (0.86f32, 0.89f32), // br
            (0.14f32, 0.86f32), // bl
        ];

        for y in 0..h {
            let ny = y as f32 / (h - 1) as f32;
            for x in 0..w {
                let nx = x as f32 / (w - 1) as f32;
                if point_in_convex_quad(nx, ny, quad) {
                    let mut px = Rgb([242, 240, 236]);
                    // Synthetic dark text stripes inside the page
                    if (ny > 0.25 && ny < 0.27 || ny > 0.34 && ny < 0.36 || ny > 0.44 && ny < 0.46)
                        && nx > 0.22
                        && nx < 0.78
                        && (x / 6) % 2 == 0
                    {
                        px = Rgb([30, 30, 30]);
                    }
                    img.put_pixel(x, y, px);
                }
            }
        }

        let norm_quad = [
            QuadPoint::new(quad[0].0, quad[0].1),
            QuadPoint::new(quad[1].0, quad[1].1),
            QuadPoint::new(quad[2].0, quad[2].1),
            QuadPoint::new(quad[3].0, quad[3].1),
        ];
        (image::DynamicImage::ImageRgb8(img), norm_quad)
    }

    #[test]
    fn detects_tilted_document_quad_on_dark_desk() {
        let (img, truth) = make_tilted_desk_document();
        let detected = detect_document_quad(&img);
        assert!(
            detected.confidence > 0.6,
            "expected confident detection, got {}",
            detected.confidence
        );
        let got = detected.as_array();
        for i in 0..4 {
            let dx = (got[i].x - truth[i].x).abs();
            let dy = (got[i].y - truth[i].y).abs();
            assert!(
                dx < 0.04 && dy < 0.04,
                "corner {i} mismatch: got=({:.3},{:.3}) truth=({:.3},{:.3})",
                got[i].x,
                got[i].y,
                truth[i].x,
                truth[i].y
            );
        }
    }

    #[test]
    fn warps_perspective_to_a4_proportion() {
        let (img, truth) = make_tilted_desk_document();
        let warped = warp_perspective(&img, truth, Some(1000)).expect("warp must succeed");
        let ratio = warped.height() as f32 / warped.width() as f32;
        assert!(
            (ratio - std::f32::consts::SQRT_2).abs() < 0.03,
            "expected A4 aspect ratio ~1.4142, got {ratio:.4}"
        );
        let corner_paper = warped.get_pixel(25, 25).0;
        assert!(
            corner_paper[0] > 220 && corner_paper[1] > 220 && corner_paper[2] > 220,
            "warped corner should be paper white, got {:?}",
            corner_paper
        );
    }

    #[test]
    fn magic_color_removes_shadow_and_preserves_red_stamp() {
        let mut img = RgbImage::from_pixel(240, 240, Rgb([245, 245, 242]));
        // Right half has heavy lamp/hand shadow over paper
        for y in 0..240 {
            for x in 100..240 {
                img.put_pixel(x, y, Rgb([145, 145, 140]));
            }
        }
        // Dark text stroke inside shadowed area
        for y in 80..95 {
            for x in 120..180 {
                img.put_pixel(x, y, Rgb([30, 30, 30]));
            }
        }
        // Red circular stamp inside shadowed area
        for y in 140..190 {
            for x in 140..190 {
                let dx = x as i32 - 165;
                let dy = y as i32 - 165;
                if dx * dx + dy * dy <= 18 * 18 {
                    img.put_pixel(x, y, Rgb([190, 35, 35]));
                }
            }
        }

        let out = apply_scan_filter(&image::DynamicImage::ImageRgb8(img), ScanFilterMode::MagicColor)
            .to_rgb8();

        let shadow_paper = out.get_pixel(210, 40).0;
        assert!(
            shadow_paper[0] >= 245 && shadow_paper[1] >= 245 && shadow_paper[2] >= 245,
            "shadowed paper should become bright white, got {:?}",
            shadow_paper
        );

        let dark_ink = out.get_pixel(150, 88).0;
        assert!(
            dark_ink[0] <= 50 && dark_ink[1] <= 50 && dark_ink[2] <= 50,
            "dark text should remain crisp black, got {:?}",
            dark_ink
        );

        let red_stamp = out.get_pixel(165, 165).0;
        assert!(
            red_stamp[0] > red_stamp[1].saturating_add(80)
                && red_stamp[0] > red_stamp[2].saturating_add(80),
            "red stamp must stay vividly red, got {:?}",
            red_stamp
        );
    }

    #[test]
    fn searchable_pdf_has_cid_to_gid_map_identity() {
        let png = make_synthetic_scan_png(200, 280, PdfBBox::new(0.1, 0.2, 0.5, 0.08));
        let pdf = build_searchable_pdf(
            &[ScanPageInput {
                image_bytes: png,
                ocr_blocks: vec![OcrTextLayerBlock {
                    text: "Tiếng Việt".into(),
                    bbox: PdfBBox::new(0.1, 0.2, 0.5, 0.08),
                }],
            }],
            PdfBuildOptions::default(),
        )
        .unwrap();

        let doc = Document::load_mem(&pdf).unwrap();
        let found = doc.objects.values().any(|obj| {
            if let Ok(dict) = obj.as_dict() {
                if let Ok(sub) = dict.get(b"Subtype").and_then(|v| v.as_name()) {
                    if sub == b"CIDFontType2" {
                        return matches!(
                            dict.get(b"CIDToGIDMap").and_then(|v| v.as_name()),
                            Ok(b"Identity")
                        );
                    }
                }
            }
            false
        });
        assert!(found, "CIDFontType2 must specify /CIDToGIDMap /Identity");
    }
}
