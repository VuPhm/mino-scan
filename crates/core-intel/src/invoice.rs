use regex::Regex;
use std::sync::OnceLock;

use crate::auto_namer::extract_document_date;
use crate::types::{Currency, ParsedInvoice};
use crate::vn_text::{clean_line_noise, fold_lower};

fn tax_id_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)(?:mst|ma so thue|tax\s*(?:id|code|no\.?)|vat\s*(?:id|reg\.?))[\s:#/.-]*([0-9]{9,14}(?:-[0-9]{3})?)").unwrap()
    })
}

fn invoice_num_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)(?:so hoa don|hoa don so|invoice\s*(?:no\.?|number|#)|inv\s*#?|(\bso\b))[\s:#.-]*([A-Z0-9][A-Z0-9\-/]{2,24})").unwrap()
    })
}

fn vat_rate_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(\d{1,2}(?:[.,]\d{1,2})?)\s*%").unwrap())
}

fn number_token_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    // Captures numbers like `1.250.000`, `1.250. 000`, `1,247.75`, `113.636`, `97.75`, `450,75`, `50000`.
    RE.get_or_init(|| {
        Regex::new(r"\d{1,4}(?:[.,]\s?\d{3})+(?:[.,]\d{1,2})?|\d+[.,]\d{1,2}|\d{4,}").unwrap()
    })
}

/// Detects the dominant currency inside OCR text.
pub fn detect_currency(text: &str) -> Currency {
    let lower = fold_lower(text);
    if text.contains('₫')
        || text.contains("VNĐ")
        || text.contains("vnđ")
        || lower.contains("vnd")
        || lower.contains("dong viet nam")
        || lower.contains("d/c")
        || text.contains("đ")
            && (lower.contains("tong cong") || lower.contains("tien hang") || lower.contains("gtgt"))
    {
        return Currency::Vnd;
    }
    if text.contains('$') || lower.contains("usd") || lower.contains("us dollar") {
        return Currency::Usd;
    }
    if text.contains('€') || lower.contains("eur") {
        return Currency::Eur;
    }
    if text.contains('£') || lower.contains("gbp") {
        return Currency::Gbp;
    }
    if text.contains('¥') || lower.contains("jpy") {
        return Currency::Jpy;
    }
    Currency::Unknown
}

/// Parses Vietnamese (`1.250.000`, `1.250.000,50`) and English (`1,247.75`, `97.75`) monetary strings.
pub fn parse_money_amount(raw: &str, currency_hint: Currency) -> Option<f64> {
    let compact: String = raw
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == '.' || *c == ',')
        .collect();
    if compact.is_empty() {
        return None;
    }

    let dots = compact.matches('.').count();
    let commas = compact.matches(',').count();

    let normalized = match (dots, commas) {
        (0, 0) => compact,
        (d, 0) if d > 1 => {
            // Multiple dots => Vietnamese/EU thousands separators (`1.250.000`).
            compact.replace('.', "")
        }
        (0, c) if c > 1 => {
            // Multiple commas => US/UK thousands separators (`1,250,000`).
            compact.replace(',', "")
        }
        (1, 0) => {
            let parts: Vec<&str> = compact.split('.').collect();
            // OCR may drop the first separator in 1.250.000, leaving 1250.000.
            if parts[1].len() == 3
                && (matches!(currency_hint, Currency::Vnd | Currency::Eur)
                    || (currency_hint == Currency::Unknown && parts[0].len() <= 4))
            {
                compact.replace('.', "")
            } else {
                compact
            }
        }
        (0, 1) => {
            let parts: Vec<&str> = compact.split(',').collect();
            if parts[1].len() == 3 {
                // `1,250` => thousands separator.
                compact.replace(',', "")
            } else {
                // `450,75` => decimal comma.
                compact.replace(',', ".")
            }
        }
        (_, _) => {
            let last_dot = compact.rfind('.').unwrap_or(0);
            let last_comma = compact.rfind(',').unwrap_or(0);
            if last_comma > last_dot {
                // Vietnamese/EU format: `1.250.000,50`
                compact.replace('.', "").replace(',', ".")
            } else {
                // English format: `1,250,000.50`
                compact.replace(',', "")
            }
        }
    };

    let val: f64 = normalized.parse().ok()?;
    if val.is_finite() && val >= 0.0 {
        Some(val)
    } else {
        None
    }
}

