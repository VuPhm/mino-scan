use regex::Regex;
use std::ops::Range;
use std::sync::OnceLock;

use crate::types::{BoundingBox, OcrSpan, PiiKind, PiiMatch};
use crate::vn_text::fold_lower;

fn email_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)\b[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}\b").unwrap()
    })
}

fn us_ssn_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\b(\d{3})-(\d{2})-(\d{4})\b").unwrap())
}

fn iban_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\b[A-Z]{2}\d{2}(?:[\s-]?[A-Z0-9]){11,30}\b").unwrap())
}

fn vn_cccd_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    // Matches 12-digit CCCD with optional single spaces (e.g. `079095012345` or `079 095 012 345`).
    RE.get_or_init(|| Regex::new(r"(?:^|[^\d])((?:0\d{2})\s?\d{3}\s?\d{3}\s?\d{3})(?:[^\d]|$)").unwrap())
}

fn vn_cmnd_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?:^|[^\d])(\d{9})(?:[^\d]|$)").unwrap())
}

fn vn_phone_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?:^|[^\d+])((?:\+84|0084|84|0)[\s.-]?(?:3|5|7|8|9)\d{2}[\s.-]?\d{3}[\s.-]?\d{3}|(?:\+84|0084|84|0)[\s.-]?(?:3|5|7|8|9)\d{8}|(?:\+84|0084|84|0)[\s.-]?2\d{1,2}[\s.-]?\d{3,4}[\s.-]?\d{3,4})(?:[^\d]|$)",
        )
        .unwrap()
    })
}

fn intl_phone_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?:^|[^\d+])(\+1[\s.-]?\(?\d{3}\)?[\s.-]?\d{3}[\s.-]?\d{4})(?:[^\d]|$)").unwrap()
    })
}

fn credit_card_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?:^|[^\d])((?:\d{4}[\s-]?){3}\d{1,7}|\d{13,19})(?:[^\d]|$)").unwrap()
    })
}

fn bank_account_num_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?:^|[^\d])(\d[\d\s-]{6,22}\d)(?:[^\d]|$)").unwrap())
}

fn digits_only(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_digit()).collect()
}

fn is_valid_cccd_digits(digits: &str) -> bool {
    if digits.len() != 12 || !digits.chars().all(|c| c.is_ascii_digit()) {
        return false;
    }
    let province: u32 = match digits[..3].parse() {
        Ok(v) => v,
        Err(_) => return false,
    };
    (1..=96).contains(&province)
}

fn is_valid_ssn(g1: &str, g2: &str, g3: &str) -> bool {
    let a: u32 = g1.parse().unwrap_or(0);
    let b: u32 = g2.parse().unwrap_or(0);
    let c: u32 = g3.parse().unwrap_or(0);
    a != 0 && a != 666 && a < 900 && b != 0 && c != 0
}

fn luhn_valid(digits: &str) -> bool {
    if !(13..=19).contains(&digits.len()) || !digits.chars().all(|c| c.is_ascii_digit()) {
        return false;
    }
    let mut sum = 0u32;
    let mut double = false;
    for ch in digits.chars().rev() {
        let mut d = ch.to_digit(10).unwrap_or(0);
        if double {
            d *= 2;
            if d > 9 {
                d -= 9;
            }
        }
        sum += d;
        double = !double;
    }
    sum > 0 && sum % 10 == 0
}

fn iban_mod97_valid(raw: &str) -> bool {
    let clean: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase())
        .collect();
    if !(15..=34).contains(&clean.len()) {
        return false;
    }
    let (head, tail) = clean.split_at(4);
    let rearranged = format!("{tail}{head}");
    let mut rem: u32 = 0;
    for ch in rearranged.chars() {
        if ch.is_ascii_digit() {
            rem = (rem * 10 + (ch as u32 - b'0' as u32)) % 97;
        } else if ch.is_ascii_uppercase() {
            let val = (ch as u32 - b'A' as u32) + 10;
            rem = (rem * 10 + (val / 10)) % 97;
            rem = (rem * 10 + (val % 10)) % 97;
        } else {
            return false;
        }
    }
    rem == 1
}

