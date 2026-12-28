use std::sync::{Arc, Mutex};

use core_intel::{
    analyze_document, detect_pii_in_spans, export_invoices_csv, export_invoices_xlsx,
    parse_invoice, BoundingBox, Currency, DocCategory, DocumentAnalysis, OcrSpan, ParsedInvoice,
    PiiKind, PiiMatch,
};
use core_pdf::{
    build_searchable_pdf, extract_page_ocr_blocks, extract_page_text, extract_pages, merge_pdfs,
    redact_pdf, rotate_page, OcrTextLayerBlock, PageRedaction, PdfBBox, PdfBuildOptions,
    ScanPageInput,
};
use core_store::{DocumentRecord, MinoStore, SearchHit, StoredInvoice};

uniffi::setup_scaffolding!();

/// Flat error type exposed cleanly to Swift/Kotlin via UniFFI.
#[derive(Debug, thiserror::Error, uniffi::Error)]
#[uniffi(flat_error)]
pub enum FfiError {
    #[error("Intel error: {0}")]
    Intel(String),
    #[error("PDF error: {0}")]
    Pdf(String),
    #[error("Store error: {0}")]
    Store(String),
    #[error("Invalid argument: {0}")]
    InvalidArgument(String),
}

/// Normalized bounding box in top-left coordinate space (`0.0..=1.0`).
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct FfiBBox {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl From<BoundingBox> for FfiBBox {
    fn from(b: BoundingBox) -> Self {
        Self {
            x: b.x,
            y: b.y,
            width: b.width,
            height: b.height,
        }
    }
}

impl From<FfiBBox> for BoundingBox {
    fn from(b: FfiBBox) -> Self {
        BoundingBox::new(b.x, b.y, b.width, b.height)
    }
}

impl From<FfiBBox> for PdfBBox {
    fn from(b: FfiBBox) -> Self {
        PdfBBox::new(b.x, b.y, b.width, b.height)
    }
}

/// Single OCR line/block with optional normalized top-left bounding box.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiOcrBlock {
    pub text: String,
    pub bbox: Option<FfiBBox>,
}

impl From<FfiOcrBlock> for OcrSpan {
    fn from(b: FfiOcrBlock) -> Self {
        OcrSpan {
            text: b.text,
            bbox: b.bbox.map(Into::into),
        }
    }
}

/// Document classification category.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiDocCategory {
    Invoice,
    Receipt,
    IdCard,
    Contract,
    Note,
    Document,
}

impl From<DocCategory> for FfiDocCategory {
    fn from(c: DocCategory) -> Self {
        match c {
            DocCategory::Invoice => Self::Invoice,
            DocCategory::Receipt => Self::Receipt,
            DocCategory::IdCard => Self::IdCard,
            DocCategory::Contract => Self::Contract,
            DocCategory::Note => Self::Note,
            DocCategory::Document => Self::Document,
        }
    }
}

impl From<FfiDocCategory> for DocCategory {
    fn from(c: FfiDocCategory) -> Self {
        match c {
            FfiDocCategory::Invoice => Self::Invoice,
            FfiDocCategory::Receipt => Self::Receipt,
            FfiDocCategory::IdCard => Self::IdCard,
            FfiDocCategory::Contract => Self::Contract,
            FfiDocCategory::Note => Self::Note,
            FfiDocCategory::Document => Self::Document,
        }
    }
}

/// PII category for proactive privacy redaction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiPiiKind {
    VnCccd,
    VnCmnd,
    Phone,
    BankAccount,
    CreditCard,
    Email,
    UsSsn,
    Iban,
}

impl From<PiiKind> for FfiPiiKind {
    fn from(k: PiiKind) -> Self {
        match k {
            PiiKind::VnCccd => Self::VnCccd,
            PiiKind::VnCmnd => Self::VnCmnd,
            PiiKind::Phone => Self::Phone,
            PiiKind::BankAccount => Self::BankAccount,
            PiiKind::CreditCard => Self::CreditCard,
            PiiKind::Email => Self::Email,
            PiiKind::UsSsn => Self::UsSsn,
            PiiKind::Iban => Self::Iban,
        }
    }
}

