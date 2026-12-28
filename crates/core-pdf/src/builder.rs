use lopdf::content::{Content, Operation};
use lopdf::{dictionary, Document, Object, ObjectId, Stream, StringFormat};

use crate::image_proc::{apply_scan_filter, downscale_if_needed, encode_rgb_jpeg};
use crate::types::{OcrTextLayerBlock, PdfBuildOptions, PdfError, ScanPageInput};

/// Default A4 width in PDF points (`210mm`).
pub(crate) const A4_WIDTH_PT: f32 = 595.28;

/// Encodes a Rust UTF-8 string into UTF-16BE bytes for PDF `/Identity-H` Type0 fonts.
pub(crate) fn encode_utf16be(text: &str) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(text.len() * 2);
    for code_unit in text.encode_utf16() {
        bytes.extend_from_slice(&code_unit.to_be_bytes());
    }
    bytes
}

/// Decodes UTF-16BE bytes back into a Rust UTF-8 string.
pub(crate) fn decode_utf16be(bytes: &[u8]) -> Option<String> {
    let (chunks, remainder) = bytes.as_chunks::<2>();
    if !remainder.is_empty() {
        return None;
    }
    let units: Vec<u16> = chunks
        .iter()
        .map(|chunk| u16::from_be_bytes(*chunk))
        .collect();
    String::from_utf16(&units).ok()
}

/// Creates a minimal `/Type0` Unicode font backed by `/Identity-H` and an identity `/ToUnicode` CMap
/// so Vietnamese diacritics (`CĂN CƯỚC CÔNG DÂN`, `1.250.000đ`, etc.) remain searchable and extractable.
fn add_unicode_hidden_font(doc: &mut Document) -> ObjectId {
    let cmap_bytes = b"/CIDInit /ProcSet findresource begin\n\
12 dict begin\n\
begincmap\n\
/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
/CMapName /Adobe-Identity-UCS def\n\
/CMapType 2 def\n\
1 begincodespacerange\n\
<0000> <FFFF>\n\
endcodespacerange\n\
1 beginbfrange\n\
<0000> <FFFF> <0000>\n\
endbfrange\n\
endcmap\n\
CMapName currentdict /CMap defineresource pop\n\
end\n\
end\n";
    let to_unicode_id = doc.add_object(Stream::new(dictionary! {}, cmap_bytes.to_vec()));

    let font_descriptor_id = doc.add_object(dictionary! {
        "Type" => "FontDescriptor",
        "FontName" => "Helvetica-Identity",
        "Flags" => 32,
        "FontBBox" => vec![(-200).into(), (-200).into(), 1200.into(), 1000.into()],
        "ItalicAngle" => 0,
        "Ascent" => 800,
        "Descent" => -200,
        "CapHeight" => 700,
        "StemV" => 80,
    });

    let cid_font_id = doc.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "CIDFontType2",
        "BaseFont" => "Helvetica-Identity",
        "CIDSystemInfo" => dictionary! {
            "Registry" => Object::String(b"Adobe".to_vec(), StringFormat::Literal),
            "Ordering" => Object::String(b"Identity".to_vec(), StringFormat::Literal),
            "Supplement" => 0,
        },
        "FontDescriptor" => font_descriptor_id,
        "CIDToGIDMap" => "Identity",
        "DW" => 500,
    });

    doc.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type0",
        "BaseFont" => "Helvetica-Identity",
        "Encoding" => "Identity-H",
        "DescendantFonts" => vec![cid_font_id.into()],
        "ToUnicode" => to_unicode_id,
    })
}