/// Checks whether the text shortly before `start` indicates a corporate Tax ID (`MST` / `Tax ID`)
/// so that 10-digit tax codes like `0101778163` are not misclassified as phone numbers or bank accounts.
fn is_tax_id_context(text: &str, start: usize) -> bool {
    let window_start = floor_char_boundary(text, start.saturating_sub(40));
    let prefix = fold_lower(&text[window_start..start]);
    let tax_markers = [
        "mst",
        "ma so thue",
        "tax id",
        "tax code",
        "vat id",
        "vat reg",
        "ein",
    ];
    if let Some(pos) = tax_markers.iter().filter_map(|m| prefix.rfind(m)).max() {
        let between = &prefix[pos..];
        return !between.contains("sdt")
            && !between.contains("tel")
            && !between.contains("phone")
            && !between.contains("stk")
            && !between.contains("tai khoan");
    }
    false
}

fn has_phone_context(text: &str, start: usize) -> bool {
    let window_start = floor_char_boundary(text, start.saturating_sub(32));
    let prefix = fold_lower(&text[window_start..start]);
    let label = prefix.trim_end_matches([' ', ':', '-', '.']);
    ["sdt", "dien thoai", "phone", "tel", "mobile", "hotline", "dt"]
        .iter()
        .any(|m| label.ends_with(m))
}

fn has_bank_context(line: &str) -> bool {
    let lower = fold_lower(line);
    let markers = [
        "stk",
        "so tai khoan",
        "so tk",
        "tai khoan",
        "account no",
        "account number",
        "acct",
        "vietqr",
        "bank",
        "ngan hang",
        "vietcombank",
        "techcombank",
        "mbbank",
        "mb bank",
        "bidv",
        "vietinbank",
        "acb",
        "vpbank",
        "tpbank",
        "agribank",
        "sacombank",
        "hdbank",
        "vib",
        "shb",
        "msb",
        "ocb",
        "seabank",
        "lpbank",
        "eximbank",
    ];
    markers.iter().any(|m| lower.contains(m))
}

fn has_bank_prefix_near(line: &str, start: usize) -> bool {
    let window_start = floor_char_boundary(line, start.saturating_sub(36));
    let prefix = fold_lower(&line[window_start..start]);
    [
        "stk",
        "so tai khoan",
        "so tk",
        "tai khoan",
        "account no",
        "account number",
        "acct",
        "tk:",
        "tk ",
        "vietqr",
    ]
    .iter()
    .any(|m| prefix.contains(m))
}

fn has_cccd_context(line: &str) -> bool {
    let lower = fold_lower(line);
    lower.contains("cccd")
        || lower.contains("can cuoc")
        || lower.contains("citizen")
        || lower.contains("so / no")
        || lower.contains("so/no")
        || lower.contains("no.")
        || lower.contains("id no")
        || lower.contains("so:")
}

fn has_cmnd_context(line: &str) -> bool {
    let lower = fold_lower(line);
    lower.contains("cmnd") || lower.contains("chung minh") || lower.contains("id no")
}

fn has_invoice_number_context(line: &str, start: usize) -> bool {
    let window_start = floor_char_boundary(line, start.saturating_sub(28));
    let prefix = fold_lower(&line[window_start..start]);
    prefix.contains("so hoa don")
        || prefix.contains("invoice")
        || prefix.contains("ky hieu")
        || prefix.contains("mau so")
        || prefix.contains("ma tra cuu")
}