/// Detected sensitive span with optional tight redaction bounding box.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiPiiMatch {
    pub kind: FfiPiiKind,
    pub value: String,
    pub span_index: u32,
    pub redaction_bbox: Option<FfiBBox>,
    pub span_bbox: Option<FfiBBox>,
}

impl From<PiiMatch> for FfiPiiMatch {
    fn from(m: PiiMatch) -> Self {
        Self {
            kind: m.kind.into(),
            value: m.value,
            span_index: m.span_index as u32,
            redaction_bbox: m.redaction_bbox.map(Into::into),
            span_bbox: m.span_bbox.map(Into::into),
        }
    }
}

/// Currency code for extracted invoices/receipts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiCurrency {
    Vnd,
    Usd,
    Eur,
    Gbp,
    Jpy,
    Unknown,
}

impl From<Currency> for FfiCurrency {
    fn from(c: Currency) -> Self {
        match c {
            Currency::Vnd => Self::Vnd,
            Currency::Usd => Self::Usd,
            Currency::Eur => Self::Eur,
            Currency::Gbp => Self::Gbp,
            Currency::Jpy => Self::Jpy,
            Currency::Unknown => Self::Unknown,
        }
    }
}

impl From<FfiCurrency> for Currency {
    fn from(c: FfiCurrency) -> Self {
        match c {
            FfiCurrency::Vnd => Self::Vnd,
            FfiCurrency::Usd => Self::Usd,
            FfiCurrency::Eur => Self::Eur,
            FfiCurrency::Gbp => Self::Gbp,
            FfiCurrency::Jpy => Self::Jpy,
            FfiCurrency::Unknown => Self::Unknown,
        }
    }
}

/// Structured invoice/receipt fields.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiInvoice {
    pub vendor_name: Option<String>,
    pub tax_id: Option<String>,
    pub invoice_number: Option<String>,
    pub issue_date: Option<String>,
    pub subtotal: Option<f64>,
    pub vat_rate: Option<f64>,
    pub vat_amount: Option<f64>,
    pub total_amount: Option<f64>,
    pub currency: FfiCurrency,
}

impl From<ParsedInvoice> for FfiInvoice {
    fn from(i: ParsedInvoice) -> Self {
        Self {
            vendor_name: i.vendor_name,
            tax_id: i.tax_id,
            invoice_number: i.invoice_number,
            issue_date: i.issue_date,
            subtotal: i.subtotal,
            vat_rate: i.vat_rate,
            vat_amount: i.vat_amount,
            total_amount: i.total_amount,
            currency: i.currency.into(),
        }
    }
}

impl From<FfiInvoice> for ParsedInvoice {
    fn from(i: FfiInvoice) -> Self {
        Self {
            vendor_name: i.vendor_name,
            tax_id: i.tax_id,
            invoice_number: i.invoice_number,
            issue_date: i.issue_date,
            subtotal: i.subtotal,
            vat_rate: i.vat_rate,
            vat_amount: i.vat_amount,
            total_amount: i.total_amount,
            currency: i.currency.into(),
        }
    }
}

/// Complete document intelligence result from `core-intel`.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiDocumentAnalysis {
    pub category: FfiDocCategory,
    pub suggested_filename: String,
    pub document_date: Option<String>,
    pub pii_matches: Vec<FfiPiiMatch>,
    pub invoice: Option<FfiInvoice>,
}

impl From<DocumentAnalysis> for FfiDocumentAnalysis {
    fn from(a: DocumentAnalysis) -> Self {
        Self {
            category: a.category.into(),
            suggested_filename: a.suggested_filename,
            document_date: a.document_date,
            pii_matches: a.pii_matches.into_iter().map(Into::into).collect(),
            invoice: a.invoice.map(Into::into),
        }
    }
}

