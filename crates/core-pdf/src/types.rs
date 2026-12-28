use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Normalized bounding box in top-left coordinate space (`0.0..=1.0`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PdfBBox {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl PdfBBox {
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
    pub fn from_apple_vision_bottom_left(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self::new(x, 1.0 - (y + height), width, height)
    }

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

/// An OCR text block embedded into the invisible Searchable PDF text layer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OcrTextLayerBlock {
    pub text: String,
    pub bbox: PdfBBox,
}

/// Input page image + OCR text blocks for generating a Searchable PDF.
#[derive(Debug, Clone)]
pub struct ScanPageInput {
    /// Encoded PNG or JPEG image bytes of the scanned page.
    pub image_bytes: Vec<u8>,
    /// OCR text blocks with normalized top-left bounding boxes.
    pub ocr_blocks: Vec<OcrTextLayerBlock>,
}

/// Document scan color filter applied to page images before PDF packaging.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ScanFilterMode {
    #[default]
    MagicColor,
    Original,
    BlackAndWhite,
}

/// Encoding and cleanup options for building Searchable PDFs.
#[derive(Debug, Clone, Copy)]
pub struct PdfBuildOptions {
    /// JPEG compression quality (`1..=100`, default `78` balances sharpness & tiny size).
    pub jpeg_quality: u8,
    /// Optional document enhancement (cleans paper background & sharpens dark ink).
    pub enhance_paper: bool,
    /// Optional safety target max edge in pixels (`None` preserves original size).
    pub max_edge_px: Option<u32>,
    /// Explicit scan filter mode; when `None`, falls back to `enhance_paper`.
    pub filter_mode: Option<ScanFilterMode>,
}

impl PdfBuildOptions {
    pub fn effective_filter_mode(&self) -> ScanFilterMode {
        if let Some(mode) = self.filter_mode {
            mode
        } else if self.enhance_paper {
            ScanFilterMode::MagicColor
        } else {
            ScanFilterMode::Original
        }
    }
}

impl Default for PdfBuildOptions {
    fn default() -> Self {
        Self {
            jpeg_quality: 78,
            enhance_paper: true,
            max_edge_px: None,
            filter_mode: None,
        }
    }
}

/// Redaction boxes to permanently burn into image pixels and remove from hidden PDF text.
#[derive(Debug, Clone)]
pub struct PageRedaction {
    /// 1-indexed PDF page number.
    pub page_number: u32,
    /// Normalized top-left boxes to permanently redact.
    pub boxes: Vec<PdfBBox>,
}

/// Errors produced by `core-pdf`.
#[derive(Debug, Error)]
pub enum PdfError {
    #[error("Image error: {0}")]
    Image(#[from] image::ImageError),
    #[error("PDF error: {0}")]
    Pdf(#[from] lopdf::Error),
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Invalid input: {0}")]
    InvalidInput(String),
}