fn floor_char_boundary(s: &str, mut idx: usize) -> usize {
    if idx >= s.len() {
        return s.len();
    }
    while idx > 0 && !s.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

fn overlaps(range: &Range<usize>, occupied: &[Range<usize>]) -> bool {
    occupied.iter().any(|r| range.start < r.end && range.end > r.start)
}

/// Detects PII in plain text (no bounding boxes).
pub fn detect_pii_in_text(text: &str) -> Vec<PiiMatch> {
    detect_pii_in_single_span(text, 0, None)
}

/// Detects PII across OCR spans and estimates proportional tight `redaction_bbox` values
/// for each sensitive match inside its parent span bounding box.
pub fn detect_pii_in_spans(spans: &[OcrSpan]) -> Vec<PiiMatch> {
    let mut matches = Vec::new();
    for (idx, span) in spans.iter().enumerate() {
        matches.extend(detect_pii_in_single_span(&span.text, idx, span.bbox));
    }
    matches
}

fn detect_pii_in_single_span(
    text: &str,
    span_index: usize,
    span_bbox: Option<BoundingBox>,
) -> Vec<PiiMatch> {
    let mut results: Vec<PiiMatch> = Vec::new();
    let mut occupied: Vec<Range<usize>> = Vec::new();

    // Process line by line so local context checks (e.g. MST, STK, CMND) remain sharp.
    let mut line_offset = 0usize;
    for raw_line in text.split_inclusive('\n') {
        let line = raw_line.trim_end_matches(&['\r', '\n'][..]);
        scan_line(
            line,
            line_offset,
            span_index,
            span_bbox,
            text,
            &mut occupied,
            &mut results,
        );
        line_offset += raw_line.len();
    }
    // Handle text with no trailing newline or empty trailing slice already covered by split_inclusive.
    if text.is_empty() {
        return results;
    }

    results.sort_by_key(|m| m.start);
    results
}

fn estimate_sub_bbox(text: &str, start: usize, end: usize, span_bbox: Option<BoundingBox>) -> Option<BoundingBox> {
    let bbox = span_bbox?;
    let total_chars = text.chars().count();
    if total_chars == 0 {
        return Some(bbox);
    }
    let start_char = text[..start].chars().count();
    let end_char = text[..end].chars().count();
    let frac_start = start_char as f32 / total_chars as f32;
    let frac_end = end_char as f32 / total_chars as f32;
    let sub = BoundingBox::new(
        bbox.x + bbox.width * frac_start,
        bbox.y,
        bbox.width * (frac_end - frac_start),
        bbox.height,
    );
    // Slight padding so JPEG compression / antialiasing never leaves edges legible.
    Some(sub.expanded(0.004, 0.003))
}

struct SpanCtx<'a> {
    full_text: &'a str,
    span_index: usize,
    span_bbox: Option<BoundingBox>,
}

fn push_match(
    results: &mut Vec<PiiMatch>,
    occupied: &mut Vec<Range<usize>>,
    ctx: &SpanCtx<'_>,
    kind: PiiKind,
    range: Range<usize>,
) {
    if overlaps(&range, occupied) {
        return;
    }
    let value = ctx.full_text[range.start..range.end].to_string();
    let redaction_bbox = estimate_sub_bbox(ctx.full_text, range.start, range.end, ctx.span_bbox);
    occupied.push(range.clone());
    results.push(PiiMatch {
        kind,
        value,
        start: range.start,
        end: range.end,
        span_index: ctx.span_index,
        redaction_bbox,
        span_bbox: ctx.span_bbox,
    });
}