/// Scanned page image + OCR text blocks for generating a Searchable PDF.
#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiScanPage {
    pub image_bytes: Vec<u8>,
    pub ocr_blocks: Vec<FfiOcrBlock>,
}

/// Options for building Searchable PDFs.
#[derive(Debug, Clone, Copy, uniffi::Record)]
pub struct FfiPdfOptions {
    pub jpeg_quality: u8,
    pub enhance_paper: bool,
    pub max_edge_px: Option<u32>,
}

impl From<FfiPdfOptions> for PdfBuildOptions {
    fn from(o: FfiPdfOptions) -> Self {
        Self {
            jpeg_quality: o.jpeg_quality,
            enhance_paper: o.enhance_paper,
            max_edge_px: o.max_edge_px,
            filter_mode: None,
        }
    }
}

/// Redaction bounding boxes for a 1-indexed PDF page.
#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiPageRedaction {
    pub page_number: u32,
    pub boxes: Vec<FfiBBox>,
}

impl From<FfiPageRedaction> for PageRedaction {
    fn from(r: FfiPageRedaction) -> Self {
        Self {
            page_number: r.page_number,
            boxes: r.boxes.into_iter().map(Into::into).collect(),
        }
    }
}

/// Persisted document metadata record in SQLite.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiDocumentRecord {
    pub id: String,
    pub title: String,
    pub category: FfiDocCategory,
    pub file_path: String,
    pub page_count: u32,
    pub document_date: Option<String>,
    pub ocr_text: String,
    pub created_at: String,
    pub updated_at: String,
}

impl From<DocumentRecord> for FfiDocumentRecord {
    fn from(r: DocumentRecord) -> Self {
        Self {
            id: r.id,
            title: r.title,
            category: r.category.into(),
            file_path: r.file_path,
            page_count: r.page_count,
            document_date: r.document_date,
            ocr_text: r.ocr_text,
            created_at: r.created_at,
            updated_at: r.updated_at,
        }
    }
}

impl From<FfiDocumentRecord> for DocumentRecord {
    fn from(r: FfiDocumentRecord) -> Self {
        Self {
            id: r.id,
            title: r.title,
            category: r.category.into(),
            file_path: r.file_path,
            page_count: r.page_count,
            document_date: r.document_date,
            ocr_text: r.ocr_text,
            created_at: r.created_at,
            updated_at: r.updated_at,
        }
    }
}

/// Persisted invoice row linked to a document ID.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiStoredInvoice {
    pub doc_id: String,
    pub invoice: FfiInvoice,
}

impl From<StoredInvoice> for FfiStoredInvoice {
    fn from(s: StoredInvoice) -> Self {
        Self {
            doc_id: s.doc_id,
            invoice: s.invoice.into(),
        }
    }
}

/// Full-text search hit from SQLite FTS5.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiSearchHit {
    pub doc_id: String,
    pub title: String,
    pub category: FfiDocCategory,
    pub file_path: String,
    pub document_date: Option<String>,
    pub snippet: String,
    pub rank: f64,
}

impl From<SearchHit> for FfiSearchHit {
    fn from(h: SearchHit) -> Self {
        Self {
            doc_id: h.doc_id,
            title: h.title,
            category: h.category.into(),
            file_path: h.file_path,
            document_date: h.document_date,
            snippet: h.snippet,
            rank: h.rank,
        }
    }
}

// ---------------------------------------------------------------------------
// Stateless Intel & PDF Exports
// ---------------------------------------------------------------------------

/// Converts an Apple Vision normalized bbox (origin bottom-left) to top-left origin.
#[uniffi::export]
pub fn ffi_bbox_from_vision(x: f32, y: f32, width: f32, height: f32) -> FfiBBox {
    BoundingBox::from_bottom_left(x, y, width, height).into()
}

