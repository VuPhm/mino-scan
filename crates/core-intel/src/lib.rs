pub mod auto_namer;
pub mod export;
pub mod invoice;
pub mod pii;
pub mod types;
pub mod vn_text;

pub use auto_namer::{classify_document, extract_document_date, generate_clean_filename};
pub use export::{export_invoices_csv, export_invoices_xlsx};
pub use invoice::{detect_currency, parse_invoice, parse_money_amount};
pub use pii::{detect_pii_in_spans, detect_pii_in_text};
pub use types::{
    BoundingBox, Currency, DocCategory, DocumentAnalysis, IntelError, OcrSpan, ParsedInvoice,
    PiiKind, PiiMatch,
};
pub use vn_text::{clean_line_noise, fold_lower, fold_vietnamese, slugify_filename_part};

/// End-to-end document intelligence pipeline over OCR spans.
pub fn analyze_document(spans: &[OcrSpan], fallback_date: &str) -> DocumentAnalysis {
    let full_text = spans
        .iter()
        .map(|s| s.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");

    let category = classify_document(&full_text);
    let pii_matches = detect_pii_in_spans(spans);
    let invoice = if matches!(category, DocCategory::Invoice | DocCategory::Receipt) {
        Some(parse_invoice(&full_text))
    } else {
        None
    };

    let vendor_hint = invoice.as_ref().and_then(|inv| inv.vendor_name.as_deref());
    let date_hint = invoice.as_ref().and_then(|inv| inv.issue_date.as_deref());
    let document_date = date_hint
        .map(ToOwned::to_owned)
        .or_else(|| extract_document_date(&full_text));
    let suggested_filename = generate_clean_filename(
        &full_text,
        category,
        vendor_hint,
        date_hint,
        fallback_date,
    );

    DocumentAnalysis {
        category,
        suggested_filename,
        document_date,
        pii_matches,
        invoice,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Read};

    const VN_VAT_INVOICE: &str = "\
HÓA ĐƠN GIÁ TRỊ GIA TĂNG (VAT INVOICE)
Mẫu số: 1  Ký hiệu: 1C26TAA  Số: 00045821
Ngày 15 tháng 12 năm 2026
Đơn vị bán hàng: CÔNG TY CỔ PHẦN VIỄN THÔNG FPT
Mã số thuế: 0101778163
Địa chỉ: Tầng 2, Tòa nhà FPT, Quận Cầu Giấy, Hà Nội
Điện thoại: 024 7300 2222  [ĐÃ THU TIỀN]
STK: 19036812345678 - Ngân hàng Techcombank
Đơn vị mua hàng: Công ty TNHH MinoScan
Cộng tiền hàng: 1.136.364 đ
Thuế suất GTGT: 10%   Tiền thuế GTGT: 113.636 đ
Tổng cộng tiền thanh toán: 1.250.000đ
Bằng chữ: Một triệu hai trăm năm mươi nghìn đồng chẵn.";

    const EN_INVOICE: &str = "\
Acme Cloud Services Inc.
Tax ID: 84-1234567
Invoice #: INV-2026-1042
Invoice Date: December 18, 2026
Bill To: MinoScan Studio LLC
Billing Email: billing@acmecloud.io
Support: +1 (415) 555-0199
Subtotal: $1,150.00
Sales Tax (8.5%): $97.75
Total Due: $1,247.75";

    const VN_CCCD_DOC: &str = "\
CỘNG HÒA XÃ HỘI CHỦ NGHĨA VIỆT NAM
Độc lập - Tự do - Hạnh phúc
CĂN CƯỚC CÔNG DÂN
Số / No.: 079095012345
Họ và tên / Full name: Nguyễn Văn An
Ngày sinh: 12/04/1995
SĐT liên hệ: 0909 123 456
Email: an.nguyen@example.vn
Ngày cấp: 20/08/2024";

    #[test]
    fn parses_vietnamese_vat_invoice_1_250_000_vnd() {
        let spans = vec![OcrSpan::plain(VN_VAT_INVOICE)];
        let analysis = analyze_document(&spans, "2026-12-28");

        assert_eq!(analysis.category, DocCategory::Invoice);
        assert_eq!(analysis.document_date.as_deref(), Some("2026-12-15"));
        assert!(
            analysis
                .suggested_filename
                .starts_with("2026-12-15_Invoice_"),
            "unexpected filename: {}",
            analysis.suggested_filename
        );
        assert!(analysis.suggested_filename.ends_with(".pdf"));

        let inv = analysis.invoice.expect("invoice must be parsed");
        assert_eq!(
            inv.vendor_name.as_deref(),
            Some("CÔNG TY CỔ PHẦN VIỄN THÔNG FPT")
        );
        assert_eq!(inv.tax_id.as_deref(), Some("0101778163"));
        assert_eq!(inv.invoice_number.as_deref(), Some("00045821"));
        assert_eq!(inv.issue_date.as_deref(), Some("2026-12-15"));
        assert_eq!(inv.subtotal, Some(1_136_364.0));
        assert_eq!(inv.vat_rate, Some(10.0));
        assert_eq!(inv.vat_amount, Some(113_636.0));
        assert_eq!(inv.total_amount, Some(1_250_000.0));
        assert_eq!(inv.currency, Currency::Vnd);

        // Corporate MST (0101778163) must NOT be flagged as Phone or BankAccount PII.
        assert!(
            !analysis.pii_matches.iter().any(|m| m.value.contains("0101778163")),
            "corporate MST falsely flagged as PII: {:?}",
            analysis.pii_matches
        );
        // Bank account & landline phone SHOULD be detected.
        assert!(
            analysis
                .pii_matches
                .iter()
                .any(|m| m.kind == PiiKind::BankAccount && m.value.contains("19036812345678"))
        );
        assert!(
            analysis
                .pii_matches
                .iter()
                .any(|m| m.kind == PiiKind::Phone && m.value.contains("024 7300 2222"))
        );
    }

    #[test]
    fn parses_ocr_amounts_with_missing_first_separator() {
        for currency in [Currency::Vnd, Currency::Eur, Currency::Unknown] {
            assert_eq!(parse_money_amount("1250.000", currency), Some(1_250_000.0));
            assert_eq!(parse_money_amount("1136.364", currency), Some(1_136_364.0));
        }
        assert_eq!(parse_money_amount("1250.000", Currency::Usd), Some(1250.0));
        let inv = parse_invoice("Tổng cộng tiền thanh toán: 1250.000 đ");
        assert_eq!(inv.total_amount, Some(1_250_000.0));
    }

    #[test]
    fn parses_invoice_number_and_split_ocr_lines() {
        let inv = parse_invoice(
            "Mẫu số: 001\nSố hóa đơn: 00045821\nCộng tiền hàng:\n1136.364 đ\n\
             Tiền thuế GTGT (10%):\n113.636 đ\nTổng cộng tiền thanh toán:\n1250.000 đ",
        );
        assert_eq!(inv.invoice_number.as_deref(), Some("00045821"));
        assert_eq!(inv.subtotal, Some(1_136_364.0));
        assert_eq!(inv.vat_amount, Some(113_636.0));
        assert_eq!(inv.vat_rate, Some(10.0));
        let total = parse_invoice("Tổng cộng tiền thanh toán:\n1250.000 đ");
        assert_eq!(total.total_amount, Some(1_250_000.0));
        let missing = parse_invoice("Subtotal:\nTotal: $1,250.00");
        assert_eq!(missing.subtotal, None);
    }

    #[test]
    fn recognizes_landlines_even_with_bank_context() {
        for line in [
            "Điện thoại: 024 7300 2222",
            "Vietcombank | Điện thoại: 024 7300 2222",
            "STK: 123456789 | SĐT: 024 7300 2222",
            "024 7300 2222 | Vietcombank",
            "MST: 0101778163 | Điện thoại: 024 7300 2222",
        ] {
            let matches = detect_pii_in_text(line);
            let kinds: Vec<_> = matches
                .iter()
                .filter(|m| m.value == "024 7300 2222")
                .map(|m| &m.kind)
                .collect();
            assert_eq!(kinds, [&PiiKind::Phone], "{line}");
        }
    }

    #[test]
    fn parses_english_usd_invoice() {
        let spans = vec![OcrSpan::plain(EN_INVOICE)];
        let analysis = analyze_document(&spans, "2026-12-28");

        assert_eq!(analysis.category, DocCategory::Invoice);
        assert_eq!(analysis.document_date.as_deref(), Some("2026-12-18"));
        assert_eq!(
            analysis.suggested_filename,
            "2026-12-18_Invoice_Acme_Cloud_Services_Inc.pdf"
        );

        let inv = analysis.invoice.expect("invoice must be parsed");
        assert_eq!(inv.vendor_name.as_deref(), Some("Acme Cloud Services Inc."));
        assert_eq!(inv.invoice_number.as_deref(), Some("INV-2026-1042"));
        assert_eq!(inv.issue_date.as_deref(), Some("2026-12-18"));
        assert_eq!(inv.subtotal, Some(1_150.0));
        assert_eq!(inv.vat_rate, Some(8.5));
        assert_eq!(inv.vat_amount, Some(97.75));
        assert_eq!(inv.total_amount, Some(1_247.75));
        assert_eq!(inv.currency, Currency::Usd);

        assert!(
            analysis
                .pii_matches
                .iter()
                .any(|m| m.kind == PiiKind::Email && m.value == "billing@acmecloud.io")
        );
        assert!(
            analysis
                .pii_matches
                .iter()
                .any(|m| m.kind == PiiKind::Phone && m.value.contains("415"))
        );
    }

    #[test]
    fn detects_vn_cccd_stk_phone_and_intl_ssn_iban_with_bboxes() {
        let spans = vec![
            OcrSpan::with_bbox(
                "CĂN CƯỚC CÔNG DÂN",
                BoundingBox::new(0.1, 0.1, 0.6, 0.06),
            ),
            OcrSpan::with_bbox(
                "Số / No.: 079095012345",
                BoundingBox::new(0.1, 0.2, 0.6, 0.05),
            ),
            OcrSpan::with_bbox(
                "Họ và tên / Full name: Nguyễn Văn An",
                BoundingBox::new(0.1, 0.28, 0.75, 0.05),
            ),
            OcrSpan::with_bbox(
                "SĐT: +84 912 345 678 | SSN: 123-45-6789 | IBAN: DE89370400440532013000",
                BoundingBox::new(0.05, 0.4, 0.9, 0.05),
            ),
        ];

        let analysis = analyze_document(&spans, "2026-12-28");
        assert_eq!(analysis.category, DocCategory::IdCard);
        assert!(analysis.suggested_filename.contains("_ID_Card_Nguyen_Van_An.pdf"));

        let cccd = analysis
            .pii_matches
            .iter()
            .find(|m| m.kind == PiiKind::VnCccd)
            .expect("CCCD 12 digits must be detected");
        assert_eq!(cccd.value, "079095012345");
        let bbox = cccd.redaction_bbox.expect("CCCD must carry redaction_bbox");
        assert!(bbox.x > 0.2 && bbox.width < 0.6 && bbox.y >= 0.19);

        assert!(
            analysis
                .pii_matches
                .iter()
                .any(|m| m.kind == PiiKind::Phone && m.value.contains("+84 912 345 678"))
        );
        assert!(
            analysis
                .pii_matches
                .iter()
                .any(|m| m.kind == PiiKind::UsSsn && m.value == "123-45-6789")
        );
        assert!(
            analysis
                .pii_matches
                .iter()
                .any(|m| m.kind == PiiKind::Iban && m.value == "DE89370400440532013000")
        );

        let plain_cccd_analysis = analyze_document(&[OcrSpan::plain(VN_CCCD_DOC)], "2026-12-28");
        assert_eq!(plain_cccd_analysis.category, DocCategory::IdCard);
        assert!(
            plain_cccd_analysis
                .pii_matches
                .iter()
                .any(|m| m.kind == PiiKind::VnCccd && m.value == "079095012345")
        );
        assert!(
            plain_cccd_analysis
                .pii_matches
                .iter()
                .any(|m| m.kind == PiiKind::Phone && m.value.contains("0909 123 456"))
        );
        assert!(
            plain_cccd_analysis
                .pii_matches
                .iter()
                .any(|m| m.kind == PiiKind::Email && m.value == "an.nguyen@example.vn")
        );
    }

    #[test]
    fn exports_csv_with_utf8_bom_and_valid_xlsx() {
        let vn_inv = parse_invoice(VN_VAT_INVOICE);
        let en_inv = parse_invoice(EN_INVOICE);
        let invoices = vec![vn_inv, en_inv];

        // CSV check
        let csv_bytes = export_invoices_csv(&invoices).expect("csv export must succeed");
        assert_eq!(&csv_bytes[..3], &[0xEF, 0xBB, 0xBF], "CSV must start with UTF-8 BOM");
        let csv_text = std::str::from_utf8(&csv_bytes[3..]).expect("CSV must be valid UTF-8");
        assert!(csv_text.contains("CÔNG TY CỔ PHẦN VIỄN THÔNG FPT"));
        assert!(csv_text.contains("1250000"));
        assert!(csv_text.contains("VND"));
        assert!(csv_text.contains("Acme Cloud Services Inc."));
        assert!(csv_text.contains("1247.75"));
        assert!(csv_text.contains("USD"));

        // XLSX check (verify OpenXML ZIP magic bytes and embedded XML contents)
        let xlsx_bytes = export_invoices_xlsx(&invoices).expect("xlsx export must succeed");
        assert_eq!(&xlsx_bytes[..4], b"PK\x03\x04", "XLSX must be a valid ZIP container");
        // Ensure we can locate sheet1.xml and sharedStrings.xml names inside the ZIP header table.
        let lossy = String::from_utf8_lossy(&xlsx_bytes);
        assert!(lossy.contains("xl/worksheets/sheet1.xml"));
        assert!(lossy.contains("xl/workbook.xml"));
        // Verify buffer is non-trivial and readable via a minimal check with Read trait unused warning avoided.
        let mut cursor = Cursor::new(&xlsx_bytes);
        let mut header = [0u8; 4];
        cursor.read_exact(&mut header).unwrap();
        assert_eq!(&header, b"PK\x03\x04");
    }

    #[test]
    fn parses_money_formats_accurately() {
        assert_eq!(parse_money_amount("1.250.000", Currency::Vnd), Some(1_250_000.0));
        assert_eq!(parse_money_amount("1.250. 000", Currency::Vnd), Some(1_250_000.0));
        assert_eq!(parse_money_amount("113.636", Currency::Vnd), Some(113_636.0));
        assert_eq!(parse_money_amount("1.250.000,50", Currency::Vnd), Some(1_250_000.5));
        assert_eq!(parse_money_amount("$1,247.75", Currency::Usd), Some(1_247.75));
        assert_eq!(parse_money_amount("€450,75", Currency::Eur), Some(450.75));
    }
}