fn scan_line(
    line: &str,
    line_offset: usize,
    span_index: usize,
    span_bbox: Option<BoundingBox>,
    full_text: &str,
    occupied: &mut Vec<Range<usize>>,
    results: &mut Vec<PiiMatch>,
) {
    let ctx = SpanCtx {
        full_text,
        span_index,
        span_bbox,
    };

    // 1. Email
    for m in email_re().find_iter(line) {
        push_match(
            results,
            occupied,
            &ctx,
            PiiKind::Email,
            (line_offset + m.start())..(line_offset + m.end()),
        );
    }

    // 2. US SSN
    for caps in us_ssn_re().captures_iter(line) {
        let Some(whole) = caps.get(0) else { continue };
        if is_valid_ssn(&caps[1], &caps[2], &caps[3]) {
            push_match(
                results,
                occupied,
                &ctx,
                PiiKind::UsSsn,
                (line_offset + whole.start())..(line_offset + whole.end()),
            );
        }
    }

    // 3. IBAN (ISO 7064 Mod-97 validated)
    for m in iban_re().find_iter(line) {
        let trimmed = m.as_str().trim();
        let trim_lead = m.as_str().len() - m.as_str().trim_start().len();
        let abs_start = line_offset + m.start() + trim_lead;
        let abs_end = abs_start + trimmed.len();
        if iban_mod97_valid(trimmed) {
            push_match(results, occupied, &ctx, PiiKind::Iban, abs_start..abs_end);
        }
    }

    let line_has_bank = has_bank_context(line);
    let line_has_cccd = has_cccd_context(line);

    // 4. Vietnamese Bank Account (when line has explicit STK / bank context)
    if line_has_bank {
        for caps in bank_account_num_re().captures_iter(line) {
            let Some(inner) = caps.get(1) else { continue };
            let digits = digits_only(inner.as_str());
            if !(8..=19).contains(&digits.len()) {
                continue;
            }
            if is_tax_id_context(line, inner.start())
                || has_invoice_number_context(line, inner.start())
            {
                continue;
            }
            let abs_start = line_offset + inner.start();
            let abs_end = line_offset + inner.end();
            // An explicit phone label takes precedence over nearby bank details.
            let looks_like_phone = (digits.len() == 10 && digits.starts_with('0'))
                || (digits.len() == 11 && digits.starts_with("02"));
            let bank_prefix = has_bank_prefix_near(line, inner.start());
            if looks_like_phone && (!bank_prefix || has_phone_context(line, inner.start())) {
                continue;
            }
            if bank_prefix || digits.len() >= 9 {
                push_match(
                    results,
                    occupied,
                    &ctx,
                    PiiKind::BankAccount,
                    abs_start..abs_end,
                );
            }
        }
    }

    // 5. Credit Card (Luhn checksum validated)
    for caps in credit_card_re().captures_iter(line) {
        let Some(inner) = caps.get(1) else { continue };
        let digits = digits_only(inner.as_str());
        if luhn_valid(&digits) {
            push_match(
                results,
                occupied,
                &ctx,
                PiiKind::CreditCard,
                (line_offset + inner.start())..(line_offset + inner.end()),
            );
        }
    }

    // 6. Vietnamese CCCD (12 digits with valid province code 001..=096)
    for caps in vn_cccd_re().captures_iter(line) {
        let Some(inner) = caps.get(1) else { continue };
        let digits = digits_only(inner.as_str());
        if !is_valid_cccd_digits(&digits) {
            continue;
        }
        if is_tax_id_context(line, inner.start()) {
            continue;
        }
        if !line_has_bank || line_has_cccd {
            push_match(
                results,
                occupied,
                &ctx,
                PiiKind::VnCccd,
                (line_offset + inner.start())..(line_offset + inner.end()),
            );
        }
    }

    // 7. Vietnamese & International Phone Numbers
    for caps in vn_phone_re().captures_iter(line) {
        let Some(inner) = caps.get(1) else { continue };
        let raw = inner.as_str();
        let digits = digits_only(raw);
        if (is_tax_id_context(line, inner.start())
            || has_invoice_number_context(line, inner.start()))
            && !has_phone_context(line, inner.start())
        {
            continue;
        }
        // Basic length sanity after removing country code prefix.
        let normalized_len = if digits.starts_with("0084") {
            digits.len().saturating_sub(4)
        } else if digits.starts_with("84") {
            digits.len().saturating_sub(2)
        } else if digits.starts_with('0') {
            digits.len().saturating_sub(1)
        } else {
            digits.len()
        };
        if !(9..=10).contains(&normalized_len) {
            continue;
        }
        push_match(
            results,
            occupied,
            &ctx,
            PiiKind::Phone,
            (line_offset + inner.start())..(line_offset + inner.end()),
        );
    }

    for caps in intl_phone_re().captures_iter(line) {
        let Some(inner) = caps.get(1) else { continue };
        push_match(
            results,
            occupied,
            &ctx,
            PiiKind::Phone,
            (line_offset + inner.start())..(line_offset + inner.end()),
        );
    }

    // 8. Vietnamese CMND (9 digits with explicit CMND/ID context)
    if has_cmnd_context(line) {
        for caps in vn_cmnd_re().captures_iter(line) {
            let Some(inner) = caps.get(1) else { continue };
            if is_tax_id_context(line, inner.start()) {
                continue;
            }
            push_match(
                results,
                occupied,
                &ctx,
                PiiKind::VnCmnd,
                (line_offset + inner.start())..(line_offset + inner.end()),
            );
        }
    }
}
