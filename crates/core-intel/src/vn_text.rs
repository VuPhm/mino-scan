/// Maps a single Vietnamese precomposed character (NFC) to its ASCII base letter.
fn map_vn_char(c: char) -> Option<char> {
    match c {
        'à' | 'á' | 'ả' | 'ã' | 'ạ' | 'ă' | 'ằ' | 'ắ' | 'ẳ' | 'ẵ' | 'ặ' | 'â' | 'ầ' | 'ấ' | 'ẩ'
        | 'ẫ' | 'ậ' => Some('a'),
        'À' | 'Á' | 'Ả' | 'Ã' | 'Ạ' | 'Ă' | 'Ằ' | 'Ắ' | 'Ẳ' | 'Ẵ' | 'Ặ' | 'Â' | 'Ầ' | 'Ấ' | 'Ẩ'
        | 'Ẫ' | 'Ậ' => Some('A'),
        'è' | 'é' | 'ẻ' | 'ẽ' | 'ẹ' | 'ê' | 'ề' | 'ế' | 'ể' | 'ễ' | 'ệ' => Some('e'),
        'È' | 'É' | 'Ẻ' | 'Ẽ' | 'Ẹ' | 'Ê' | 'Ề' | 'Ế' | 'Ể' | 'Ễ' | 'Ệ' => Some('E'),
        'ì' | 'í' | 'ỉ' | 'ĩ' | 'ị' => Some('i'),
        'Ì' | 'Í' | 'Ỉ' | 'Ĩ' | 'Ị' => Some('I'),
        'ò' | 'ó' | 'ỏ' | 'õ' | 'ọ' | 'ô' | 'ồ' | 'ố' | 'ổ' | 'ỗ' | 'ộ' | 'ơ' | 'ờ' | 'ớ' | 'ở'
        | 'ỡ' | 'ợ' => Some('o'),
        'Ò' | 'Ó' | 'Ỏ' | 'Õ' | 'Ọ' | 'Ô' | 'Ồ' | 'Ố' | 'Ổ' | 'Ỗ' | 'Ộ' | 'Ơ' | 'Ờ' | 'Ớ' | 'Ở'
        | 'Ỡ' | 'Ợ' => Some('O'),
        'ù' | 'ú' | 'ủ' | 'ũ' | 'ụ' | 'ư' | 'ừ' | 'ứ' | 'ử' | 'ữ' | 'ự' => Some('u'),
        'Ù' | 'Ú' | 'Ủ' | 'Ũ' | 'Ụ' | 'Ư' | 'Ừ' | 'Ứ' | 'Ử' | 'Ữ' | 'Ự' => Some('U'),
        'ỳ' | 'ý' | 'ỷ' | 'ỹ' | 'ỵ' => Some('y'),
        'Ỳ' | 'Ý' | 'Ỷ' | 'Ỹ' | 'Ỵ' => Some('Y'),
        'đ' => Some('d'),
        'Đ' => Some('D'),
        _ => None,
    }
}

/// Returns true if `c` is a combining diacritical mark (covers NFD Vietnamese output from VisionKit/Apple Vision).
fn is_combining_mark(c: char) -> bool {
    matches!(c as u32, 0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0xFE20..=0xFE2F)
}

/// Removes Vietnamese diacritics and maps `đ/Đ` -> `d/D`, handling both NFC and NFD strings.
pub fn fold_vietnamese(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for c in input.chars() {
        if is_combining_mark(c) {
            continue;
        }
        if let Some(mapped) = map_vn_char(c) {
            out.push(mapped);
        } else {
            out.push(c);
        }
    }
    out
}

/// Folds Vietnamese diacritics and lowercases for case- and accent-insensitive matching.
pub fn fold_lower(input: &str) -> String {
    fold_vietnamese(input).to_ascii_lowercase()
}

