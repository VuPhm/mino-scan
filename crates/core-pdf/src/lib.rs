pub mod builder;
pub mod image_proc;
pub mod ops;
pub mod redactor;
pub mod types;

pub use builder::build_searchable_pdf;
pub use image_proc::{burn_redaction_boxes, downscale_if_needed, encode_rgb_jpeg, enhance_document_image};
pub use ops::{extract_pages, merge_pdfs, rotate_page};
pub use redactor::{extract_page_images, extract_page_ocr_blocks, extract_page_text, redact_pdf};
pub use types::{OcrTextLayerBlock, PageRedaction, PdfBBox, PdfBuildOptions, PdfError, ScanPageInput};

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
        let rot_val = rot_doc
            .get_dictionary(page_id)
            .unwrap()
            .get(b"Rotate")
            .unwrap()
            .as_i64()
            .unwrap();
        assert_eq!(rot_val, 90);
    }
}
