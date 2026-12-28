use rust_xlsxwriter::{Format, Workbook};

use crate::types::{Currency, IntelError, ParsedInvoice};

const HEADERS: &[&str] = &[
    "Date",
    "Vendor",
    "Tax ID",
    "Invoice No",
    "Subtotal",
    "VAT Rate (%)",
    "VAT Amount",
    "Total Amount",
    "Currency",
];

fn escape_csv_field(field: &str) -> String {
    if field.contains(',') || field.contains('"') || field.contains('\n') || field.contains('\r') {
        format!("\"{}\"", field.replace('"', "\"\""))
    } else {
        field.to_string()
    }
}

fn format_csv_amount(value: Option<f64>, currency: Currency) -> String {
    match value {
        Some(v) if currency == Currency::Vnd || currency == Currency::Jpy => format!("{v:.0}"),
        Some(v) => format!("{v:.2}"),
        None => String::new(),
    }
}

/// Exports invoices as UTF-8 CSV prefixed with BOM (`\xEF\xBB\xBF`) so Excel opens
/// Vietnamese diacritics cleanly without mojibake.
pub fn export_invoices_csv(invoices: &[ParsedInvoice]) -> Result<Vec<u8>, IntelError> {
    let mut out = Vec::with_capacity(256 + invoices.len() * 128);
    // UTF-8 BOM for Microsoft Excel compatibility with Vietnamese characters.
    out.extend_from_slice(&[0xEF, 0xBB, 0xBF]);

    out.extend_from_slice(HEADERS.join(",").as_bytes());
    out.push(b'\n');

    for inv in invoices {
        let row = [
            escape_csv_field(inv.issue_date.as_deref().unwrap_or("")),
            escape_csv_field(inv.vendor_name.as_deref().unwrap_or("")),
            escape_csv_field(inv.tax_id.as_deref().unwrap_or("")),
            escape_csv_field(inv.invoice_number.as_deref().unwrap_or("")),
            format_csv_amount(inv.subtotal, inv.currency),
            inv.vat_rate.map(|r| format!("{r:.1}")).unwrap_or_default(),
            format_csv_amount(inv.vat_amount, inv.currency),
            format_csv_amount(inv.total_amount, inv.currency),
            inv.currency.as_code().to_string(),
        ];
        out.extend_from_slice(row.join(",").as_bytes());
        out.push(b'\n');
    }

    Ok(out)
}

/// Exports invoices as an OpenXML `.xlsx` workbook buffer ready to save or share.
pub fn export_invoices_xlsx(invoices: &[ParsedInvoice]) -> Result<Vec<u8>, IntelError> {
    let mut workbook = Workbook::new();
    let worksheet = workbook.add_worksheet();
    worksheet.set_name("Invoices")?;

    let header_fmt = Format::new().set_bold();
    let vnd_fmt = Format::new().set_num_format("#,##0");
    let dec_fmt = Format::new().set_num_format("#,##0.00");
    let pct_fmt = Format::new().set_num_format("0.0");

    for (col, title) in HEADERS.iter().enumerate() {
        worksheet.write_string_with_format(0, col as u16, *title, &header_fmt)?;
    }

    for (idx, inv) in invoices.iter().enumerate() {
        let row = (idx + 1) as u32;
        let num_fmt = if inv.currency == Currency::Vnd || inv.currency == Currency::Jpy {
            &vnd_fmt
        } else {
            &dec_fmt
        };

        worksheet.write_string(row, 0, inv.issue_date.as_deref().unwrap_or(""))?;
        worksheet.write_string(row, 1, inv.vendor_name.as_deref().unwrap_or(""))?;
        worksheet.write_string(row, 2, inv.tax_id.as_deref().unwrap_or(""))?;
        worksheet.write_string(row, 3, inv.invoice_number.as_deref().unwrap_or(""))?;

        if let Some(sub) = inv.subtotal {
            worksheet.write_number_with_format(row, 4, sub, num_fmt)?;
        }
        if let Some(rate) = inv.vat_rate {
            worksheet.write_number_with_format(row, 5, rate, &pct_fmt)?;
        }
        if let Some(vat) = inv.vat_amount {
            worksheet.write_number_with_format(row, 6, vat, num_fmt)?;
        }
        if let Some(tot) = inv.total_amount {
            worksheet.write_number_with_format(row, 7, tot, num_fmt)?;
        }
        worksheet.write_string(row, 8, inv.currency.as_code())?;
    }

    worksheet.set_column_width(0, 14)?;
    worksheet.set_column_width(1, 36)?;
    worksheet.set_column_width(2, 16)?;
    worksheet.set_column_width(3, 18)?;
    worksheet.set_column_width(4, 15)?;
    worksheet.set_column_width(5, 13)?;
    worksheet.set_column_width(6, 15)?;
    worksheet.set_column_width(7, 16)?;
    worksheet.set_column_width(8, 10)?;

    Ok(workbook.save_to_buffer()?)
}
