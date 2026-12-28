use regex::Regex;
use std::sync::OnceLock;

use crate::types::DocCategory;
use crate::vn_text::{clean_line_noise, fold_lower, fold_vietnamese, slugify_filename_part};

fn vn_long_date_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)ngay\s+(\d{1,2})\s+thang\s+(\d{1,2})\s+nam\s+((?:19|20)\d{2})").unwrap()
    })
}

fn iso_date_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\b((?:19|20)\d{2})[-/.](\d{1,2})[-/.](\d{1,2})\b").unwrap())
}

fn dmy_date_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\b(\d{1,2})[/.-](\d{1,2})[/.-]((?:19|20)\d{2})\b").unwrap())
}

fn en_month_date_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)\b(jan(?:uary)?|feb(?:ruary)?|mar(?:ch)?|apr(?:il)?|may|jun(?:e)?|jul(?:y)?|aug(?:ust)?|sep(?:t(?:ember)?)?|oct(?:ober)?|nov(?:ember)?|dec(?:ember)?)\s+(\d{1,2})(?:st|nd|rd|th)?,?\s+((?:19|20)\d{2})\b",
        )
        .unwrap()
    })
}

fn en_dmy_month_date_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)\b(\d{1,2})(?:st|nd|rd|th)?\s+(jan(?:uary)?|feb(?:ruary)?|mar(?:ch)?|apr(?:il)?|may|jun(?:e)?|jul(?:y)?|aug(?:ust)?|sep(?:t(?:ember)?)?|oct(?:ober)?|nov(?:ember)?|dec(?:ember)?),?\s+((?:19|20)\d{2})\b",
        )
        .unwrap()
    })
}

fn month_name_to_num(name: &str) -> Option<u32> {
    let lower = name.to_ascii_lowercase();
    let prefix = if lower.len() >= 3 { &lower[..3] } else { &lower };
    match prefix {
        "jan" => Some(1),
        "feb" => Some(2),
        "mar" => Some(3),
        "apr" => Some(4),
        "may" => Some(5),
        "jun" => Some(6),
        "jul" => Some(7),
        "aug" => Some(8),
        "sep" => Some(9),
        "oct" => Some(10),
        "nov" => Some(11),
        "dec" => Some(12),
        _ => None,
    }
}

