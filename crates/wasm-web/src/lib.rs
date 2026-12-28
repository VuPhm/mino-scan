use core_intel::{
    analyze_document, detect_pii_in_spans, export_invoices_csv, export_invoices_xlsx, fold_lower,
    parse_invoice, BoundingBox, OcrSpan, ParsedInvoice,
};
use core_pdf::{
    apply_scan_filter, build_searchable_pdf, detect_document_quad, encode_rgb_jpeg,
    extract_page_images, extract_page_ocr_blocks, extract_page_text, extract_pages, merge_pdfs,
    redact_pdf, rotate_page, warp_perspective, OcrTextLayerBlock, PageRedaction, PdfBBox,
    PdfBuildOptions, QuadPoint, ScanFilterMode, ScanPageInput,
};
use js_sys::{Array, Uint8Array};
use lopdf::Document;
use serde::{Deserialize, Serialize};
use wasm_bindgen::prelude::*;

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
struct WasmBBox {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

impl From<WasmBBox> for BoundingBox {
    fn from(b: WasmBBox) -> Self {
        BoundingBox::new(b.x, b.y, b.width, b.height)
    }
}

impl From<WasmBBox> for PdfBBox {
    fn from(b: WasmBBox) -> Self {
        PdfBBox::new(b.x, b.y, b.width, b.height)
    }
}

impl From<PdfBBox> for WasmBBox {
    fn from(b: PdfBBox) -> Self {
        Self {
            x: b.x,
            y: b.y,
            width: b.width,
            height: b.height,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct WasmOcrBlock {
    text: String,
    #[serde(default)]
    bbox: Option<WasmBBox>,
}

impl From<WasmOcrBlock> for OcrSpan {
    fn from(b: WasmOcrBlock) -> Self {
        OcrSpan {
            text: b.text,
            bbox: b.bbox.map(Into::into),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
struct WasmScanPageInput {
    #[serde(with = "serde_bytes")]
    image_bytes: Vec<u8>,
    #[serde(default)]
    ocr_blocks: Vec<WasmOcrBlock>,
}

fn parse_filter_mode(mode: &str) -> ScanFilterMode {
    match mode.trim().to_ascii_lowercase().as_str() {
        "original" => ScanFilterMode::Original,
        "bw" | "black_and_white" | "blackandwhite" => ScanFilterMode::BlackAndWhite,
        _ => ScanFilterMode::MagicColor,
    }
}

#[derive(Debug, Clone, Deserialize)]
struct WasmPdfBuildOptions {
    #[serde(default = "default_jpeg_quality")]
    jpeg_quality: u8,
    #[serde(default = "default_enhance_paper")]
    enhance_paper: bool,
    #[serde(default)]
    max_edge_px: Option<u32>,
    #[serde(default)]
    filter_mode: Option<String>,
}

fn default_jpeg_quality() -> u8 {
    78
}

fn default_enhance_paper() -> bool {
    true
}

impl Default for WasmPdfBuildOptions {
    fn default() -> Self {
        Self {
            jpeg_quality: default_jpeg_quality(),
            enhance_paper: default_enhance_paper(),
            max_edge_px: None,
            filter_mode: None,
        }
    }
}

impl From<WasmPdfBuildOptions> for PdfBuildOptions {
    fn from(o: WasmPdfBuildOptions) -> Self {
        Self {
            jpeg_quality: o.jpeg_quality.clamp(1, 100),
            enhance_paper: o.enhance_paper,
            max_edge_px: o.max_edge_px,
            filter_mode: o.filter_mode.as_deref().map(parse_filter_mode),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
struct WasmPageRedaction {
    page_number: u32,
    boxes: Vec<WasmBBox>,
}

impl From<WasmPageRedaction> for PageRedaction {
    fn from(r: WasmPageRedaction) -> Self {
        Self {
            page_number: r.page_number,
            boxes: r.boxes.into_iter().map(Into::into).collect(),
        }
    }
}

fn to_js_err(err: impl std::fmt::Display) -> JsValue {
    JsValue::from_str(&err.to_string())
}

fn to_js_value<T: Serialize>(value: &T) -> Result<JsValue, JsValue> {
    let serializer = serde_wasm_bindgen::Serializer::new().serialize_maps_as_objects(true);
    value.serialize(&serializer).map_err(to_js_err)
}

fn from_js_value<T: for<'de> Deserialize<'de>>(value: JsValue) -> Result<T, JsValue> {
    serde_wasm_bindgen::from_value(value).map_err(to_js_err)
}

/// Internal helpers shared with host unit tests.
fn analyze_blocks_internal(
    blocks: Vec<WasmOcrBlock>,
    fallback_date: &str,
) -> core_intel::DocumentAnalysis {
    let spans: Vec<OcrSpan> = blocks.into_iter().map(Into::into).collect();
    analyze_document(&spans, fallback_date)
}

fn build_pdf_internal(
    pages: Vec<WasmScanPageInput>,
    options: WasmPdfBuildOptions,
) -> Result<Vec<u8>, String> {
    let inputs: Vec<ScanPageInput> = pages
        .into_iter()
        .map(|p| ScanPageInput {
            image_bytes: p.image_bytes,
            ocr_blocks: p
                .ocr_blocks
                .into_iter()
                .filter_map(|b| {
                    let bbox = b.bbox?;
                    Some(OcrTextLayerBlock {
                        text: b.text,
                        bbox: bbox.into(),
                    })
                })
                .collect(),
        })
        .collect();
    build_searchable_pdf(&inputs, options.into()).map_err(|e| e.to_string())
}

fn page_count_internal(pdf_bytes: &[u8]) -> Result<u32, String> {
    let doc = Document::load_mem(pdf_bytes).map_err(|e| e.to_string())?;
    Ok(doc.get_pages().len() as u32)
}

#[wasm_bindgen]
pub fn wasm_analyze_document(blocks_js: JsValue, fallback_date: &str) -> Result<JsValue, JsValue> {
    let blocks: Vec<WasmOcrBlock> = from_js_value(blocks_js)?;
    let analysis = analyze_blocks_internal(blocks, fallback_date);
    to_js_value(&analysis)
}

#[wasm_bindgen]
pub fn wasm_detect_pii(blocks_js: JsValue) -> Result<JsValue, JsValue> {
    let blocks: Vec<WasmOcrBlock> = from_js_value(blocks_js)?;
    let spans: Vec<OcrSpan> = blocks.into_iter().map(Into::into).collect();
    let matches = detect_pii_in_spans(&spans);
    to_js_value(&matches)
}

#[wasm_bindgen]
pub fn wasm_parse_invoice(ocr_text: &str) -> Result<JsValue, JsValue> {
    let invoice = parse_invoice(ocr_text);
    to_js_value(&invoice)
}

#[wasm_bindgen]
pub fn wasm_fold_search_text(text: &str) -> String {
    fold_lower(text)
}

#[wasm_bindgen]
pub fn wasm_detect_document_quad(image_bytes: &[u8]) -> Result<JsValue, JsValue> {
    let img = image::load_from_memory(image_bytes).map_err(to_js_err)?;
    let quad = detect_document_quad(&img);
    to_js_value(&quad)
}

#[wasm_bindgen]
pub fn wasm_warp_and_filter_image(
    image_bytes: &[u8],
    corners_js: JsValue,
    filter_mode: &str,
    max_edge_px: Option<u32>,
    jpeg_quality: u8,
) -> Result<Vec<u8>, JsValue> {
    let corners: [QuadPoint; 4] = from_js_value(corners_js)?;
    let img = image::load_from_memory(image_bytes).map_err(to_js_err)?;
    let warped = warp_perspective(&img, corners, max_edge_px).map_err(to_js_err)?;
    let filtered = apply_scan_filter(&image::DynamicImage::ImageRgb8(warped), parse_filter_mode(filter_mode))
        .to_rgb8();
    encode_rgb_jpeg(&filtered, jpeg_quality.clamp(1, 100)).map_err(to_js_err)
}

#[wasm_bindgen]
pub fn wasm_build_searchable_pdf(
    pages_js: JsValue,
    options_js: JsValue,
) -> Result<Vec<u8>, JsValue> {
    let pages: Vec<WasmScanPageInput> = from_js_value(pages_js)?;
    let options: WasmPdfBuildOptions = if options_js.is_null() || options_js.is_undefined() {
        WasmPdfBuildOptions::default()
    } else {
        from_js_value(options_js)?
    };
    build_pdf_internal(pages, options).map_err(to_js_err)
}

#[wasm_bindgen]
pub fn wasm_redact_pdf(pdf_bytes: &[u8], redactions_js: JsValue) -> Result<Vec<u8>, JsValue> {
    let redactions: Vec<WasmPageRedaction> = from_js_value(redactions_js)?;
    let converted: Vec<PageRedaction> = redactions.into_iter().map(Into::into).collect();
    redact_pdf(pdf_bytes, &converted).map_err(to_js_err)
}

#[wasm_bindgen]
pub fn wasm_extract_pdf_page_text(pdf_bytes: &[u8], page_number: u32) -> Result<String, JsValue> {
    extract_page_text(pdf_bytes, page_number).map_err(to_js_err)
}

#[wasm_bindgen]
pub fn wasm_extract_pdf_page_blocks(
    pdf_bytes: &[u8],
    page_number: u32,
) -> Result<JsValue, JsValue> {
    let blocks = extract_page_ocr_blocks(pdf_bytes, page_number).map_err(to_js_err)?;
    let out: Vec<WasmOcrBlock> = blocks
        .into_iter()
        .map(|b| WasmOcrBlock {
            text: b.text,
            bbox: Some(b.bbox.into()),
        })
        .collect();
    to_js_value(&out)
}

#[wasm_bindgen]
pub fn wasm_extract_pdf_page_images(
    pdf_bytes: &[u8],
    page_number: u32,
) -> Result<Array, JsValue> {
    let images = extract_page_images(pdf_bytes, page_number).map_err(to_js_err)?;
    let arr = Array::new();
    for img in images {
        let view = Uint8Array::from(img.as_slice());
        arr.push(&view);
    }
    Ok(arr)
}

#[wasm_bindgen]
pub fn wasm_get_pdf_page_count(pdf_bytes: &[u8]) -> Result<u32, JsValue> {
    page_count_internal(pdf_bytes).map_err(to_js_err)
}

#[wasm_bindgen]
pub fn wasm_merge_pdfs(pdf_list: Array) -> Result<Vec<u8>, JsValue> {
    let mut buffers: Vec<Vec<u8>> = Vec::with_capacity(pdf_list.length() as usize);
    for item in pdf_list.iter() {
        let arr = Uint8Array::new(&item);
        buffers.push(arr.to_vec());
    }
    let refs: Vec<&[u8]> = buffers.iter().map(Vec::as_slice).collect();
    merge_pdfs(&refs).map_err(to_js_err)
}

#[wasm_bindgen]
pub fn wasm_extract_pdf_pages(pdf_bytes: &[u8], page_numbers: &[u32]) -> Result<Vec<u8>, JsValue> {
    extract_pages(pdf_bytes, page_numbers).map_err(to_js_err)
}

#[wasm_bindgen]
pub fn wasm_rotate_pdf_page(
    pdf_bytes: &[u8],
    page_number: u32,
    delta_degrees: i32,
) -> Result<Vec<u8>, JsValue> {
    rotate_page(pdf_bytes, page_number, delta_degrees).map_err(to_js_err)
}

#[wasm_bindgen]
pub fn wasm_export_invoices_csv(invoices_js: JsValue) -> Result<Vec<u8>, JsValue> {
    let invoices: Vec<ParsedInvoice> = from_js_value(invoices_js)?;
    export_invoices_csv(&invoices).map_err(to_js_err)
}

#[wasm_bindgen]
pub fn wasm_export_invoices_xlsx(invoices_js: JsValue) -> Result<Vec<u8>, JsValue> {
    let invoices: Vec<ParsedInvoice> = from_js_value(invoices_js)?;
    export_invoices_xlsx(&invoices).map_err(to_js_err)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_intel::{Currency, DocCategory, PiiKind};
    use image::{ImageFormat, Rgb, RgbImage};
    use std::io::Cursor;

    fn tiny_png(width: u32, height: u32) -> Vec<u8> {
        let mut img = RgbImage::from_pixel(width, height, Rgb([250, 250, 250]));
        for y in 40..60 {
            for x in 30..150 {
                img.put_pixel(x, y, Rgb([20, 30, 90]));
            }
        }
        let mut buf = Vec::new();
        img.write_to(&mut Cursor::new(&mut buf), ImageFormat::Png)
            .unwrap();
        buf
    }

    #[test]
    fn folds_vietnamese_for_search() {
        assert_eq!(
            wasm_fold_search_text("CÔNG TY CỔ PHẦN VIỄN THÔNG FPT"),
            "cong ty co phan vien thong fpt"
        );
    }

    #[test]
    fn analyzes_invoice_and_exports_csv_xlsx() {
        let blocks = vec![
            WasmOcrBlock {
                text: "HÓA ĐƠN GIÁ TRỊ GIA TĂNG".into(),
                bbox: Some(WasmBBox { x: 0.1, y: 0.05, width: 0.7, height: 0.05 }),
            },
            WasmOcrBlock {
                text: "Ngày 15 tháng 12 năm 2026".into(),
                bbox: Some(WasmBBox { x: 0.1, y: 0.12, width: 0.5, height: 0.04 }),
            },
            WasmOcrBlock {
                text: "Đơn vị bán hàng: CÔNG TY CỔ PHẦN VIỄN THÔNG FPT".into(),
                bbox: Some(WasmBBox { x: 0.1, y: 0.18, width: 0.8, height: 0.05 }),
            },
            WasmOcrBlock {
                text: "Mã số thuế: 0101778163".into(),
                bbox: Some(WasmBBox { x: 0.1, y: 0.25, width: 0.5, height: 0.04 }),
            },
            WasmOcrBlock {
                text: "CCCD: 079095012345".into(),
                bbox: Some(WasmBBox { x: 0.1, y: 0.32, width: 0.4, height: 0.04 }),
            },
            WasmOcrBlock {
                text: "Tổng cộng tiền thanh toán: 1.250.000 đ".into(),
                bbox: Some(WasmBBox { x: 0.1, y: 0.5, width: 0.7, height: 0.05 }),
            },
        ];

        let analysis = analyze_blocks_internal(blocks, "2026-12-28");
        assert_eq!(analysis.category, DocCategory::Invoice);
        assert!(analysis.suggested_filename.starts_with("2026-12-15_Invoice_"));
        assert!(analysis.pii_matches.iter().any(|m| m.kind == PiiKind::VnCccd));
        let inv = analysis.invoice.expect("invoice parsed");
        assert_eq!(inv.currency, Currency::Vnd);
        assert_eq!(inv.total_amount, Some(1_250_000.0));

        let csv = export_invoices_csv(&[inv.clone()]).unwrap();
        assert_eq!(&csv[..3], &[0xEF, 0xBB, 0xBF]);
        let xlsx = export_invoices_xlsx(&[inv]).unwrap();
        assert_eq!(&xlsx[..4], b"PK\x03\x04");
    }

    #[test]
    fn builds_redacts_merges_and_rotates_pdf() {
        let cccd_box = WasmBBox { x: 0.1, y: 0.15, width: 0.6, height: 0.1 };
        let pdf1 = build_pdf_internal(
            vec![WasmScanPageInput {
                image_bytes: tiny_png(240, 320),
                ocr_blocks: vec![
                    WasmOcrBlock {
                        text: "Header FPT".into(),
                        bbox: Some(WasmBBox { x: 0.1, y: 0.05, width: 0.5, height: 0.05 }),
                    },
                    WasmOcrBlock {
                        text: "079095012345".into(),
                        bbox: Some(cccd_box),
                    },
                ],
            }],
            WasmPdfBuildOptions::default(),
        )
        .unwrap();

        assert_eq!(page_count_internal(&pdf1).unwrap(), 1);
        assert!(extract_page_text(&pdf1, 1).unwrap().contains("079095012345"));

        let redacted = redact_pdf(
            &pdf1,
            &[PageRedaction {
                page_number: 1,
                boxes: vec![cccd_box.into()],
            }],
        )
        .unwrap();
        let after_text = extract_page_text(&redacted, 1).unwrap();
        assert!(!after_text.contains("079095012345"));
        assert!(after_text.contains("Header FPT"));

        let imgs = extract_page_images(&redacted, 1).unwrap();
        assert_eq!(imgs.len(), 1);

        let pdf2 = build_pdf_internal(
            vec![WasmScanPageInput {
                image_bytes: tiny_png(200, 200),
                ocr_blocks: vec![WasmOcrBlock {
                    text: "Page Two".into(),
                    bbox: Some(WasmBBox { x: 0.1, y: 0.1, width: 0.5, height: 0.05 }),
                }],
            }],
            WasmPdfBuildOptions::default(),
        )
        .unwrap();

        let merged = merge_pdfs(&[&redacted, &pdf2]).unwrap();
        assert_eq!(page_count_internal(&merged).unwrap(), 2);

        let extracted = extract_pages(&merged, &[2]).unwrap();
        assert_eq!(page_count_internal(&extracted).unwrap(), 1);

        let rotated = rotate_page(&extracted, 1, 90).unwrap();
        assert_eq!(page_count_internal(&rotated).unwrap(), 1);
    }
}
