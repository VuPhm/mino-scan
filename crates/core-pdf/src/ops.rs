use std::collections::BTreeMap;

use lopdf::{dictionary, Document, Object, ObjectId, Stream};

use crate::builder::{build_page_content_stream, A4_WIDTH_PT};
use crate::image_proc::encode_rgb_jpeg;
use crate::redactor::{collect_page_image_entries, extract_page_ocr_blocks};
use crate::types::{OcrTextLayerBlock, PdfBBox, PdfError};

/// Merges multiple PDF buffers in order into a single clean PDF document.
pub fn merge_pdfs(pdf_buffers: &[&[u8]]) -> Result<Vec<u8>, PdfError> {
    if pdf_buffers.is_empty() {
        return Err(PdfError::InvalidInput("At least one PDF is required to merge".into()));
    }

    let mut merged = Document::with_version("1.5");
    let mut max_id: u32 = 1;
    let mut pages_map: BTreeMap<ObjectId, Object> = BTreeMap::new();
    let mut all_objects: BTreeMap<ObjectId, Object> = BTreeMap::new();

    for bytes in pdf_buffers {
        let mut doc = Document::load_mem(bytes)?;
        doc.renumber_objects_with(max_id);
        max_id = doc.max_id + 1;

        for (_, page_id) in doc.get_pages() {
            if let Ok(obj) = doc.get_object(page_id) {
                pages_map.insert(page_id, obj.clone());
            }
        }
        all_objects.extend(doc.objects);
    }

    merged.objects = all_objects;
    merged.max_id = max_id;

    let pages_id = merged.new_object_id();
    let mut kids = Vec::with_capacity(pages_map.len());

    for (page_id, mut page_obj) in pages_map {
        if let Ok(dict) = page_obj.as_dict_mut() {
            dict.set("Parent", pages_id);
        }
        merged.objects.insert(page_id, page_obj);
        kids.push(Object::Reference(page_id));
    }

    let pages_dict = dictionary! {
        "Type" => "Pages",
        "Count" => kids.len() as i64,
        "Kids" => kids,
    };
    merged.objects.insert(pages_id, Object::Dictionary(pages_dict));

    let catalog_id = merged.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    merged.trailer.set("Root", catalog_id);
    merged.prune_objects();
    merged.compress();

    let mut out = Vec::new();
    merged.save_to(&mut out)?;
    Ok(out)
}

/// Extracts specific 1-indexed pages (in the order provided) into a new PDF document.
pub fn extract_pages(pdf_bytes: &[u8], page_numbers: &[u32]) -> Result<Vec<u8>, PdfError> {
    if page_numbers.is_empty() {
        return Err(PdfError::InvalidInput("At least one page number is required".into()));
    }

    let doc = Document::load_mem(pdf_bytes)?;
    let pages = doc.get_pages();
    let mut selected_ids = Vec::with_capacity(page_numbers.len());

    for &num in page_numbers {
        let Some(&id) = pages.get(&num) else {
            return Err(PdfError::InvalidInput(format!("Page {num} does not exist")));
        };
        selected_ids.push(id);
    }

    let mut out_doc = doc.clone();
    let pages_id = out_doc.get_pages_id_or_root_pages()?;
    if let Ok(Object::Dictionary(pages_dict)) = out_doc.get_object_mut(pages_id) {
        pages_dict.set(
            "Kids",
            selected_ids.iter().copied().map(Object::Reference).collect::<Vec<_>>(),
        );
        pages_dict.set("Count", selected_ids.len() as i64);
    }

    out_doc.prune_objects();
    out_doc.compress();

    let mut out = Vec::new();
    out_doc.save_to(&mut out)?;
    Ok(out)
}

fn rotate_bbox_cw_90(b: PdfBBox) -> PdfBBox {
    PdfBBox::new(1.0 - (b.y + b.height), b.x, b.height, b.width)
}