/// Extracts the largest plausible monetary amount from a single line after skipping percentage tokens.
fn extract_amount_from_line(line: &str, currency_hint: Currency) -> Option<f64> {
    let cleaned = clean_line_noise(line);
    let mut best: Option<f64> = None;

    for m in number_token_re().find_iter(&cleaned) {
        let after = &cleaned[m.end()..];
        let after_trimmed = after.trim_start();
        if after_trimmed.starts_with('%') {
            continue;
        }
        let before = &cleaned[..m.start()];
        let before_trimmed = before.trim_end();
        // Skip invoice year or date fragments like `2026` right after `/` or `-`
        if (before_trimmed.ends_with('/') || before_trimmed.ends_with('-'))
            && m.as_str().len() == 4
            && !m.as_str().contains('.')
            && !m.as_str().contains(',')
        {
            continue;
        }
        if let Some(val) = parse_money_amount(m.as_str(), currency_hint) {
            // Prefer the last amount on a financial line (e.g. "Thuế GTGT (10%): 113.636 đ").
            best = Some(val);
        }
    }

    best
}

fn line_currency_hint(line: &str, doc_currency: Currency) -> Currency {
    if line.contains('₫') || line.contains("VNĐ") || line.contains("đ") || fold_lower(line).contains("vnd")
    {
        Currency::Vnd
    } else if line.contains('$') || fold_lower(line).contains("usd") {
        Currency::Usd
    } else if line.contains('€') || fold_lower(line).contains("eur") {
        Currency::Eur
    } else {
        doc_currency
    }
}

/// Parses a Vietnamese VAT red invoice or an English commercial invoice/receipt into structured fields.
pub fn parse_invoice(text: &str) -> ParsedInvoice {
    let mut inv = ParsedInvoice::default();
    let doc_currency = detect_currency(text);
    inv.currency = doc_currency;
    inv.issue_date = extract_document_date(text);

    // Extract Tax ID (prioritize seller's tax ID near top of document)
    for line in text.lines() {
        let lower = fold_lower(line);
        if let Some(caps) = tax_id_re().captures(&lower) {
            inv.tax_id = Some(caps[1].to_string());
            break;
        }
    }

    // Use a bare "Số" only as a fallback, since it also occurs in "Mẫu số".
    'numbers: for line in text.lines() {
        let cleaned = clean_line_noise(line);
        let folded = crate::vn_text::fold_vietnamese(&cleaned);
        for caps in invoice_num_re().captures_iter(&folded) {
            let candidate = &caps[2];
            if !candidate.chars().any(|c| c.is_ascii_digit()) {
                continue;
            }
            if caps.get(1).is_none() {
                inv.invoice_number = Some(candidate.to_string());
                break 'numbers;
            }
            inv.invoice_number.get_or_insert_with(|| candidate.to_string());
        }
    }

    // Extract Vendor Name
    inv.vendor_name = extract_vendor_name(text);

    // Extract monetary lines
    let mut subtotal_candidates: Vec<f64> = Vec::new();
    let mut vat_candidates: Vec<f64> = Vec::new();
    let mut total_candidates: Vec<f64> = Vec::new();

    let mut lines = text.lines().peekable();
    while let Some(raw_line) = lines.next() {
        let line = clean_line_noise(raw_line);
        if line.is_empty() {
            continue;
        }
        let lower = fold_lower(&line);
        let hint = line_currency_hint(&line, doc_currency);

        // Skip lines that describe amount in words (`Bằng chữ: ...`).
        if lower.contains("bang chu") || lower.contains("in words") {
            continue;
        }

        let is_subtotal = lower.contains("cong tien hang")
            || lower.contains("tien truoc thue")
            || lower.contains("tong tien truoc thue")
            || lower.contains("subtotal")
            || lower.contains("sub-total")
            || lower.contains("sub total")
            || lower.contains("net total")
            || lower.contains("amount before tax");

        let is_vat = lower.contains("thue gtgt")
            || lower.contains("tien thue gtgt")
            || lower.contains("tien thue")
            || lower.contains("thue suat")
            || lower.contains("vat amount")
            || lower.starts_with("vat")
            || lower.contains("sales tax")
            || lower.starts_with("tax")
            || lower.contains(" tax:")
            || lower.contains(" tax (");

        let is_total = lower.contains("tong cong tien thanh toan")
            || lower.contains("tong tien thanh toan")
            || lower.contains("tong thanh toan")
            || lower.contains("tong cong")
            || lower.contains("grand total")
            || lower.contains("total due")
            || lower.contains("amount due")
            || lower.contains("balance due")
            || (lower.contains("total") && !is_subtotal);

        // OCR sometimes puts the value on its own line. Never borrow a
        // number from another labeled field.
        let mut amount = || {
            extract_amount_from_line(&line, hint).or_else(|| {
                static VALUE: OnceLock<Regex> = OnceLock::new();
                let value = VALUE.get_or_init(|| {
                    Regex::new(r"(?i)^(?:vnd|vnđ|usd|eur|gbp|jpy|[₫đ$€£¥])?\s*\d[\d., ]*\s*(?:vnd|vnđ|usd|eur|gbp|jpy|[₫đ$€£¥])?$").unwrap()
                });
                let next = clean_line_noise(lines.peek()?);
                if !value.is_match(&next) {
                    return None;
                }
                extract_amount_from_line(&next, line_currency_hint(&next, hint))
            })
        };

        if is_total && !lower.contains("cong tien hang") {
            if let Some(amt) = amount() {
                total_candidates.push(amt);
            }
            continue;
        }

        if is_subtotal {
            if let Some(amt) = amount() {
                subtotal_candidates.push(amt);
            }
            continue;
        }

        if is_vat && !lower.contains("ma so thue") && !lower.contains("tax id") && !lower.contains("tax code") && !lower.contains("hoa don") {
            if let Some(rate_caps) = vat_rate_re().captures(&line) {
                if let Ok(rate) = rate_caps[1].replace(',', ".").parse::<f64>() {
                    if (0.0..=30.0).contains(&rate) {
                        inv.vat_rate = Some(rate);
                    }
                }
            }
            if let Some(amt) = amount() {
                vat_candidates.push(amt);
            }
        }
    }

    // Resolve consistent `(subtotal, vat, total)` triple when multiple candidates exist.
    inv.subtotal = subtotal_candidates.last().copied();
    inv.vat_amount = vat_candidates.last().copied();
    inv.total_amount = total_candidates.last().copied();

    'outer: for &sub in &subtotal_candidates {
        for &vat in &vat_candidates {
            for &tot in &total_candidates {
                let tol = if doc_currency == Currency::Vnd { 2.0 } else { 0.05 };
                if (sub + vat - tot).abs() <= tol {
                    inv.subtotal = Some(sub);
                    inv.vat_amount = Some(vat);
                    inv.total_amount = Some(tot);
                    break 'outer;
                }
            }
        }
    }

    // Derive missing field when the other two are known.
    if inv.total_amount.is_none() {
        if let (Some(sub), Some(vat)) = (inv.subtotal, inv.vat_amount) {
            inv.total_amount = Some(round_for_currency(sub + vat, inv.currency));
        }
    }
    if inv.vat_rate.is_none() {
        if let (Some(sub), Some(vat)) = (inv.subtotal, inv.vat_amount) {
            if sub > 0.0 && vat > 0.0 {
                let pct = (vat / sub) * 100.0;
                // Snap common tax percentages cleanly if within 0.05%.
                for standard in [5.0, 8.0, 10.0, 15.0, 20.0] {
                    if (pct - standard).abs() <= 0.1 {
                        inv.vat_rate = Some(standard);
                        break;
                    }
                }
            }
        }
    }

    inv
}