/// Runs classification, auto-naming, PII detection, and invoice extraction over OCR blocks.
#[uniffi::export]
pub fn ffi_analyze_document(blocks: Vec<FfiOcrBlock>, fallback_date: String) -> FfiDocumentAnalysis {
    let spans: Vec<OcrSpan> = blocks.into_iter().map(Into::into).collect();
    analyze_document(&spans, &fallback_date).into()
}

/// Parses a Vietnamese or English invoice/receipt directly from OCR text.
#[uniffi::export]
pub fn ffi_parse_invoice(ocr_text: String) -> FfiInvoice {
    parse_invoice(&ocr_text).into()
}

/// Detects PII spans and computes proportional redaction bounding boxes.
#[uniffi::export]
pub fn ffi_detect_pii(blocks: Vec<FfiOcrBlock>) -> Vec<FfiPiiMatch> {
    let spans: Vec<OcrSpan> = blocks.into_iter().map(Into::into).collect();
    detect_pii_in_spans(&spans).into_iter().map(Into::into).collect()
}

/// Exports invoices to UTF-8 CSV with BOM for proper Vietnamese Excel rendering.
#[uniffi::export]
pub fn ffi_export_invoices_csv(invoices: Vec<FfiInvoice>) -> Result<Vec<u8>, FfiError> {
    let parsed: Vec<ParsedInvoice> = invoices.into_iter().map(Into::into).collect();
    export_invoices_csv(&parsed).map_err(|e| FfiError::Intel(e.to_string()))
}

/// Exports invoices to an OpenXML `.xlsx` workbook buffer.
#[uniffi::export]
pub fn ffi_export_invoices_xlsx(invoices: Vec<FfiInvoice>) -> Result<Vec<u8>, FfiError> {
    let parsed: Vec<ParsedInvoice> = invoices.into_iter().map(Into::into).collect();
    export_invoices_xlsx(&parsed).map_err(|e| FfiError::Intel(e.to_string()))
}

/// Builds a compressed Searchable PDF with an invisible Unicode text layer.
#[uniffi::export]
pub fn ffi_build_searchable_pdf(
    pages: Vec<FfiScanPage>,
    options: FfiPdfOptions,
) -> Result<Vec<u8>, FfiError> {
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
    build_searchable_pdf(&inputs, options.into()).map_err(|e| FfiError::Pdf(e.to_string()))
}

/// Permanently burns black pixels over sensitive regions and strips overlapping hidden PDF text.
#[uniffi::export]
pub fn ffi_redact_pdf(
    pdf_bytes: Vec<u8>,
    redactions: Vec<FfiPageRedaction>,
) -> Result<Vec<u8>, FfiError> {
    let converted: Vec<PageRedaction> = redactions.into_iter().map(Into::into).collect();
    redact_pdf(&pdf_bytes, &converted).map_err(|e| FfiError::Pdf(e.to_string()))
}

/// Extracts searchable UTF-8 text from a 1-indexed PDF page.
#[uniffi::export]
pub fn ffi_extract_pdf_page_text(pdf_bytes: Vec<u8>, page_number: u32) -> Result<String, FfiError> {
    extract_page_text(&pdf_bytes, page_number).map_err(|e| FfiError::Pdf(e.to_string()))
}

/// Extracts embedded MinoScan OCR blocks (with normalized bounding boxes) from a 1-indexed PDF page.
#[uniffi::export]
pub fn ffi_extract_pdf_page_blocks(
    pdf_bytes: Vec<u8>,
    page_number: u32,
) -> Result<Vec<FfiOcrBlock>, FfiError> {
    extract_page_ocr_blocks(&pdf_bytes, page_number)
        .map(|blocks| {
            blocks
                .into_iter()
                .map(|b| FfiOcrBlock {
                    text: b.text,
                    bbox: Some(FfiBBox {
                        x: b.bbox.x,
                        y: b.bbox.y,
                        width: b.bbox.width,
                        height: b.bbox.height,
                    }),
                })
                .collect()
        })
        .map_err(|e| FfiError::Pdf(e.to_string()))
}

