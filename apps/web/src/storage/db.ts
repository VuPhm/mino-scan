import JSZip from 'jszip';
import type { DocCategory, ParsedInvoice, StoredDocument, StoredInvoice } from '../engine/types';
import { deleteBinaryBlob, getBinaryBlob } from './opfsStore';

const DB_NAME = 'minoscan_db';
const DB_VERSION = 1;
const DOCS_STORE = 'documents';
const INVOICES_STORE = 'invoices';

let dbPromise: Promise<IDBDatabase> | null = null;

function openDb(): Promise<IDBDatabase> {
  if (dbPromise) return dbPromise;
  dbPromise = new Promise((resolve, reject) => {
    const req = indexedDB.open(DB_NAME, DB_VERSION);
    req.onupgradeneeded = () => {
      const db = req.result;
      if (!db.objectStoreNames.contains(DOCS_STORE)) {
        const docStore = db.createObjectStore(DOCS_STORE, { keyPath: 'id' });
        docStore.createIndex('category', 'category', { unique: false });
        docStore.createIndex('updatedAt', 'updatedAt', { unique: false });
      }
      if (!db.objectStoreNames.contains(INVOICES_STORE)) {
        db.createObjectStore(INVOICES_STORE, { keyPath: 'docId' });
      }
    };
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => {
      dbPromise = null;
      reject(req.error);
    };
  });
  return dbPromise;
}

export async function upsertDocumentRecord(
  doc: StoredDocument,
  invoice?: ParsedInvoice | null,
): Promise<void> {
  const db = await openDb();
  await new Promise<void>((resolve, reject) => {
    const tx = db.transaction([DOCS_STORE, INVOICES_STORE], 'readwrite');
    tx.objectStore(DOCS_STORE).put(doc);
    if (invoice) {
      const invRecord: StoredInvoice = {
        docId: doc.id,
        filename: doc.filename,
        invoice,
        updatedAt: doc.updatedAt,
      };
      tx.objectStore(INVOICES_STORE).put(invRecord);
    }
    tx.oncomplete = () => resolve();
    tx.onerror = () => reject(tx.error);
  });
}

export async function upsertInvoiceRecord(
  docId: string,
  filename: string,
  invoice: ParsedInvoice,
): Promise<void> {
  const db = await openDb();
  const now = new Date().toISOString();
  await new Promise<void>((resolve, reject) => {
    const tx = db.transaction([DOCS_STORE, INVOICES_STORE], 'readwrite');
    const invRecord: StoredInvoice = {
      docId,
      filename,
      invoice,
      updatedAt: now,
    };
    tx.objectStore(INVOICES_STORE).put(invRecord);

    const docStore = tx.objectStore(DOCS_STORE);
    const getReq = docStore.get(docId);
    getReq.onsuccess = () => {
      const existing = getReq.result as StoredDocument | undefined;
      if (existing) {
        existing.hasInvoice = true;
        existing.invoiceTotal = invoice.total_amount ?? null;
        existing.invoiceCurrency = invoice.currency ?? null;
        existing.updatedAt = now;
        docStore.put(existing);
      }
    };

    tx.oncomplete = () => resolve();
    tx.onerror = () => reject(tx.error);
  });
}

export async function listDocuments(): Promise<StoredDocument[]> {
  const db = await openDb();
  return new Promise<StoredDocument[]>((resolve, reject) => {
    const tx = db.transaction(DOCS_STORE, 'readonly');
    const req = tx.objectStore(DOCS_STORE).getAll();
    req.onsuccess = () => {
      const rows = (req.result as StoredDocument[]) ?? [];
      rows.sort((a, b) => b.createdAt.localeCompare(a.createdAt));
      resolve(rows);
    };
    req.onerror = () => reject(req.error);
  });
}

export async function getDocument(docId: string): Promise<StoredDocument | null> {
  const db = await openDb();
  return new Promise<StoredDocument | null>((resolve, reject) => {
    const tx = db.transaction(DOCS_STORE, 'readonly');
    const req = tx.objectStore(DOCS_STORE).get(docId);
    req.onsuccess = () => resolve((req.result as StoredDocument) ?? null);
    req.onerror = () => reject(req.error);
  });
}

export async function getInvoice(docId: string): Promise<StoredInvoice | null> {
  const db = await openDb();
  return new Promise<StoredInvoice | null>((resolve, reject) => {
    const tx = db.transaction(INVOICES_STORE, 'readonly');
    const req = tx.objectStore(INVOICES_STORE).get(docId);
    req.onsuccess = () => resolve((req.result as StoredInvoice) ?? null);
    req.onerror = () => reject(req.error);
  });
}

export async function listInvoices(): Promise<StoredInvoice[]> {
  const db = await openDb();
  return new Promise<StoredInvoice[]>((resolve, reject) => {
    const tx = db.transaction(INVOICES_STORE, 'readonly');
    const req = tx.objectStore(INVOICES_STORE).getAll();
    req.onsuccess = () => {
      const rows = (req.result as StoredInvoice[]) ?? [];
      rows.sort((a, b) => b.updatedAt.localeCompare(a.updatedAt));
      resolve(rows);
    };
    req.onerror = () => reject(req.error);
  });
}

export async function deleteDocumentAndBlobs(docId: string): Promise<void> {
  const doc = await getDocument(docId);
  const db = await openDb();
  await new Promise<void>((resolve, reject) => {
    const tx = db.transaction([DOCS_STORE, INVOICES_STORE], 'readwrite');
    tx.objectStore(DOCS_STORE).delete(docId);
    tx.objectStore(INVOICES_STORE).delete(docId);
    tx.oncomplete = () => resolve();
    tx.onerror = () => reject(tx.error);
  });
  if (doc) {
    await deleteBinaryBlob(doc.pdfKey);
    if (doc.thumbnailKey) {
      await deleteBinaryBlob(doc.thumbnailKey);
    }
  }
}

/**
 * Instant client-side search across filename, OCR text, and invoice metadata using
 * pre-folded Vietnamese text generated by `core_intel::fold_lower` (via Wasm).
 */
export function filterDocuments(
  docs: StoredDocument[],
  foldedQuery: string,
  category: DocCategory | 'All',
): StoredDocument[] {
  const terms = foldedQuery
    .trim()
    .split(/\s+/)
    .filter(Boolean);

  return docs.filter((doc) => {
    if (category !== 'All' && doc.category !== category) {
      return false;
    }
    if (terms.length === 0) {
      return true;
    }
    return terms.every((t) => doc.searchFolded.includes(t));
  });
}

/**
 * Exports all stored PDFs and metadata JSON into a single ZIP backup archive.
 */
export async function exportBackupZip(): Promise<Blob> {
  const [docs, invoices] = await Promise.all([listDocuments(), listInvoices()]);
  const zip = new JSZip();
  zip.file(
    'metadata.json',
    JSON.stringify(
      {
        exportedAt: new Date().toISOString(),
        app: 'MinoScan PWA',
        version: '0.1.0',
        documents: docs,
        invoices,
      },
      null,
      2,
    ),
  );
  const pdfFolder = zip.folder('pdfs');
  for (const doc of docs) {
    const pdfBytes = await getBinaryBlob(doc.pdfKey);
    if (pdfBytes && pdfFolder) {
      const safeName = `${doc.id.slice(0, 8)}_${doc.filename}`;
      pdfFolder.file(safeName, pdfBytes);
    }
  }
  return zip.generateAsync({ type: 'blob' });
}
