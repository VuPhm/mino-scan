use std::collections::BTreeMap;

use lopdf::content::{Content, Operation};
use lopdf::{dictionary, Document, Object, ObjectId, Stream};

use crate::builder::decode_utf16be;
use crate::image_proc::{burn_redaction_boxes, encode_rgb_jpeg};
use crate::types::{OcrTextLayerBlock, PageRedaction, PdfBBox, PdfError};

fn obj_as_f32(obj: &Object) -> Option<f32> {
    match obj {
        Object::Real(v) => Some(*v),
        Object::Integer(v) => Some(*v as f32),
        _ => None,
    }
}

fn page_dimensions_pt(doc: &Document, page_id: ObjectId) -> (f32, f32) {
    if let Ok(page_dict) = doc.get_dictionary(page_id) {
        if let Ok(Object::Array(arr)) = page_dict.get(b"MediaBox") {
            if arr.len() == 4 {
                let x0 = obj_as_f32(&arr[0]).unwrap_or(0.0);
                let y0 = obj_as_f32(&arr[1]).unwrap_or(0.0);
                let x1 = obj_as_f32(&arr[2]).unwrap_or(595.28);
                let y1 = obj_as_f32(&arr[3]).unwrap_or(841.89);
                return ((x1 - x0).abs().max(1.0), (y1 - y0).abs().max(1.0));
            }
        }
    }
    (595.28, 841.89)
}

fn bbox_from_bdc_dict(op: &Operation) -> Option<PdfBBox> {
    if op.operator != "BDC" || op.operands.len() < 2 {
        return None;
    }
    let Object::Name(tag) = &op.operands[0] else {
        return None;
    };
    if tag != b"MinoOCR" {
        return None;
    }
    let Object::Dictionary(dict) = &op.operands[1] else {
        return None;
    };
    let x = obj_as_f32(dict.get(b"x").ok()?)?;
    let y = obj_as_f32(dict.get(b"y").ok()?)?;
    let w = obj_as_f32(dict.get(b"w").ok()?)?;
    let h = obj_as_f32(dict.get(b"h").ok()?)?;
    Some(PdfBBox::new(x, y, w, h))
}

fn estimate_bt_group_bbox(ops: &[Operation], page_w: f32, page_h: f32) -> Option<PdfBBox> {
    let mut font_size = 10.0f32;
    let mut tz = 100.0f32;
    let mut pdf_x = 0.0f32;
    let mut pdf_y = 0.0f32;
    let mut char_count = 0usize;
    let mut has_pos = false;

    for op in ops {
        match op.operator.as_str() {
            "Tf" if op.operands.len() >= 2 => {
                if let Some(sz) = obj_as_f32(&op.operands[1]) {
                    font_size = sz.max(1.0);
                }
            }
            "Tz" if !op.operands.is_empty() => {
                if let Some(z) = obj_as_f32(&op.operands[0]) {
                    tz = z.max(1.0);
                }
            }
            "Tm" if op.operands.len() >= 6 => {
                pdf_x = obj_as_f32(&op.operands[4]).unwrap_or(pdf_x);
                pdf_y = obj_as_f32(&op.operands[5]).unwrap_or(pdf_y);
                has_pos = true;
            }
            "Td" | "TD" if op.operands.len() >= 2 => {
                pdf_x += obj_as_f32(&op.operands[0]).unwrap_or(0.0);
                pdf_y += obj_as_f32(&op.operands[1]).unwrap_or(0.0);
                has_pos = true;
            }
            "Tj" => {
                if let Some(Object::String(bytes, _)) = op.operands.first() {
                    if let Some(s) = decode_utf16be(bytes) {
                        char_count += s.chars().count();
                    } else {
                        char_count += bytes.len();
                    }
                }
            }
            _ => {}
        }
    }

    if !has_pos || char_count == 0 {
        return None;
    }

    let est_w_pt = char_count as f32 * font_size * 0.5 * (tz / 100.0);
    let x = pdf_x / page_w;
    let y = 1.0 - (pdf_y + font_size) / page_h;
    let w = est_w_pt / page_w;
    let h = font_size / page_h;
    Some(PdfBBox::new(x, y, w, h))
}

pub(crate) fn collect_page_image_entries(doc: &Document, page_id: ObjectId) -> Vec<(String, ObjectId)> {
    let mut entries = Vec::new();
    let Ok(page_dict) = doc.get_dictionary(page_id) else {
        return entries;
    };
    let res_obj = page_dict.get(b"Resources").ok();
    let res_dict = match res_obj {
        Some(Object::Dictionary(d)) => Some(d),
        Some(Object::Reference(id)) => doc.get_dictionary(*id).ok(),
        _ => None,
    };
    let Some(res_dict) = res_dict else {
        return entries;
    };
    let xobj_entry = res_dict.get(b"XObject").ok();
    let xobj_dict = match xobj_entry {
        Some(Object::Dictionary(d)) => Some(d),
        Some(Object::Reference(id)) => doc.get_dictionary(*id).ok(),
        _ => None,
    };
    let Some(xobj_dict) = xobj_dict else {
        return entries;
    };

    for (name, obj) in xobj_dict.iter() {
        if let Object::Reference(id) = obj {
            if let Ok(Object::Stream(stream)) = doc.get_object(*id) {
                if let Ok(Object::Name(subtype)) = stream.dict.get(b"Subtype") {
                    if subtype == b"Image" {
                        entries.push((String::from_utf8_lossy(name).into_owned(), *id));
                    }
                }
            }
        }
    }
    entries
}

