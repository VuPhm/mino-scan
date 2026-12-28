use std::collections::BTreeMap;

use lopdf::{dictionary, Document, Object, ObjectId};

use crate::types::PdfError;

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

/// Rotates a 1-indexed page clockwise by a multiple of 90 degrees (`90`, `180`, `270`, `-90`, ...).
pub fn rotate_page(pdf_bytes: &[u8], page_number: u32, delta_degrees: i32) -> Result<Vec<u8>, PdfError> {
    if delta_degrees % 90 != 0 {
        return Err(PdfError::InvalidInput(
            "Rotation angle must be a multiple of 90 degrees".into(),
        ));
    }

    let mut doc = Document::load_mem(pdf_bytes)?;
    let pages = doc.get_pages();
    let Some(&page_id) = pages.get(&page_number) else {
        return Err(PdfError::InvalidInput(format!("Page {page_number} does not exist")));
    };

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
