export interface BBox {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface OcrBlock {
  text: string;
  bbox?: BBox | null;
}

export type DocCategory = 'Invoice' | 'Receipt' | 'IdCard' | 'Contract' | 'Note' | 'Document';

export type PiiKind =
  | 'VnCccd'
  | 'VnCmnd'
  | 'Phone'
  | 'BankAccount'
  | 'CreditCard'
  | 'Email'
  | 'UsSsn'
  | 'Iban';

export interface PiiMatch {
  kind: PiiKind;
  value: string;
  start: number;
  end: number;
  span_index: number;
  redaction_bbox?: BBox | null;
  span_bbox?: BBox | null;
}

export type Currency = 'Vnd' | 'Usd' | 'Eur' | 'Gbp' | 'Jpy' | 'Unknown';

export interface ParsedInvoice {
  vendor_name?: string | null;
  tax_id?: string | null;
  invoice_number?: string | null;
  issue_date?: string | null;
  subtotal?: number | null;
  vat_rate?: number | null;
  vat_amount?: number | null;
  total_amount?: number | null;
  currency: Currency;
}

export interface DocumentAnalysis {
  category: DocCategory;
  suggested_filename: string;
  document_date?: string | null;
  pii_matches: PiiMatch[];
  invoice?: ParsedInvoice | null;
}

export type ScanFilterMode = 'magic_color' | 'original' | 'bw';

export interface QuadPoint {
  x: number;
  y: number;
}

export interface DocumentQuad {
  top_left: QuadPoint;
  top_right: QuadPoint;
  bottom_right: QuadPoint;
  bottom_left: QuadPoint;
  confidence: number;
}

export interface ScanPageInputConfig {
  buffer: ArrayBuffer;
  mimeType: string;
  corners: [QuadPoint, QuadPoint, QuadPoint, QuadPoint];
  filterMode: ScanFilterMode;
}

export interface PdfBuildOptions {
  jpeg_quality: number;
  enhance_paper: boolean;
  max_edge_px?: number | null;
  filter_mode?: ScanFilterMode;
}

export interface PageRedaction {
  page_number: number;
  boxes: BBox[];
}

export interface StoredDocument {
  id: string;
  filename: string;
  category: DocCategory;
  documentDate: string | null;
  pageCount: number;
  fileSizeBytes: number;
  ocrText: string;
  searchFolded: string;
  piiMatches: PiiMatch[];
  redactedCount: number;
  hasInvoice: boolean;
  invoiceTotal: number | null;
  invoiceCurrency: Currency | null;
  pdfKey: string;
  thumbnailKey: string | null;
  createdAt: string;
  updatedAt: string;
}

export interface StoredInvoice {
  docId: string;
  filename: string;
  invoice: ParsedInvoice;
  updatedAt: string;
}

export interface ScanProgress {
  stage: 'ram-guard' | 'warping' | 'ocr-loading' | 'ocr-recognizing' | 'analyzing' | 'building-pdf' | 'saving' | 'done';
  percent: number;
  message: string;
  fileIndex?: number;
  fileCount?: number;
}

export interface ProcessedScanResult {
  pdfBytes: Uint8Array;
  thumbnailBytes: Uint8Array;
  ocrBlocks: OcrBlock[];
  ocrText: string;
  analysis: DocumentAnalysis;
  searchFolded: string;
  pageCount: number;
}

export type AppLang = 'vi' | 'en';
