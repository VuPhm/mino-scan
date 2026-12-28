use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Normalized bounding box in top-left coordinate space (`0.0..=1.0`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BoundingBox {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl BoundingBox {
    pub fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        let clamped_x = x.clamp(0.0, 1.0);
        let clamped_y = y.clamp(0.0, 1.0);
        let max_w = (1.0 - clamped_x).max(0.0);
        let max_h = (1.0 - clamped_y).max(0.0);
        Self {
            x: clamped_x,
            y: clamped_y,
            width: width.clamp(0.0, max_w),
            height: height.clamp(0.0, max_h),
        }
    }

    /// Converts an Apple Vision normalized bbox (origin bottom-left) to top-left origin.
    pub fn from_bottom_left(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self::new(x, 1.0 - (y + height), width, height)
    }

    /// Returns a padded bounding box clamped to `[0.0, 1.0]`.
    pub fn expanded(&self, pad_x: f32, pad_y: f32) -> Self {
        let x0 = (self.x - pad_x).max(0.0);
        let y0 = (self.y - pad_y).max(0.0);
        let x1 = (self.x + self.width + pad_x).min(1.0);
        let y1 = (self.y + self.height + pad_y).min(1.0);
        Self {
            x: x0,
            y: y0,
            width: (x1 - x0).max(0.0),
            height: (y1 - y0).max(0.0),
        }
    }

    pub fn intersects(&self, other: &Self) -> bool {
        let ax1 = self.x + self.width;
        let ay1 = self.y + self.height;
        let bx1 = other.x + other.width;
        let by1 = other.y + other.height;
        self.x < bx1 && ax1 > other.x && self.y < by1 && ay1 > other.y
    }
}

/// An OCR text segment with optional normalized bounding box.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OcrSpan {
    pub text: String,
    pub bbox: Option<BoundingBox>,
}

impl OcrSpan {
    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            bbox: None,
        }
    }

    pub fn with_bbox(text: impl Into<String>, bbox: BoundingBox) -> Self {
        Self {
            text: text.into(),
            bbox: Some(bbox),
        }
    }
}

/// Document classification categories used by the Auto-Namer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DocCategory {
    Invoice,
    Receipt,
    IdCard,
    Contract,
    Note,
    Document,
}

impl DocCategory {
    pub fn as_label(self) -> &'static str {
        match self {
            DocCategory::Invoice => "Invoice",
            DocCategory::Receipt => "Receipt",
            DocCategory::IdCard => "ID_Card",
            DocCategory::Contract => "Contract",
            DocCategory::Note => "Note",
            DocCategory::Document => "Document",
        }
    }

    pub fn parse_label(label: &str) -> Self {
        match label.trim().to_ascii_lowercase().as_str() {
            "invoice" => DocCategory::Invoice,
            "receipt" => DocCategory::Receipt,
            "id_card" | "idcard" | "id card" => DocCategory::IdCard,
            "contract" => DocCategory::Contract,
            "note" => DocCategory::Note,
            _ => DocCategory::Document,
        }
    }
}

/// Detected Personally Identifiable Information (PII) categories.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PiiKind {
    VnCccd,
    VnCmnd,
    Phone,
    BankAccount,
    CreditCard,
    Email,
    UsSsn,
    Iban,
}

impl PiiKind {
    pub fn as_label(self) -> &'static str {
        match self {
            PiiKind::VnCccd => "VN_CCCD",
            PiiKind::VnCmnd => "VN_CMND",
            PiiKind::Phone => "PHONE",
            PiiKind::BankAccount => "BANK_ACCOUNT",
            PiiKind::CreditCard => "CREDIT_CARD",
            PiiKind::Email => "EMAIL",
            PiiKind::UsSsn => "US_SSN",
            PiiKind::Iban => "IBAN",
        }
    }
}

/// A detected sensitive data span inside OCR text.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PiiMatch {
    pub kind: PiiKind,
    /// Exact matched text slice from the source span.
    pub value: String,
    /// Byte start offset within the source span/text.
    pub start: usize,
    /// Byte end offset (exclusive) within the source span/text.
    pub end: usize,
    /// Index of the input `OcrSpan` (`0` for plain-text calls).
    pub span_index: usize,
    /// Estimated tight bounding box of the matched sensitive value.
    pub redaction_bbox: Option<BoundingBox>,
    /// Bounding box of the containing OCR span.
    pub span_bbox: Option<BoundingBox>,
}

/// Supported currencies for invoice/receipt extraction.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Currency {
    Vnd,
    Usd,
    Eur,
    Gbp,
    Jpy,
    #[default]
    Unknown,
}

impl Currency {
    pub fn as_code(self) -> &'static str {
        match self {
            Currency::Vnd => "VND",
            Currency::Usd => "USD",
            Currency::Eur => "EUR",
            Currency::Gbp => "GBP",
            Currency::Jpy => "JPY",
            Currency::Unknown => "",
        }
    }

    pub fn parse_code(code: &str) -> Self {
        match code.trim().to_ascii_uppercase().as_str() {
            "VND" | "VNĐ" | "Đ" => Currency::Vnd,
            "USD" | "$" => Currency::Usd,
            "EUR" | "€" => Currency::Eur,
            "GBP" | "£" => Currency::Gbp,
            "JPY" | "¥" => Currency::Jpy,
            _ => Currency::Unknown,
        }
    }
}

/// Structured fields extracted from a Vietnamese or English invoice/receipt.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ParsedInvoice {
    pub vendor_name: Option<String>,
    pub tax_id: Option<String>,
    pub invoice_number: Option<String>,
    /// Normalized ISO date (`YYYY-MM-DD`).
    pub issue_date: Option<String>,
    pub subtotal: Option<f64>,
    /// Tax percentage, e.g. `10.0` for 10% VAT.
    pub vat_rate: Option<f64>,
    pub vat_amount: Option<f64>,
    pub total_amount: Option<f64>,
    pub currency: Currency,
}

/// High-level analysis output for a scanned document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DocumentAnalysis {
    pub category: DocCategory,
    pub suggested_filename: String,
    pub document_date: Option<String>,
    pub pii_matches: Vec<PiiMatch>,
    pub invoice: Option<ParsedInvoice>,
}

/// Error type returned by `core-intel` operations.
#[derive(Debug, Error)]
pub enum IntelError {
    #[error("Export error: {0}")]
    Export(String),
    #[error("XLSX error: {0}")]
    Xlsx(#[from] rust_xlsxwriter::XlsxError),
    #[error("Serialization error: {0}")]
    Serialization(#[from] serde_json::Error),
}