/// Merges multiple PDF buffers in order.
#[uniffi::export]
pub fn ffi_merge_pdfs(pdfs: Vec<Vec<u8>>) -> Result<Vec<u8>, FfiError> {
    let refs: Vec<&[u8]> = pdfs.iter().map(Vec::as_slice).collect();
    merge_pdfs(&refs).map_err(|e| FfiError::Pdf(e.to_string()))
}

/// Extracts selected 1-indexed pages into a new PDF buffer.
#[uniffi::export]
pub fn ffi_extract_pdf_pages(pdf_bytes: Vec<u8>, page_numbers: Vec<u32>) -> Result<Vec<u8>, FfiError> {
    extract_pages(&pdf_bytes, &page_numbers).map_err(|e| FfiError::Pdf(e.to_string()))
}

/// Rotates a 1-indexed PDF page clockwise by a multiple of 90 degrees.
#[uniffi::export]
pub fn ffi_rotate_pdf_page(
    pdf_bytes: Vec<u8>,
    page_number: u32,
    delta_degrees: i32,
) -> Result<Vec<u8>, FfiError> {
    rotate_page(&pdf_bytes, page_number, delta_degrees).map_err(|e| FfiError::Pdf(e.to_string()))
}

// ---------------------------------------------------------------------------
// Thread-Safe SQLite + FTS5 Store Object
// ---------------------------------------------------------------------------

/// Thread-safe handle to the embedded SQLite + FTS5 document repository.
#[derive(uniffi::Object)]
pub struct FfiMinoStore {
    inner: Mutex<MinoStore>,
}

impl FfiMinoStore {
    fn lock_store(&self) -> Result<std::sync::MutexGuard<'_, MinoStore>, FfiError> {
        self.inner
            .lock()
            .map_err(|_| FfiError::Store("Store mutex poisoned".to_string()))
    }
}

#[uniffi::export]
impl FfiMinoStore {
    /// Opens or creates a file-backed SQLite database at `db_path`.
    #[uniffi::constructor]
    pub fn open(db_path: String) -> Result<Arc<Self>, FfiError> {
        let store = MinoStore::open(db_path).map_err(|e| FfiError::Store(e.to_string()))?;
        Ok(Arc::new(Self {
            inner: Mutex::new(store),
        }))
    }

    /// Creates an ephemeral in-memory SQLite database.
    #[uniffi::constructor]
    pub fn open_in_memory() -> Result<Arc<Self>, FfiError> {
        let store = MinoStore::open_in_memory().map_err(|e| FfiError::Store(e.to_string()))?;
        Ok(Arc::new(Self {
            inner: Mutex::new(store),
        }))
    }

    pub fn upsert_document(
        &self,
        doc: FfiDocumentRecord,
        invoice: Option<FfiInvoice>,
    ) -> Result<(), FfiError> {
        let mut store = self.lock_store()?;
        let core_doc: DocumentRecord = doc.into();
        let core_inv: Option<ParsedInvoice> = invoice.map(Into::into);
        store
            .upsert_document(&core_doc, core_inv.as_ref())
            .map_err(|e| FfiError::Store(e.to_string()))
    }

    pub fn update_after_redaction(
        &self,
        doc_id: String,
        new_file_path: Option<String>,
        redacted_ocr_text: String,
        updated_at: String,
    ) -> Result<(), FfiError> {
        let mut store = self.lock_store()?;
        store
            .update_document_after_redaction(
                &doc_id,
                new_file_path.as_deref(),
                &redacted_ocr_text,
                &updated_at,
            )
            .map_err(|e| FfiError::Store(e.to_string()))
    }

    pub fn get_document(&self, doc_id: String) -> Result<Option<FfiDocumentRecord>, FfiError> {
        let store = self.lock_store()?;
        store
            .get_document(&doc_id)
            .map(|opt| opt.map(Into::into))
            .map_err(|e| FfiError::Store(e.to_string()))
    }