/// Converts a phrase into a clean ASCII filename slug using underscores, truncated cleanly on word boundaries.
pub fn slugify_filename_part(input: &str, max_len: usize) -> String {
    let folded = fold_vietnamese(input);
    let mut tokens: Vec<String> = Vec::new();
    let mut current = String::new();

    for c in folded.chars() {
        if c.is_ascii_alphanumeric() {
            current.push(c);
        } else if !current.is_empty() {
            tokens.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }

    if tokens.is_empty() {
        return "Untitled".to_string();
    }

    let all_alpha_upper = folded
        .chars()
        .filter(|c| c.is_ascii_alphabetic())
        .all(|c| c.is_ascii_uppercase());

    let mut result = String::new();
    for tok in tokens {
        let formatted = format_slug_token(&tok, all_alpha_upper);
        let needed = if result.is_empty() {
            formatted.len()
        } else {
            result.len() + 1 + formatted.len()
        };
        if needed > max_len && !result.is_empty() {
            break;
        }
        if !result.is_empty() {
            result.push('_');
        }
        result.push_str(&formatted);
    }

    if result.len() > max_len {
        result.truncate(max_len);
        while result.ends_with('_') {
            result.pop();
        }
    }

    if result.is_empty() {
        "Untitled".to_string()
    } else {
        result
    }
}

/// Keeps genuine acronyms (e.g. `FPT`, `VNPT`, `VAT`, `LLC`, `CCCD`) uppercase and title-cases normal words.
fn format_slug_token(tok: &str, input_is_all_upper: bool) -> String {
    if tok.chars().all(|c| c.is_ascii_digit()) {
        return tok.to_string();
    }
    let is_all_upper = tok
        .chars()
        .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit());
    if is_all_upper && tok.chars().any(|c| c.is_ascii_uppercase()) {
        if !input_is_all_upper && tok.len() <= 5 {
            return tok.to_string();
        }
        let has_vowel = tok
            .chars()
            .any(|c| matches!(c, 'A' | 'E' | 'I' | 'O' | 'U' | 'Y'));
        let known_acronym = matches!(
            tok,
            "FPT" | "VNPT" | "EVN" | "ACB" | "BIDV" | "VCB" | "TCB" | "VIB" | "SHB"
                | "TPB" | "VPB" | "MSB" | "OCB" | "MBB" | "VAT" | "GTGT" | "CCCD"
                | "CMND" | "TNHH" | "LLC" | "INC" | "CORP" | "LTD" | "USA" | "USD"
                | "VND" | "EUR" | "HCM" | "AWS" | "GCP" | "API" | "AI" | "IT"
        );
        if known_acronym || (!has_vowel && tok.len() <= 5) {
            return tok.to_string();
        }
    }
    let mut chars = tok.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let mut out = String::with_capacity(tok.len());
    out.push(first.to_ascii_uppercase());
    for c in chars {
        out.push(c.to_ascii_lowercase());
    }
    out
}

/// Cleans OCR stamp noise like `[DA THU TIEN]` or `(Seller)` and collapses extra whitespace.
pub fn clean_line_noise(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut bracket_depth: usize = 0;

    for c in line.chars() {
        match c {
            '[' => bracket_depth += 1,
            ']' => bracket_depth = bracket_depth.saturating_sub(1),
            _ if bracket_depth == 0 => out.push(c),
            _ => {}
        }
    }

    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_nfc_and_nfd_vietnamese() {
        assert_eq!(fold_vietnamese("Hóa đơn điện lực Đăk Lăk"), "Hoa don dien luc Dak Lak");
        let nfd = "Ho\u{0301}a \u{0111}o\u{031B}n die\u{0323}\u{0302}n";
        assert_eq!(fold_lower(nfd), "hoa don dien");
    }

    #[test]
    fn slugifies_and_preserves_acronyms() {
        assert_eq!(
            slugify_filename_part("CÔNG TY CỔ PHẦN VIỄN THÔNG FPT", 48),
            "Cong_Ty_Co_Phan_Vien_Thong_FPT"
        );
        assert_eq!(
            slugify_filename_part("Acme Cloud Services Inc.", 48),
            "Acme_Cloud_Services_Inc"
        );
    }
}