pub(crate) fn collect_page_image_ids(doc: &Document, page_id: ObjectId) -> Vec<ObjectId> {
    collect_page_image_entries(doc, page_id)
        .into_iter()
        .map(|(_, id)| id)
        .collect()
}

/// Applies **True Redaction** to a PDF:
/// 1. Decodes embedded page image(s), permanently burns solid black pixels `(0, 0, 0)` across each
///    redaction bounding box (with safety padding), and re-encodes fresh JPEG bytes.
/// 2. Parses each page's content stream and completely deletes any hidden OCR text node (`BDC..EMC`
///    or `BT..ET`) whose bounding box overlaps any redaction box.
/// 3. Prunes orphaned objects and performs a full clean serialization (no incremental save history).
pub fn redact_pdf(pdf_bytes: &[u8], redactions: &[PageRedaction]) -> Result<Vec<u8>, PdfError> {
    let mut doc = Document::load_mem(pdf_bytes)?;
    let pages: BTreeMap<u32, ObjectId> = doc.get_pages();

    for page_red in redactions {
        if page_red.boxes.is_empty() {
            continue;
        }
        let Some(&page_id) = pages.get(&page_red.page_number) else {
            return Err(PdfError::InvalidInput(format!(
                "Page {} not found in PDF",
                page_red.page_number
            )));
        };

        // Step 1: Burn pixels into every image XObject on this page.
        let image_ids = collect_page_image_ids(&doc, page_id);
        for img_id in image_ids {
            let raw_bytes = match doc.get_object(img_id)? {
                Object::Stream(stream) => stream.content.clone(),
                _ => continue,
            };
            let decoded = image::load_from_memory(&raw_bytes)?;
            let burned = burn_redaction_boxes(&decoded, &page_red.boxes);
            let (w, h) = burned.dimensions();
            let new_jpeg = encode_rgb_jpeg(&burned, 85)?;
            let new_stream = Stream::new(
                dictionary! {
                    "Type" => "XObject",
                    "Subtype" => "Image",
                    "Width" => w as i64,
                    "Height" => h as i64,
                    "ColorSpace" => "DeviceRGB",
                    "BitsPerComponent" => 8,
                    "Filter" => "DCTDecode",
                },
                new_jpeg,
            );
            doc.objects.insert(img_id, Object::Stream(new_stream));
        }

        // Step 2: Strip overlapping hidden OCR text nodes from the content stream.
        let (page_w, page_h) = page_dimensions_pt(&doc, page_id);
        let content_bytes = doc.get_page_content(page_id)?;
        let content = Content::decode(&content_bytes)?;
        let filtered_ops = strip_redacted_text_ops(&content.operations, &page_red.boxes, page_w, page_h);
        let new_content_bytes = Content {
            operations: filtered_ops,
        }
        .encode()?;

        let new_content_id = doc.add_object(Stream::new(dictionary! {}, new_content_bytes));
        if let Ok(Object::Dictionary(page_dict)) = doc.get_object_mut(page_id) {
            page_dict.set("Contents", new_content_id);
        }
    }

    doc.prune_objects();
    doc.compress();

    let mut out = Vec::new();
    doc.save_to(&mut out)?;
    Ok(out)
}

fn strip_redacted_text_ops(
    ops: &[Operation],
    boxes: &[PdfBBox],
    page_w: f32,
    page_h: f32,
) -> Vec<Operation> {
    let mut kept: Vec<Operation> = Vec::with_capacity(ops.len());
    let mut i = 0;

    while i < ops.len() {
        // Case A: MinoScan marked-content block `/MinoOCR << /x /y /w /h >> BDC ... EMC`
        if let Some(block_bbox) = bbox_from_bdc_dict(&ops[i]) {
            let mut end = i + 1;
            while end < ops.len() && ops[end].operator != "EMC" {
                end += 1;
            }
            let intersects = boxes.iter().any(|red| block_bbox.intersects(red));
            if !intersects {
                kept.extend_from_slice(&ops[i..=end.min(ops.len() - 1)]);
            }
            i = (end + 1).min(ops.len());
            continue;
        }

        // Case B: Generic `BT ... ET` text block (fallback for external PDFs)
        if ops[i].operator == "BT" {
            let mut end = i + 1;
            while end < ops.len() && ops[end].operator != "ET" {
                end += 1;
            }
            let group_slice = &ops[i..=end.min(ops.len() - 1)];
            let intersects = estimate_bt_group_bbox(group_slice, page_w, page_h)
                .map(|b| boxes.iter().any(|red| b.intersects(red)))
                .unwrap_or(false);
            if !intersects {
                kept.extend_from_slice(group_slice);
            }
            i = (end + 1).min(ops.len());
            continue;
        }

        kept.push(ops[i].clone());
        i += 1;
    }

    kept
}

