use std::path::Path;

use core_intel::{fold_vietnamese, Currency, DocCategory, ParsedInvoice};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Error type returned by `core-store` operations.
#[derive(Debug, Error)]
pub enum StoreError {
    #[error("SQLite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("Document not found: {0}")]
    NotFound(String),
}

/// Persisted document metadata and full OCR content.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DocumentRecord {
    pub id: String,
    pub title: String,
    pub category: DocCategory,
    pub file_path: String,
    pub page_count: u32,
    pub document_date: Option<String>,
    pub ocr_text: String,
    pub created_at: String,
    pub updated_at: String,
}

/// Persisted invoice row linked to a document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StoredInvoice {
    pub doc_id: String,
    pub invoice: ParsedInvoice,
}

/// Full-text search hit returned by SQLite FTS5.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SearchHit {
    pub doc_id: String,
    pub title: String,
    pub category: DocCategory,
    pub file_path: String,
    pub document_date: Option<String>,
    pub snippet: String,
    pub rank: f64,
}

/// Embedded local SQLite + FTS5 document repository.
pub struct MinoStore {
    conn: Connection,
}

impl MinoStore {
    /// Opens or creates a file-backed SQLite store (enables WAL mode & foreign keys).
    pub fn open<P: AsRef<Path>>(path: P) -> Result<Self, StoreError> {
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        let store = Self { conn };
        store.init_schema()?;
        Ok(store)
    }

    /// Creates an in-memory SQLite store (useful for unit tests and ephemeral workspaces).
    pub fn open_in_memory() -> Result<Self, StoreError> {
        let conn = Connection::open_in_memory()?;
        let store = Self { conn };
        store.init_schema()?;
        Ok(store)
    }

    fn init_schema(&self) -> Result<(), StoreError> {
        self.conn.pragma_update(None, "foreign_keys", "ON")?;
        self.conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS documents (
                id            TEXT PRIMARY KEY,
                title         TEXT NOT NULL,
                category      TEXT NOT NULL,
                file_path     TEXT NOT NULL,
                page_count    INTEGER NOT NULL DEFAULT 1,
                document_date TEXT,
                ocr_text      TEXT NOT NULL DEFAULT '',
                created_at    TEXT NOT NULL,
                updated_at    TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS invoices (
                doc_id         TEXT PRIMARY KEY REFERENCES documents(id) ON DELETE CASCADE,
                vendor_name    TEXT,
                tax_id         TEXT,
                invoice_number TEXT,
                issue_date     TEXT,
                subtotal       REAL,
                vat_rate       REAL,
                vat_amount     REAL,
                total_amount   REAL,
                currency       TEXT NOT NULL DEFAULT ''
            );

            CREATE VIRTUAL TABLE IF NOT EXISTS documents_fts USING fts5(
                doc_id UNINDEXED,
                title,
                ocr_text,
                ocr_text_folded,
                vendor_name,
                tokenize = 'unicode61 remove_diacritics 2'
            );
            ",
        )?;
        Ok(())
    }

    /// Inserts or replaces a document, its optional parsed invoice, and updates the FTS5 index
    /// atomically within a single SQLite transaction.
    pub fn upsert_document(
        &mut self,
        doc: &DocumentRecord,
        invoice: Option<&ParsedInvoice>,
    ) -> Result<(), StoreError> {
        let tx = self.conn.transaction()?;

        tx.execute(
            "INSERT INTO documents (
                id, title, category, file_path, page_count, document_date, ocr_text, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(id) DO UPDATE SET
                title = excluded.title,
                category = excluded.category,
                file_path = excluded.file_path,
                page_count = excluded.page_count,
                document_date = excluded.document_date,
                ocr_text = excluded.ocr_text,
                updated_at = excluded.updated_at",
            params![
                doc.id,
                doc.title,
                doc.category.as_label(),
                doc.file_path,
                doc.page_count,
                doc.document_date,
                doc.ocr_text,
                doc.created_at,
                doc.updated_at,
            ],
        )?;

        tx.execute("DELETE FROM invoices WHERE doc_id = ?1", params![doc.id])?;
        let vendor_name = invoice.and_then(|i| i.vendor_name.as_deref()).unwrap_or("");
        if let Some(inv) = invoice {
            tx.execute(
                "INSERT INTO invoices (
                    doc_id, vendor_name, tax_id, invoice_number, issue_date,
                    subtotal, vat_rate, vat_amount, total_amount, currency
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    doc.id,
                    inv.vendor_name,
                    inv.tax_id,
                    inv.invoice_number,
                    inv.issue_date,
                    inv.subtotal,
                    inv.vat_rate,
                    inv.vat_amount,
                    inv.total_amount,
                    inv.currency.as_code(),
                ],
            )?;
        }