    pub fn list_documents(
        &self,
        category_filter: Option<FfiDocCategory>,
        limit: u32,
    ) -> Result<Vec<FfiDocumentRecord>, FfiError> {
        let store = self.lock_store()?;
        store
            .list_documents(category_filter.map(Into::into), limit as usize)
            .map(|rows| rows.into_iter().map(Into::into).collect())
            .map_err(|e| FfiError::Store(e.to_string()))
    }

    pub fn delete_document(&self, doc_id: String) -> Result<bool, FfiError> {
        let mut store = self.lock_store()?;
        store
            .delete_document(&doc_id)
            .map_err(|e| FfiError::Store(e.to_string()))
    }

    pub fn list_invoices(
        &self,
        currency_filter: Option<FfiCurrency>,
    ) -> Result<Vec<FfiStoredInvoice>, FfiError> {
        let store = self.lock_store()?;
        store
            .list_invoices(currency_filter.map(Into::into))
            .map(|rows| rows.into_iter().map(Into::into).collect())
            .map_err(|e| FfiError::Store(e.to_string()))
    }

    pub fn search(&self, query: String, limit: u32) -> Result<Vec<FfiSearchHit>, FfiError> {
        let store = self.lock_store()?;
        store
            .search(&query, limit as usize)
            .map(|hits| hits.into_iter().map(Into::into).collect())
            .map_err(|e| FfiError::Store(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffi_facade_round_trip_invoice_and_store() {
        let vision_box = ffi_bbox_from_vision(0.1, 0.7, 0.8, 0.1);
        assert!((vision_box.y - 0.2).abs() < 1e-4);

        let ocr_text = "\
HÓA ĐƠN GIÁ TRỊ GIA TĂNG
Đơn vị bán hàng: CÔNG TY CỔ PHẦN VIỄN THÔNG FPT
Mã số thuế: 0101778163
Ngày 15 tháng 12 năm 2026
Cộng tiền hàng: 1.136.364 đ
Tiền thuế GTGT (10%): 113.636 đ
Tổng cộng tiền thanh toán: 1.250.000đ";

        let analysis = ffi_analyze_document(
            vec![FfiOcrBlock {
                text: ocr_text.to_string(),
                bbox: Some(vision_box),
            }],
            "2026-12-28".to_string(),
        );
        assert_eq!(analysis.category, FfiDocCategory::Invoice);
        let inv = analysis.invoice.clone().expect("invoice extracted");
        assert_eq!(inv.total_amount, Some(1_250_000.0));
        assert_eq!(inv.currency, FfiCurrency::Vnd);

        let csv = ffi_export_invoices_csv(vec![inv.clone()]).expect("csv export");
        assert_eq!(&csv[..3], &[0xEF, 0xBB, 0xBF]);

        let xlsx = ffi_export_invoices_xlsx(vec![inv.clone()]).expect("xlsx export");
        assert_eq!(&xlsx[..4], b"PK\x03\x04");

        let store = FfiMinoStore::open_in_memory().expect("open store");
        store
            .upsert_document(
                FfiDocumentRecord {
                    id: "ffi-doc-1".into(),
                    title: analysis.suggested_filename.clone(),
                    category: analysis.category,
                    file_path: "/tmp/fpt.pdf".into(),
                    page_count: 1,
                    document_date: analysis.document_date.clone(),
                    ocr_text: ocr_text.into(),
                    created_at: "2026-12-15T10:00:00Z".into(),
                    updated_at: "2026-12-15T10:00:00Z".into(),
                },
                Some(inv),
            )
            .expect("upsert");

        let docs = store.list_documents(Some(FfiDocCategory::Invoice), 20).expect("list");
        assert_eq!(docs.len(), 1);
        let hits = store.search("vien thong fpt".into(), 10).expect("search");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].doc_id, "ffi-doc-1");
    }
}