/// Builds a Searchable PDF from scanned page images and OCR text layer blocks.
pub fn build_searchable_pdf(
    pages: &[ScanPageInput],
    options: PdfBuildOptions,
) -> Result<Vec<u8>, PdfError> {
    if pages.is_empty() {
        return Err(PdfError::InvalidInput("At least one page is required".into()));
    }

    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let font_id = add_unicode_hidden_font(&mut doc);
    let mut page_ids = Vec::with_capacity(pages.len());

    for (idx, page) in pages.iter().enumerate() {
        let mut img = image::load_from_memory(&page.image_bytes)?;
        if let Some(max_edge) = options.max_edge_px {
            img = downscale_if_needed(img, max_edge);
        }
        img = apply_scan_filter(&img, options.effective_filter_mode());
        let rgb = img.to_rgb8();
        let (img_w, img_h) = rgb.dimensions();
        if img_w == 0 || img_h == 0 {
            return Err(PdfError::InvalidInput("Image has zero dimension".into()));
        }

        let jpeg_bytes = encode_rgb_jpeg(&rgb, options.jpeg_quality)?;
        let img_name = format!("Im{}", idx + 1);
        let image_stream = Stream::new(
            dictionary! {
                "Type" => "XObject",
                "Subtype" => "Image",
                "Width" => img_w as i64,
                "Height" => img_h as i64,
                "ColorSpace" => "DeviceRGB",
                "BitsPerComponent" => 8,
                "Filter" => "DCTDecode",
            },
            jpeg_bytes,
        );
        let image_id = doc.add_object(image_stream);

        let page_w_pt = A4_WIDTH_PT;
        let page_h_pt = page_w_pt * (img_h as f32 / img_w as f32);

        let content_bytes = build_page_content_stream(&img_name, page_w_pt, page_h_pt, &page.ocr_blocks)?;
        let content_id = doc.add_object(Stream::new(dictionary! {}, content_bytes));

        let resources = dictionary! {
            "XObject" => dictionary! {
                img_name.clone() => image_id,
            },
            "Font" => dictionary! {
                "F1" => font_id,
            },
        };

        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), page_w_pt.into(), page_h_pt.into()],
            "Resources" => resources,
            "Contents" => content_id,
        });
        page_ids.push(page_id);
    }

    let pages_dict = dictionary! {
        "Type" => "Pages",
        "Kids" => page_ids.iter().copied().map(Into::into).collect::<Vec<Object>>(),
        "Count" => page_ids.len() as i64,
    };
    doc.objects.insert(pages_id, Object::Dictionary(pages_dict));

    let catalog_id = doc.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    doc.trailer.set("Root", catalog_id);
    doc.compress();

    let mut out = Vec::new();
    doc.save_to(&mut out)?;
    Ok(out)
}

pub(crate) fn build_page_content_stream(
    img_name: &str,
    page_w_pt: f32,
    page_h_pt: f32,
    blocks: &[OcrTextLayerBlock],
) -> Result<Vec<u8>, PdfError> {
    let mut ops = Vec::with_capacity(4 + blocks.len() * 8);

    // Draw the scanned image filling the entire page.
    ops.push(Operation::new("q", vec![]));
    ops.push(Operation::new(
        "cm",
        vec![
            page_w_pt.into(),
            0.into(),
            0.into(),
            page_h_pt.into(),
            0.into(),
            0.into(),
        ],
    ));
    ops.push(Operation::new("Do", vec![Object::Name(img_name.as_bytes().to_vec())]));
    ops.push(Operation::new("Q", vec![]));

    // Emit each OCR text block inside its own `BT ... ET` group with invisible rendering (`3 Tr`)
    // and normalized top-left bbox metadata stored in a PDF marked-content / operator pattern:
    // we encode the exact PDF position via `Tm` and width scaling via `Tz` so `redact_pdf` can
    // compute exact intersection and delete sensitive text nodes cleanly.
    for block in blocks {
        if block.text.trim().is_empty() {
            continue;
        }
        let b = block.bbox;
        let pdf_x = b.x * page_w_pt;
        let pdf_y = (1.0 - (b.y + b.height)) * page_h_pt;
        let font_size = (b.height * page_h_pt).max(4.0);
        let target_w_pt = (b.width * page_w_pt).max(4.0);
        let char_count = block.text.chars().count().max(1) as f32;
        // Approximate glyph width = 0.5 * font_size (`DW = 500`), compute horizontal scaling `Tz`.
        let est_w_pt = char_count * font_size * 0.5;
        let tz = ((target_w_pt / est_w_pt) * 100.0).clamp(10.0, 500.0);

        // Emit Marked Content wrapper with explicit normalized bbox? Even cleaner: store exact
        // normalized bbox as `/MinoBBox [x y w h]` in `BDC ... EMC` property list AND still check
        // `Tm`/`Tf`/`Tz` geometry as fallback so external/non-tagged PDFs are also redacted safely.
        let prop_dict = dictionary! {
            "x" => b.x,
            "y" => b.y,
            "w" => b.width,
            "h" => b.height,
        };
        ops.push(Operation::new(
            "BDC",
            vec![Object::Name(b"MinoOCR".to_vec()), Object::Dictionary(prop_dict)],
        ));
        ops.push(Operation::new("BT", vec![]));
        ops.push(Operation::new("Tr", vec![3.into()])); // Invisible text rendering mode
        ops.push(Operation::new("Tf", vec![Object::Name(b"F1".to_vec()), font_size.into()]));
        ops.push(Operation::new("Tz", vec![tz.into()]));
        ops.push(Operation::new(
            "Tm",
            vec![
                1.into(),
                0.into(),
                0.into(),
                1.into(),
                pdf_x.into(),
                pdf_y.into(),
            ],
        ));
        ops.push(Operation::new(
            "Tj",
            vec![Object::String(encode_utf16be(&block.text), StringFormat::Hexadecimal)],
        ));
        ops.push(Operation::new("ET", vec![]));
        ops.push(Operation::new("EMC", vec![]));
    }

    let content = Content { operations: ops };
    Ok(content.encode()?)
}