        // Refresh FTS5 row cleanly (also guarantees redacted text is purged completely).
        tx.execute(
            "DELETE FROM documents_fts WHERE doc_id = ?1",
            params![doc.id],
        )?;
        let folded_text = fold_vietnamese(&format!("{} {} {}", doc.title, doc.ocr_text, vendor_name));
        tx.execute(
            "INSERT INTO documents_fts (doc_id, title, ocr_text, ocr_text_folded, vendor_name)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![doc.id, doc.title, doc.ocr_text, folded_text, vendor_name],
        )?;

        tx.commit()?;
        Ok(())
    }

    /// Updates a document's OCR text (and optionally file path) after True Redaction and purges
    /// removed sensitive tokens from the FTS5 search index immediately.
    pub fn update_document_after_redaction(
        &mut self,
        doc_id: &str,
        new_file_path: Option<&str>,
        redacted_ocr_text: &str,
        updated_at: &str,
    ) -> Result<(), StoreError> {
        let tx = self.conn.transaction()?;

        let existing: Option<(String, String)> = tx
            .query_row(
                "SELECT title, file_path FROM documents WHERE id = ?1",
                params![doc_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;

        let Some((title, current_path)) = existing else {
            return Err(StoreError::NotFound(doc_id.to_string()));
        };
        let path_to_store = new_file_path.unwrap_or(&current_path);

        tx.execute(
            "UPDATE documents
             SET file_path = ?1, ocr_text = ?2, updated_at = ?3
             WHERE id = ?4",
            params![path_to_store, redacted_ocr_text, updated_at, doc_id],
        )?;

        let vendor_name: String = tx
            .query_row(
                "SELECT COALESCE(vendor_name, '') FROM invoices WHERE doc_id = ?1",
                params![doc_id],
                |row| row.get(0),
            )
            .optional()?
            .unwrap_or_default();

        tx.execute(
            "DELETE FROM documents_fts WHERE doc_id = ?1",
            params![doc_id],
        )?;
        let folded = fold_vietnamese(&format!("{title} {redacted_ocr_text} {vendor_name}"));
        tx.execute(
            "INSERT INTO documents_fts (doc_id, title, ocr_text, ocr_text_folded, vendor_name)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![doc_id, title, redacted_ocr_text, folded, vendor_name],
        )?;

        tx.commit()?;
        Ok(())
    }

    /// Fetches a single document by ID.
    pub fn get_document(&self, doc_id: &str) -> Result<Option<DocumentRecord>, StoreError> {
        let row = self
            .conn
            .query_row(
                "SELECT id, title, category, file_path, page_count, document_date, ocr_text, created_at, updated_at
                 FROM documents WHERE id = ?1",
                params![doc_id],
                |r| {
                    let cat_str: String = r.get(2)?;
                    Ok(DocumentRecord {
                        id: r.get(0)?,
                        title: r.get(1)?,
                        category: DocCategory::parse_label(&cat_str),
                        file_path: r.get(3)?,
                        page_count: r.get(4)?,
                        document_date: r.get(5)?,
                        ocr_text: r.get(6)?,
                        created_at: r.get(7)?,
                        updated_at: r.get(8)?,
                    })
                },
            )
            .optional()?;
        Ok(row)
    }

    /// Lists documents ordered by most recently updated, optionally filtered by category.
    pub fn list_documents(
        &self,
        category_filter: Option<DocCategory>,
        limit: usize,
    ) -> Result<Vec<DocumentRecord>, StoreError> {
        let lim = limit.max(1) as i64;
        let map_row = |r: &rusqlite::Row<'_>| -> rusqlite::Result<DocumentRecord> {
            let cat_str: String = r.get(2)?;
            Ok(DocumentRecord {
                id: r.get(0)?,
                title: r.get(1)?,
                category: DocCategory::parse_label(&cat_str),
                file_path: r.get(3)?,
                page_count: r.get(4)?,
                document_date: r.get(5)?,
                ocr_text: r.get(6)?,
                created_at: r.get(7)?,
                updated_at: r.get(8)?,
            })
        };

        let rows = if let Some(cat) = category_filter {
            let mut stmt = self.conn.prepare(
                "SELECT id, title, category, file_path, page_count, document_date, ocr_text, created_at, updated_at
                 FROM documents
                 WHERE category = ?1
                 ORDER BY updated_at DESC, id DESC
                 LIMIT ?2",
            )?;
            let collected = stmt
                .query_map(params![cat.as_label(), lim], map_row)?
                .collect::<Result<Vec<_>, _>>()?;
            collected
        } else {
            let mut stmt = self.conn.prepare(
                "SELECT id, title, category, file_path, page_count, document_date, ocr_text, created_at, updated_at
                 FROM documents
                 ORDER BY updated_at DESC, id DESC
                 LIMIT ?1",
            )?;
            let collected = stmt
                .query_map(params![lim], map_row)?
                .collect::<Result<Vec<_>, _>>()?;
            collected
        };

        Ok(rows)
    }

    /// Deletes a document, its linked invoice (via `ON DELETE CASCADE`), and its FTS5 index row.
    pub fn delete_document(&mut self, doc_id: &str) -> Result<bool, StoreError> {
        let tx = self.conn.transaction()?;
        tx.execute(
            "DELETE FROM documents_fts WHERE doc_id = ?1",
            params![doc_id],
        )?;
        let affected = tx.execute("DELETE FROM documents WHERE id = ?1", params![doc_id])?;
        tx.commit()?;
        Ok(affected > 0)
    }

    /// Lists all stored invoices ordered newest first.
    pub fn list_invoices(&self, currency_filter: Option<Currency>) -> Result<Vec<StoredInvoice>, StoreError> {
        let (sql, filter_code): (&str, Option<&str>) = match currency_filter {
            Some(cur) if cur != Currency::Unknown => (
                "SELECT doc_id, vendor_name, tax_id, invoice_number, issue_date,
                        subtotal, vat_rate, vat_amount, total_amount, currency
                 FROM invoices
                 WHERE currency = ?1
                 ORDER BY COALESCE(issue_date, '') DESC, doc_id ASC",
                Some(cur.as_code()),
            ),
            _ => (
                "SELECT doc_id, vendor_name, tax_id, invoice_number, issue_date,
                        subtotal, vat_rate, vat_amount, total_amount, currency
                 FROM invoices
                 ORDER BY COALESCE(issue_date, '') DESC, doc_id ASC",
                None,
            ),
        };

        let mut stmt = self.conn.prepare(sql)?;
        let map_row = |r: &rusqlite::Row<'_>| -> rusqlite::Result<StoredInvoice> {
            let cur_str: String = r.get(9)?;
            Ok(StoredInvoice {
                doc_id: r.get(0)?,
                invoice: ParsedInvoice {
                    vendor_name: r.get(1)?,
                    tax_id: r.get(2)?,
                    invoice_number: r.get(3)?,
                    issue_date: r.get(4)?,
                    subtotal: r.get(5)?,
                    vat_rate: r.get(6)?,
                    vat_amount: r.get(7)?,
                    total_amount: r.get(8)?,
                    currency: Currency::parse_code(&cur_str),
                },
            })
        };

        let rows = if let Some(code) = filter_code {
            stmt.query_map(params![code], map_row)?
                .collect::<Result<Vec<_>, _>>()?
        } else {
            stmt.query_map([], map_row)?
                .collect::<Result<Vec<_>, _>>()?
        };

        Ok(rows)
    }

    /// Searches documents via SQLite FTS5 supporting both accented and unaccented Vietnamese
    /// (`"hoa don dien luc"` matches `"Hóa đơn điện lực"` and `"1.250.000"`).
    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<SearchHit>, StoreError> {
        let Some(fts_query) = build_fts_query(query) else {
            return Ok(Vec::new());
        };
        let lim = limit.max(1) as i64;

        let mut stmt = self.conn.prepare(
            "SELECT d.id, d.title, d.category, d.file_path, d.document_date,
                    snippet(documents_fts, 2, '[', ']', '...', 12) AS snip,
                    bm25(documents_fts) AS rank
             FROM documents_fts
             JOIN documents d ON d.id = documents_fts.doc_id
             WHERE documents_fts MATCH ?1
             ORDER BY rank ASC
             LIMIT ?2",
        )?;

        let hits = stmt
            .query_map(params![fts_query, lim], |r| {
                let cat_str: String = r.get(2)?;
                Ok(SearchHit {
                    doc_id: r.get(0)?,
                    title: r.get(1)?,
                    category: DocCategory::parse_label(&cat_str),
                    file_path: r.get(3)?,
                    document_date: r.get(4)?,
                    snippet: r.get(5)?,
                    rank: r.get(6)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        Ok(hits)
    }
}

/// Converts arbitrary user query text into a safe FTS5 query matching both original tokens
/// and Vietnamese-folded tokens (`đ -> d`, stripped diacritics) with prefix support.
fn build_fts_query(raw: &str) -> Option<String> {
    let exact_tokens: Vec<String> = raw
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .map(|t| format!("\"{t}\"*"))
        .collect();

    if exact_tokens.is_empty() {
        return None;
    }

    let folded_raw = fold_vietnamese(raw);
    let folded_tokens: Vec<String> = folded_raw
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .map(|t| format!("\"{t}\"*"))
        .collect();

    let exact_clause = exact_tokens.join(" AND ");
    let folded_clause = folded_tokens.join(" AND ");
    if exact_clause == folded_clause {
        Some(exact_clause)
    } else {
        Some(format!("({exact_clause}) OR ({folded_clause})"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_intel::parse_invoice;

    #[test]
    fn fts5_searches_vn_accented_unaccented_amounts_and_english() {
        let mut store = MinoStore::open_in_memory().expect("open in-memory store");

        let vn_text = "\
HÓA ĐƠN GIÁ TRỊ GIA TĂNG
Đơn vị bán hàng: Tổng công ty Điện lực & Viễn thông FPT
Mã số thuế: 0101778163
Ngày 15 tháng 12 năm 2026
Cộng tiền hàng: 1.136.364 đ
Tiền thuế GTGT (10%): 113.636 đ
Tổng cộng tiền thanh toán: 1.250.000đ";
        let vn_inv = parse_invoice(vn_text);
        store
            .upsert_document(
                &DocumentRecord {
                    id: "doc-vn-1".into(),
                    title: "2026-12-15_Invoice_FPT.pdf".into(),
                    category: DocCategory::Invoice,
                    file_path: "/local/docs/2026-12-15_Invoice_FPT.pdf".into(),
                    page_count: 1,
                    document_date: Some("2026-12-15".into()),
                    ocr_text: vn_text.into(),
                    created_at: "2026-12-15T09:00:00Z".into(),
                    updated_at: "2026-12-15T09:00:00Z".into(),
                },
                Some(&vn_inv),
            )
            .expect("upsert vn invoice");

        let cccd_text = "\
CĂN CƯỚC CÔNG DÂN
Số: 079095012345
Họ và tên: Nguyễn Văn An";
        store
            .upsert_document(
                &DocumentRecord {
                    id: "doc-cccd-1".into(),
                    title: "2024-08-20_ID_Card_Nguyen_Van_An.pdf".into(),
                    category: DocCategory::IdCard,
                    file_path: "/local/docs/cccd.pdf".into(),
                    page_count: 1,
                    document_date: Some("2024-08-20".into()),
                    ocr_text: cccd_text.into(),
                    created_at: "2026-12-20T10:00:00Z".into(),
                    updated_at: "2026-12-20T10:00:00Z".into(),
                },
                None,
            )
            .expect("upsert cccd");

        let en_text = "\
Acme Cloud Services Inc.
Invoice #: INV-2026-1042
Invoice Date: December 18, 2026
Subtotal: $1,150.00
Tax (8.5%): $97.75
Total Due: $1,247.75";
        let en_inv = parse_invoice(en_text);
        store
            .upsert_document(
                &DocumentRecord {
                    id: "doc-en-1".into(),
                    title: "2026-12-18_Invoice_Acme_Cloud.pdf".into(),
                    category: DocCategory::Invoice,
                    file_path: "/local/docs/acme.pdf".into(),
                    page_count: 1,
                    document_date: Some("2026-12-18".into()),
                    ocr_text: en_text.into(),
                    created_at: "2026-12-18T12:00:00Z".into(),
                    updated_at: "2026-12-18T12:00:00Z".into(),
                },
                Some(&en_inv),
            )
            .expect("upsert en invoice");

        // Unaccented Vietnamese query matching `đ` and diacritics
        let hits = store.search("hoa don dien luc", 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].doc_id, "doc-vn-1");

        // Accented Vietnamese query
        let hits = store.search("viễn thông", 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].doc_id, "doc-vn-1");

        // Amount query
        let hits = store.search("1.250.000", 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].doc_id, "doc-vn-1");

        // English query
        let hits = store.search("Acme Cloud", 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].doc_id, "doc-en-1");

        // List all documents and filter by category
        let all_docs = store.list_documents(None, 50).unwrap();
        assert_eq!(all_docs.len(), 3);
        let invoice_docs = store.list_documents(Some(DocCategory::Invoice), 50).unwrap();
        assert_eq!(invoice_docs.len(), 2);
        let id_docs = store.list_documents(Some(DocCategory::IdCard), 50).unwrap();
        assert_eq!(id_docs.len(), 1);
        assert_eq!(id_docs[0].id, "doc-cccd-1");

        // Currency filter on invoices
        let vnd_invoices = store.list_invoices(Some(Currency::Vnd)).unwrap();
        assert_eq!(vnd_invoices.len(), 1);
        assert_eq!(vnd_invoices[0].invoice.total_amount, Some(1_250_000.0));

        let usd_invoices = store.list_invoices(Some(Currency::Usd)).unwrap();
        assert_eq!(usd_invoices.len(), 1);
        assert_eq!(usd_invoices[0].invoice.total_amount, Some(1_247.75));

        // Redaction purges CCCD from FTS5 index completely
        assert_eq!(store.search("079095012345", 10).unwrap().len(), 1);
        store
            .update_document_after_redaction(
                "doc-cccd-1",
                Some("/local/docs/cccd_redacted.pdf"),
                "CĂN CƯỚC CÔNG DÂN\nHọ và tên: Nguyễn Văn An",
                "2026-12-28T01:45:00Z",
            )
            .unwrap();
        assert_eq!(store.search("079095012345", 10).unwrap().len(), 0);
        assert_eq!(store.search("nguyen van an", 10).unwrap().len(), 1);
        assert_eq!(
            store.get_document("doc-cccd-1").unwrap().unwrap().file_path,
            "/local/docs/cccd_redacted.pdf"
        );

        // Cascade delete removes invoice & FTS5 entry
        assert!(store.delete_document("doc-en-1").unwrap());
        assert_eq!(store.search("Acme", 10).unwrap().len(), 0);
        assert_eq!(store.list_invoices(Some(Currency::Usd)).unwrap().len(), 0);
    }
}