/// Extracts searchable text from a 1-indexed PDF page (decodes UTF-16BE Identity-H strings).
pub fn extract_page_text(pdf_bytes: &[u8], page_number: u32) -> Result<String, PdfError> {
    let doc = Document::load_mem(pdf_bytes)?;
    let pages = doc.get_pages();
    let Some(&page_id) = pages.get(&page_number) else {
        return Err(PdfError::InvalidInput(format!(
            "Page {page_number} not found in PDF"
        )));
    };
    let content_bytes = doc.get_page_content(page_id)?;
    let content = Content::decode(&content_bytes)?;
    let mut lines: Vec<String> = Vec::new();

    for op in &content.operations {
        match op.operator.as_str() {
            "Tj" => {
                if let Some(Object::String(bytes, _)) = op.operands.first() {
                    let text = decode_utf16be(bytes)
                        .unwrap_or_else(|| String::from_utf8_lossy(bytes).into_owned());
                    if !text.is_empty() {
                        lines.push(text);
                    }
                }
            }
            "TJ" => {
                if let Some(Object::Array(items)) = op.operands.first() {
                    let mut buf = String::new();
                    for item in items {
                        if let Object::String(bytes, _) = item {
                            let s = decode_utf16be(bytes)
                                .unwrap_or_else(|| String::from_utf8_lossy(bytes).into_owned());
                            buf.push_str(&s);
                        }
                    }
                    if !buf.is_empty() {
                        lines.push(buf);
                    }
                }
            }
            _ => {}
        }
    }

    Ok(lines.join("\n"))
}

/// Extracts MinoScan OCR text layer blocks (with normalized top-left bounding boxes)
/// embedded inside `/MinoOCR << /x /y /w /h >> BDC ... EMC` marked-content groups.
pub fn extract_page_ocr_blocks(
    pdf_bytes: &[u8],
    page_number: u32,
) -> Result<Vec<OcrTextLayerBlock>, PdfError> {
    let doc = Document::load_mem(pdf_bytes)?;
    let pages = doc.get_pages();
    let Some(&page_id) = pages.get(&page_number) else {
        return Err(PdfError::InvalidInput(format!(
            "Page {page_number} not found in PDF"
        )));
    };
    let content_bytes = doc.get_page_content(page_id)?;
    let content = Content::decode(&content_bytes)?;
    let mut blocks = Vec::new();
    let mut i = 0;

    while i < content.operations.len() {
        if let Some(bbox) = bbox_from_bdc_dict(&content.operations[i]) {
            let mut text_parts = Vec::new();
            let mut end = i + 1;
            while end < content.operations.len() && content.operations[end].operator != "EMC" {
                let op = &content.operations[end];
                if op.operator == "Tj" {
                    if let Some(Object::String(bytes, _)) = op.operands.first() {
                        let s = decode_utf16be(bytes)
                            .unwrap_or_else(|| String::from_utf8_lossy(bytes).into_owned());
                        if !s.is_empty() {
                            text_parts.push(s);
                        }
                    }
                } else if op.operator == "TJ" {
                    if let Some(Object::Array(items)) = op.operands.first() {
                        let mut buf = String::new();
                        for item in items {
                            if let Object::String(bytes, _) = item {
                                let s = decode_utf16be(bytes)
                                    .unwrap_or_else(|| String::from_utf8_lossy(bytes).into_owned());
                                buf.push_str(&s);
                            }
                        }
                        if !buf.is_empty() {
                            text_parts.push(buf);
                        }
                    }
                }
                end += 1;
            }
            if !text_parts.is_empty() {
                blocks.push(OcrTextLayerBlock {
                    text: text_parts.join(" "),
                    bbox,
                });
            }
            i = (end + 1).min(content.operations.len());
            continue;
        }
        i += 1;
    }

    Ok(blocks)
}

/// Extracts raw embedded image streams (e.g. JPEG bytes) from a 1-indexed PDF page.
pub fn extract_page_images(pdf_bytes: &[u8], page_number: u32) -> Result<Vec<Vec<u8>>, PdfError> {
    let doc = Document::load_mem(pdf_bytes)?;
    let pages = doc.get_pages();
    let Some(&page_id) = pages.get(&page_number) else {
        return Err(PdfError::InvalidInput(format!(
            "Page {page_number} not found in PDF"
        )));
    };

    let mut out = Vec::new();
    for img_id in collect_page_image_ids(&doc, page_id) {
        if let Ok(Object::Stream(stream)) = doc.get_object(img_id) {
            out.push(stream.content.clone());
        }
    }
    Ok(out)
}