/// Rotates a 1-indexed page clockwise by a multiple of 90 degrees (`90`, `180`, `270`, `-90`, ...).
/// For raster scan pages, physically rotates embedded image pixels and transforms `/MinoOCR`
/// text-layer bounding boxes so image previews, selectable text, and redactions remain synchronized.
pub fn rotate_page(pdf_bytes: &[u8], page_number: u32, delta_degrees: i32) -> Result<Vec<u8>, PdfError> {
    if delta_degrees % 90 != 0 {
        return Err(PdfError::InvalidInput(
            "Rotation angle must be a multiple of 90 degrees".into(),
        ));
    }

    let steps = (delta_degrees / 90).rem_euclid(4);
    if steps == 0 {
        return Ok(pdf_bytes.to_vec());
    }

    let mut doc = Document::load_mem(pdf_bytes)?;
    let pages = doc.get_pages();
    let Some(&page_id) = pages.get(&page_number) else {
        return Err(PdfError::InvalidInput(format!("Page {page_number} does not exist")));
    };

    let image_entries = collect_page_image_entries(&doc, page_id);
    if !image_entries.is_empty() {
        let existing_blocks = extract_page_ocr_blocks(pdf_bytes, page_number).unwrap_or_default();
        let rotated_blocks: Vec<OcrTextLayerBlock> = existing_blocks
            .into_iter()
            .map(|blk| {
                let mut b = blk.bbox;
                for _ in 0..steps {
                    b = rotate_bbox_cw_90(b);
                }
                OcrTextLayerBlock {
                    text: blk.text,
                    bbox: b,
                }
            })
            .collect();

        let mut primary_dims: Option<(String, u32, u32)> = None;
        for (img_name, img_id) in image_entries {
            let raw_bytes = match doc.get_object(img_id)? {
                Object::Stream(stream) => stream.content.clone(),
                _ => continue,
            };
            let decoded = image::load_from_memory(&raw_bytes)?;
            let rotated_img = match steps {
                1 => decoded.rotate90(),
                2 => decoded.rotate180(),
                3 => decoded.rotate270(),
                _ => decoded,
            };
            let rgb = rotated_img.to_rgb8();
            let (new_w, new_h) = rgb.dimensions();
            let new_jpeg = encode_rgb_jpeg(&rgb, 85)?;
            let new_stream = Stream::new(
                dictionary! {
                    "Type" => "XObject",
                    "Subtype" => "Image",
                    "Width" => new_w as i64,
                    "Height" => new_h as i64,
                    "ColorSpace" => "DeviceRGB",
                    "BitsPerComponent" => 8,
                    "Filter" => "DCTDecode",
                },
                new_jpeg,
            );
            doc.objects.insert(img_id, Object::Stream(new_stream));
            if primary_dims.is_none() {
                primary_dims = Some((img_name, new_w, new_h));
            }
        }

        if let Some((first_img_name, new_w, new_h)) = primary_dims {
            let page_w_pt = A4_WIDTH_PT;
            let page_h_pt = page_w_pt * (new_h as f32 / new_w.max(1) as f32);
            let content_bytes = build_page_content_stream(
                &first_img_name,
                page_w_pt,
                page_h_pt,
                &rotated_blocks,
            )?;
            let new_content_id = doc.add_object(Stream::new(dictionary! {}, content_bytes));
            if let Ok(Object::Dictionary(page_dict)) = doc.get_object_mut(page_id) {
                page_dict.set("Contents", new_content_id);
                page_dict.set(
                    "MediaBox",
                    vec![0.into(), 0.into(), page_w_pt.into(), page_h_pt.into()],
                );
                page_dict.remove(b"Rotate");
            }
        }
    } else {
        // Fallback for non-raster vector PDFs
        let current_rot = doc
            .get_dictionary(page_id)
            .ok()
            .and_then(|d| d.get(b"Rotate").ok())
            .and_then(|o| o.as_i64().ok())
            .unwrap_or(0) as i32;
        let new_rot = (current_rot + delta_degrees).rem_euclid(360);

        if let Ok(Object::Dictionary(page_dict)) = doc.get_object_mut(page_id) {
            page_dict.set("Rotate", new_rot);
        }
    }

    doc.prune_objects();
    doc.compress();
    let mut out = Vec::new();
    doc.save_to(&mut out)?;
    Ok(out)
}

trait PagesIdExt {
    fn get_pages_id_or_root_pages(&self) -> Result<ObjectId, PdfError>;
}

impl PagesIdExt for Document {
    fn get_pages_id_or_root_pages(&self) -> Result<ObjectId, PdfError> {
        let catalog = self.catalog()?;
        let pages_ref = catalog.get(b"Pages")?.as_reference()?;
        Ok(pages_ref)
    }
}