fn round_for_currency(val: f64, currency: Currency) -> f64 {
    if currency == Currency::Vnd || currency == Currency::Jpy {
        val.round()
    } else {
        (val * 100.0).round() / 100.0
    }
}

fn extract_vendor_name(text: &str) -> Option<String> {
    let lines: Vec<String> = text
        .lines()
        .map(clean_line_noise)
        .filter(|l| !l.trim().is_empty())
        .collect();

    // Explicit Vietnamese or English seller label takes top priority.
    for line in &lines {
        let lower = fold_lower(line);
        if lower.contains("don vi ban hang")
            || lower.contains("don vi ban")
            || lower.contains("nguoi ban")
            || lower.contains("seller:")
            || lower.contains("vendor:")
            || lower.contains("merchant:")
            || lower.contains("from:")
        {
            if let Some((_, rhs)) = line.split_once(':') {
                let name = rhs.trim();
                if !name.is_empty() {
                    return Some(name.to_string());
                }
            }
        }
    }

    // Company legal suffix lines near the top of the document.
    for line in lines.iter().take(12) {
        let lower = fold_lower(line);
        if lower.contains("nguoi mua") || lower.contains("bill to") || lower.contains("don vi mua") {
            continue;
        }
        if lower.contains("cong ty")
            || lower.contains("inc.")
            || lower.contains("inc")
            || lower.contains("llc")
            || lower.contains("ltd")
            || lower.contains("corp")
            || lower.contains("company")
            || lower.contains("co., ltd")
        {
            return Some(line.clone());
        }
    }

    // Fallback: first non-header line
    for line in lines.iter().take(6) {
        let lower = fold_lower(line);
        if lower.contains("hoa don")
            || lower.contains("invoice")
            || lower.contains("mau so")
            || lower.contains("ky hieu")
            || lower.contains("ban the hien")
            || lower.contains("tax id")
            || lower.contains("mst")
            || lower.len() < 3
        {
            continue;
        }
        return Some(line.clone());
    }

    None
}