fn format_valid_date(year: u32, month: u32, day: u32) -> Option<String> {
    if !(1900..=2100).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let max_day = match month {
        2 => {
            if (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0) {
                29
            } else {
                28
            }
        }
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    if day > max_day {
        return None;
    }
    Some(format!("{year:04}-{month:02}-{day:02}"))
}

/// Extracts the primary document date normalized to `YYYY-MM-DD`.
/// Prefers Vietnamese long dates (`Ngày 15 tháng 12 năm 2026`), ISO dates, English month names,
/// and numeric dates (`DD/MM/YYYY` for Vietnamese context, `MM/DD/YYYY` when first > 12 is false and EN context).
pub fn extract_document_date(text: &str) -> Option<String> {
    let folded = fold_vietnamese(text);
    let folded_lower = folded.to_ascii_lowercase();
    let is_vn_doc = folded_lower.contains("hoa don")
        || folded_lower.contains("ngay")
        || folded_lower.contains("thang")
        || folded_lower.contains("viet nam")
        || folded_lower.contains("ma so thue")
        || folded_lower.contains("can cuoc");

    // Prioritize lines mentioning date keywords first.
    let date_keyword_lines: Vec<&str> = text
        .lines()
        .filter(|line| {
            let l = fold_lower(line);
            l.contains("ngay")
                || l.contains("invoice date")
                || l.contains("issue date")
                || l.contains("date:")
                || l.contains("date ")
                || l.contains("ngay cap")
        })
        .collect();

    for line in &date_keyword_lines {
        if let Some(date) = parse_date_from_slice(line, is_vn_doc) {
            return Some(date);
        }
    }

    parse_date_from_slice(text, is_vn_doc)
}

fn parse_date_from_slice(slice: &str, prefer_dmy: bool) -> Option<String> {
    let folded = fold_vietnamese(slice);

    if let Some(caps) = vn_long_date_re().captures(&folded) {
        let d: u32 = caps[1].parse().ok()?;
        let m: u32 = caps[2].parse().ok()?;
        let y: u32 = caps[3].parse().ok()?;
        if let Some(date) = format_valid_date(y, m, d) {
            return Some(date);
        }
    }

    if let Some(caps) = iso_date_re().captures(&folded) {
        let y: u32 = caps[1].parse().ok()?;
        let m: u32 = caps[2].parse().ok()?;
        let d: u32 = caps[3].parse().ok()?;
        if let Some(date) = format_valid_date(y, m, d) {
            return Some(date);
        }
    }

    if let Some(caps) = en_month_date_re().captures(&folded) {
        let m = month_name_to_num(&caps[1])?;
        let d: u32 = caps[2].parse().ok()?;
        let y: u32 = caps[3].parse().ok()?;
        if let Some(date) = format_valid_date(y, m, d) {
            return Some(date);
        }
    }

    if let Some(caps) = en_dmy_month_date_re().captures(&folded) {
        let d: u32 = caps[1].parse().ok()?;
        let m = month_name_to_num(&caps[2])?;
        let y: u32 = caps[3].parse().ok()?;
        if let Some(date) = format_valid_date(y, m, d) {
            return Some(date);
        }
    }

    if let Some(caps) = dmy_date_re().captures(&folded) {
        let first: u32 = caps[1].parse().ok()?;
        let second: u32 = caps[2].parse().ok()?;
        let y: u32 = caps[3].parse().ok()?;
        if prefer_dmy || first > 12 {
            if let Some(date) = format_valid_date(y, second, first) {
                return Some(date);
            }
        } else {
            if let Some(date) = format_valid_date(y, first, second) {
                return Some(date);
            }
            if let Some(date) = format_valid_date(y, second, first) {
                return Some(date);
            }
        }
    }

    None
}

/// Classifies OCR text into one of the standard MinoScan document categories.
pub fn classify_document(text: &str) -> DocCategory {
    let lower = fold_lower(text);

    // ID Cards (VN CCCD / CMND / Passport / Driver License)
    if lower.contains("can cuoc cong dan")
        || lower.contains("chung minh nhan dan")
        || lower.contains("cong hoa xa hoi chu nghia viet nam")
            && (lower.contains("can cuoc") || lower.contains("cmnd") || lower.contains("ho chieu"))
        || lower.contains("citizen identity card")
        || lower.contains("driver license")
        || lower.contains("passport") && lower.contains("nationality")
    {
        return DocCategory::IdCard;
    }

    // Invoices (VAT GTGT / Tax Invoice / Commercial Invoice)
    let has_invoice_word = lower.contains("hoa don gia tri gia tang")
        || lower.contains("hoa don gtgt")
        || lower.contains("hoa don dien tu")
        || lower.contains("hoa don ban hang")
        || lower.contains("vat invoice")
        || lower.contains("tax invoice")
        || lower.contains("commercial invoice")
        || lower.contains("invoice #")
        || lower.contains("invoice no")
        || lower.contains("invoice number")
        || lower.contains("inv-")
        || (lower.contains("invoice") && (lower.contains("total due") || lower.contains("bill to")));

    if has_invoice_word {
        return DocCategory::Invoice;
    }

    // Contracts / Agreements
    if lower.contains("hop dong")
        || lower.contains("thoa thuan")
        || lower.contains("bien ban")
        || lower.contains("agreement")
        || lower.contains("contract")
        || lower.contains("terms and conditions")
    {
        return DocCategory::Contract;
    }

    // Receipts (POS slips, payment receipts, grocery/cafe bills)
    if lower.contains("bien lai")
        || lower.contains("phieu thu")
        || lower.contains("phieu tinh tien")
        || lower.contains("hoa don tam tinh")
        || lower.contains("receipt")
        || lower.contains("thank you for shopping")
        || lower.contains("cashier")
        || (lower.contains("subtotal") && lower.contains("total"))
        || (lower.contains("tam tinh") && lower.contains("tong cong"))
    {
        return DocCategory::Receipt;
    }

    // Notes
    if lower.contains("ghi chu")
        || lower.contains("todo")
        || lower.contains("to-do")
        || lower.contains("meeting notes")
        || lower.contains("action items")
    {
        return DocCategory::Note;
    }

    DocCategory::Document
}

/// Extracts the most meaningful primary entity/title for generating clean filenames.
pub fn extract_primary_title(text: &str, category: DocCategory, vendor_hint: Option<&str>) -> String {
    if let Some(vendor) = vendor_hint {
        let trimmed = clean_line_noise(vendor);
        if !trimmed.is_empty() {
            return trimmed;
        }
    }

    let lines: Vec<String> = text
        .lines()
        .map(clean_line_noise)
        .filter(|l| !l.trim().is_empty())
        .collect();

    if category == DocCategory::IdCard {
        for (i, line) in lines.iter().enumerate() {
            let lower = fold_lower(line);
            if let Some(rest) = strip_after_colon_or_label(
                line,
                &lower,
                &["ho va ten / full name", "ho va ten", "full name", "ten"],
            ) {
                if !rest.is_empty() {
                    return rest;
                }
                if let Some(next_line) = lines.get(i + 1) {
                    if !fold_lower(next_line).contains("ngay sinh") {
                        return next_line.clone();
                    }
                }
            }
        }
        return "CCCD".to_string();
    }

    if matches!(category, DocCategory::Invoice | DocCategory::Receipt) {
        if let Some(entity) = extract_generic_vendor_line(&lines) {
            return entity;
        }
    }

    // Fallback: first non-boilerplate line
    for line in &lines {
        let lower = fold_lower(line);
        if lower.contains("cong hoa xa hoi")
            || lower.contains("doc lap - tu do")
            || lower.len() < 3
        {
            continue;
        }
        return line.clone();
    }

    category.as_label().to_string()
}

fn strip_after_colon_or_label(original: &str, folded_lower: &str, labels: &[&str]) -> Option<String> {
    for label in labels {
        if folded_lower.contains(label) {
            if let Some((_, rhs)) = original.split_once(':') {
                return Some(rhs.trim().to_string());
            }
            let folded_orig = fold_vietnamese(original);
            let folded_orig_lower = folded_orig.to_ascii_lowercase();
            if let Some(idx) = folded_orig_lower.find(label) {
                let char_end = folded_orig_lower[..idx + label.len()].chars().count();
                let tail: String = original.chars().skip(char_end).collect();
                let cleaned = tail
                    .trim_start_matches(|c: char| c == ':' || c == '/' || c.is_whitespace())
                    .trim();
                return Some(cleaned.to_string());
            }
            return Some(String::new());
        }
    }
    None
}

fn extract_generic_vendor_line(lines: &[String]) -> Option<String> {
    let skip_keywords = [
        "hoa don",
        "vat invoice",
        "tax invoice",
        "invoice",
        "mau so",
        "ky hieu",
        "so:",
        "ngay ",
        "date:",
        "ma so thue",
        "mst",
        "tax id",
        "ban the hien",
    ];

    for line in lines.iter().take(12) {
        let lower = fold_lower(line);
        if lower.contains("cong ty")
            || lower.contains("inc")
            || lower.contains("llc")
            || lower.contains("ltd")
            || lower.contains("corp")
            || lower.contains("company")
            || lower.contains("co.,")
        {
            // Strip leading label like "Đơn vị bán hàng:" if present
            if let Some((_, rhs)) = line.split_once(':') {
                let trimmed = rhs.trim();
                if !trimmed.is_empty() {
                    return Some(trimmed.to_string());
                }
            }
            return Some(line.clone());
        }
    }

    for line in lines.iter().take(8) {
        let lower = fold_lower(line);
        if lower.len() < 3 {
            continue;
        }
        if skip_keywords.iter().any(|kw| lower.starts_with(kw) || lower == *kw) {
            continue;
        }
        return Some(line.clone());
    }

    None
}

/// Generates a clean filename matching `YYYY-MM-DD_Loai_TenChinh.pdf`.
pub fn generate_clean_filename(
    text: &str,
    category: DocCategory,
    vendor_hint: Option<&str>,
    date_hint: Option<&str>,
    fallback_date: &str,
) -> String {
    let date = date_hint
        .filter(|d| d.len() == 10 && d.as_bytes()[4] == b'-' && d.as_bytes()[7] == b'-')
        .map(ToOwned::to_owned)
        .or_else(|| extract_document_date(text))
        .unwrap_or_else(|| fallback_date.to_string());

    let raw_title = extract_primary_title(text, category, vendor_hint);
    let slug = slugify_filename_part(&raw_title, 48);
    format!("{}_{}_{}.pdf", date, category.as_label(), slug)
}
