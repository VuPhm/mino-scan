import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  Archive,
  Camera,
  Download,
  FileSpreadsheet,
  FileText,
  Globe,
  Loader2,
  ScanLine,
  Search,
  Settings,
  ShieldAlert,
  ShieldCheck,
  Smartphone,
  Trash2,
  Upload,
  X,
} from 'lucide-react';
import type {
  AppLang,
  DocCategory,
  ScanPageInputConfig,
  ScanProgress,
  StoredDocument,
  StoredInvoice,
} from './engine/types';
import { scanWorkerClient } from './engine/workerClient';
import { getBinaryBlob, putBinaryBlob } from './storage/opfsStore';
import {
  deleteDocumentAndBlobs,
  exportBackupZip,
  filterDocuments,
  listDocuments,
  listInvoices,
  upsertDocumentRecord,
} from './storage/db';
import { CATEGORY_LABELS, TEXT } from './i18n';
import {
  downloadBlob,
  downloadBytes,
  formatBytes,
  formatMoney,
  generateId,
  isIosSafariNotStandalone,
} from './utils';
import { DocumentDetail } from './components/DocumentDetail';
import { SettingsModal } from './components/SettingsModal';
import { ScanCropperModal } from './components/ScanCropperModal';

const CATEGORY_FILTERS: Array<DocCategory | 'All'> = [
  'All',
  'Invoice',
  'Receipt',
  'IdCard',
  'Contract',
  'Note',
  'Document',
];

function DocumentThumbnail({ thumbnailKey }: { thumbnailKey: string | null }) {
  const [url, setUrl] = useState<string | null>(null);
  useEffect(() => {
    let active = true;
    let objUrl: string | null = null;
    if (!thumbnailKey) return;
    getBinaryBlob(thumbnailKey).then((bytes) => {
      if (!active || !bytes) return;
      objUrl = URL.createObjectURL(new Blob([new Uint8Array(bytes)], { type: 'image/jpeg' }));
      setUrl(objUrl);
    });
    return () => {
      active = false;
      if (objUrl) URL.revokeObjectURL(objUrl);
    };
  }, [thumbnailKey]);

  if (!url) {
    return (
      <div className="flex h-20 w-16 shrink-0 items-center justify-center rounded-lg bg-slate-100 text-slate-300">
        <FileText className="h-6 w-6" />
      </div>
    );
  }
  return (
    <img
      src={url}
      alt=""
      className="h-20 w-16 shrink-0 rounded-lg object-cover ring-1 ring-slate-200"
    />
  );
}

export function App() {
  const [lang, setLang] = useState<AppLang>('vi');
  const t = TEXT[lang];

  const [docs, setDocs] = useState<StoredDocument[]>([]);
  const [invoices, setInvoices] = useState<StoredInvoice[]>([]);
  const [selectedDocId, setSelectedDocId] = useState<string | null>(null);
  const [categoryFilter, setCategoryFilter] = useState<DocCategory | 'All'>('All');
  const [searchQuery, setSearchQuery] = useState('');
  const [foldedQuery, setFoldedQuery] = useState('');

  const [scanProgress, setScanProgress] = useState<ScanProgress | null>(null);
  const [scanError, setScanError] = useState<string | null>(null);
  const [pendingCropFiles, setPendingCropFiles] = useState<File[] | null>(null);
  const [isDragging, setIsDragging] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [showIosBanner, setShowIosBanner] = useState(() => isIosSafariNotStandalone());
  const [backingUp, setBackingUp] = useState(false);

  const cameraInputRef = useRef<HTMLInputElement | null>(null);
  const fileInputRef = useRef<HTMLInputElement | null>(null);

  const refreshStore = useCallback(async () => {
    const [d, i] = await Promise.all([listDocuments(), listInvoices()]);
    setDocs(d);
    setInvoices(i);
  }, []);

  useEffect(() => {
    refreshStore();
  }, [refreshStore]);

  // Fold Vietnamese search query through Rust Wasm so accented & unaccented queries match identically
  useEffect(() => {
    let active = true;
    const trimmed = searchQuery.trim();
    if (!trimmed) {
      setFoldedQuery('');
      return;
    }
    scanWorkerClient
      .foldSearchText(trimmed)
      .then((res) => {
        if (active) setFoldedQuery(res);
      })
      .catch(() => {
        if (active) {
          setFoldedQuery(
            trimmed
              .normalize('NFD')
              .replace(/[\u0300-\u036f]/g, '')
              .replace(/đ/g, 'd')
              .replace(/Đ/g, 'D')
              .toLowerCase(),
          );
        }
      });
    return () => {
      active = false;
    };
  }, [searchQuery]);

  const visibleDocs = useMemo(
    () => filterDocuments(docs, foldedQuery, categoryFilter),
    [docs, foldedQuery, categoryFilter],
  );

  const selectedDoc = useMemo(
    () => docs.find((d) => d.id === selectedDocId) ?? null,
    [docs, selectedDocId],
  );

  const formatProgressLabel = (p: ScanProgress): string => {
    if (p.stage === 'ram-guard') return t.stageRamGuard;
    if (p.stage === 'warping') return t.stageWarping;
    if (p.stage === 'ocr-loading') {
      if (p.message.startsWith('first-load:')) return t.firstOcrLoad;
      return t.stageRecognizing;
    }
    if (p.stage === 'ocr-recognizing') return t.stageRecognizing;
    if (p.stage === 'analyzing') return t.stageAnalyzing;
    if (p.stage === 'building-pdf') return t.stageBuildingPdf;
    if (p.stage === 'saving') return t.stageSaving;
    return t.processing;
  };

  const handleIngestFiles = useCallback((fileList: FileList | File[]) => {
    const files = Array.from(fileList).filter(
      (f) => f.type.startsWith('image/') || /\.(png|jpe?g|webp|bmp)$/i.test(f.name),
    );
    if (files.length === 0) return;
    setScanError(null);
    setPendingCropFiles(files);
  }, []);

  const handleConfirmCropPages = useCallback(
    async (pages: ScanPageInputConfig[]) => {
      setPendingCropFiles(null);
      if (pages.length === 0) return;
      setScanError(null);
      try {
        const result = await scanWorkerClient.scanPages(pages, (prog) => setScanProgress(prog));
        setScanProgress({
          stage: 'saving',
          percent: 98,
          message: 'Saving locally...',
          fileIndex: pages.length,
          fileCount: pages.length,
        });

        const id = generateId();
        const pdfKey = `${id}.pdf`;
        const thumbnailKey = `${id}_thumb.jpg`;
        await Promise.all([
          putBinaryBlob(pdfKey, result.pdfBytes),
          putBinaryBlob(thumbnailKey, result.thumbnailBytes),
        ]);

        const now = new Date().toISOString();
        const record: StoredDocument = {
          id,
          filename: result.analysis.suggested_filename,
          category: result.analysis.category,
          documentDate: result.analysis.document_date ?? null,
          pageCount: result.pageCount,
          fileSizeBytes: result.pdfBytes.byteLength,
          ocrText: result.ocrText,
          searchFolded: result.searchFolded,
          piiMatches: result.analysis.pii_matches,
          redactedCount: 0,
          hasInvoice: Boolean(result.analysis.invoice),
          invoiceTotal: result.analysis.invoice?.total_amount ?? null,
          invoiceCurrency: result.analysis.invoice?.currency ?? null,
          pdfKey,
          thumbnailKey,
          createdAt: now,
          updatedAt: now,
        };

        await upsertDocumentRecord(record, result.analysis.invoice ?? null);
        await refreshStore();
        setSelectedDocId(id);
      } catch (err) {
        setScanError(err instanceof Error ? err.message : String(err));
      } finally {
        setScanProgress(null);
      }
    },
    [refreshStore],
  );

  const handleDrop = (e: React.DragEvent) => {
    e.preventDefault();
    setIsDragging(false);
    if (e.dataTransfer.files?.length) {
      handleIngestFiles(e.dataTransfer.files);
    }
  };

  const handleBatchExportXlsx = async () => {
    if (invoices.length === 0) return;
    const bytes = await scanWorkerClient.exportXlsx(invoices.map((i) => i.invoice));
    const dateTag = new Date().toISOString().slice(0, 10);
    downloadBytes(
      bytes,
      `MinoScan_Invoices_${dateTag}.xlsx`,
      'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet',
    );
  };

  const handleBatchExportCsv = async () => {
    if (invoices.length === 0) return;
    const bytes = await scanWorkerClient.exportCsv(invoices.map((i) => i.invoice));
    const dateTag = new Date().toISOString().slice(0, 10);
    downloadBytes(bytes, `MinoScan_Invoices_${dateTag}.csv`, 'text/csv;charset=utf-8');
  };

  const handleBackupZip = async () => {
    setBackingUp(true);
    try {
      const zipBlob = await exportBackupZip();
      const dateTag = new Date().toISOString().slice(0, 10);
      downloadBlob(zipBlob, `MinoScan_Backup_${dateTag}.zip`);
    } finally {
      setBackingUp(false);
    }
  };

  const handleDelete = async (e: React.MouseEvent, docId: string) => {
    e.stopPropagation();
    if (!window.confirm(t.confirmDelete)) return;
    await deleteDocumentAndBlobs(docId);
    if (selectedDocId === docId) setSelectedDocId(null);
    await refreshStore();
  };

  return (
    <div
      className="min-h-screen bg-slate-50 text-slate-900 pt-safe pb-safe"
      onDragOver={(e) => {
        e.preventDefault();
        setIsDragging(true);
      }}
      onDragLeave={(e) => {
        if (e.currentTarget === e.target) setIsDragging(false);
      }}
      onDrop={handleDrop}
    >
      {/* Header */}
      <header className="sticky top-0 z-30 border-b border-slate-200/80 bg-white/90 backdrop-blur-md">
        <div className="mx-auto flex max-w-6xl items-center justify-between gap-3 px-4 py-3">
          <button
            onClick={() => setSelectedDocId(null)}
            className="flex items-center gap-2.5 text-left"
          >
            <div className="flex h-9 w-9 items-center justify-center rounded-xl bg-slate-900 text-indigo-400 shadow-xs">
              <ScanLine className="h-5 w-5" />
            </div>
            <div>
              <div className="flex items-center gap-2">
                <span className="text-base font-bold tracking-tight text-slate-900">MinoScan</span>
                <span className="hidden rounded-full bg-emerald-50 px-2 py-0.5 text-[10px] font-semibold text-emerald-700 ring-1 ring-emerald-200 sm:inline-block">
                  Local-First
                </span>
              </div>
              <p className="hidden text-[11px] text-slate-500 sm:block">{t.tagline}</p>
            </div>
          </button>

          <div className="flex items-center gap-1.5">
            <button
              onClick={handleBackupZip}
              disabled={backingUp || docs.length === 0}
              className="inline-flex items-center gap-1.5 rounded-xl px-2.5 py-2 text-xs font-medium text-slate-600 hover:bg-slate-100 disabled:opacity-40"
              title={t.backupZip}
            >
              {backingUp ? <Loader2 className="h-4 w-4 animate-spin" /> : <Archive className="h-4 w-4" />}
              <span className="hidden sm:inline">{t.backupZip}</span>
            </button>
            <button
              onClick={() => setLang((l) => (l === 'vi' ? 'en' : 'vi'))}
              className="inline-flex items-center gap-1 rounded-xl px-2.5 py-2 text-xs font-semibold text-slate-700 hover:bg-slate-100"
            >
              <Globe className="h-4 w-4 text-slate-500" />
              {lang === 'vi' ? 'VI' : 'EN'}
            </button>
            <button
              onClick={() => setSettingsOpen(true)}
              className="rounded-xl p-2 text-slate-600 hover:bg-slate-100"
              aria-label={t.settings}
              title={t.settings}
            >
              <Settings className="h-4 w-4" />
            </button>
          </div>
        </div>
      </header>

      {/* Drag Overlay */}
      {isDragging && (
        <div className="pointer-events-none fixed inset-0 z-50 flex items-center justify-center bg-indigo-600/15 backdrop-blur-xs">
          <div className="rounded-3xl border-2 border-dashed border-indigo-600 bg-white px-10 py-8 text-center shadow-2xl">
            <Upload className="mx-auto h-10 w-10 text-indigo-600" />
            <p className="mt-3 text-lg font-semibold text-slate-900">{t.dropActive}</p>
          </div>
        </div>
      )}

      {/* Detail View vs Home View */}
      {selectedDoc ? (
        <DocumentDetail
          lang={lang}
          doc={selectedDoc}
          onBack={() => {
            setSelectedDocId(null);
            refreshStore();
          }}
          onUpdated={() => refreshStore()}
          onOpenSettings={() => setSettingsOpen(true)}
        />
      ) : (
        <main className="mx-auto max-w-6xl px-4 pb-16 pt-5">
          {/* iOS Add to Home Screen Banner */}
          {showIosBanner && (
            <div className="mb-4 flex items-start justify-between gap-3 rounded-2xl bg-indigo-50 p-3.5 text-sm text-indigo-900 ring-1 ring-indigo-200">
              <div className="flex items-start gap-2.5">
                <Smartphone className="mt-0.5 h-5 w-5 shrink-0 text-indigo-600" />
                <div>
                  <div className="font-semibold">{t.iosHintTitle}</div>
                  <p className="text-xs text-indigo-800/80">{t.iosHintDesc}</p>
                </div>
              </div>
              <button
                onClick={() => setShowIosBanner(false)}
                className="rounded-lg p-1 text-indigo-500 hover:bg-indigo-100"
                aria-label={t.dismiss}
              >
                <X className="h-4 w-4" />
              </button>
            </div>
          )}

          {/* Zero-Friction Capture & Batch Dropzone */}
          <section className="rounded-3xl border-2 border-dashed border-slate-300 bg-white p-6 text-center shadow-xs transition hover:border-indigo-400">
            <div className="flex flex-wrap items-center justify-center gap-3">
              <button
                onClick={() => cameraInputRef.current?.click()}
                disabled={Boolean(scanProgress)}
                className="inline-flex items-center gap-2 rounded-2xl bg-slate-900 px-6 py-3.5 text-sm font-semibold text-white shadow-sm hover:bg-slate-800 disabled:opacity-50"
              >
                <Camera className="h-5 w-5 text-indigo-400" />
                {t.scanCamera}
              </button>
              <button
                onClick={() => fileInputRef.current?.click()}
                disabled={Boolean(scanProgress)}
                className="inline-flex items-center gap-2 rounded-2xl bg-indigo-600 px-6 py-3.5 text-sm font-semibold text-white shadow-sm hover:bg-indigo-700 disabled:opacity-50"
              >
                <Upload className="h-5 w-5" />
                {t.uploadFiles}
              </button>
            </div>
            <p className="mt-3 text-xs text-slate-500">{t.dropHint}</p>

            <input
              ref={cameraInputRef}
              type="file"
              accept="image/*"
              capture="environment"
              className="hidden"
              onChange={(e) => {
                if (e.target.files) handleIngestFiles(e.target.files);
                e.target.value = '';
              }}
            />
            <input
              ref={fileInputRef}
              type="file"
              accept="image/*"
              multiple
              data-testid="file-upload-input"
              className="hidden"
              onChange={(e) => {
                if (e.target.files) handleIngestFiles(e.target.files);
                e.target.value = '';
              }}
            />

            {/* Progress Indicator */}
            {scanProgress && (
              <div className="mx-auto mt-5 max-w-md rounded-2xl bg-slate-50 p-4 text-left ring-1 ring-slate-200">
                <div className="flex items-center justify-between text-xs font-medium text-slate-700">
                  <span className="inline-flex items-center gap-2">
                    <Loader2 className="h-4 w-4 animate-spin text-indigo-600" />
                    {formatProgressLabel(scanProgress)}
                    {scanProgress.fileCount && scanProgress.fileCount > 1
                      ? ` (${scanProgress.fileIndex}/${scanProgress.fileCount})`
                      : ''}
                  </span>
                  <span>{Math.min(100, Math.round(scanProgress.percent))}%</span>
                </div>
                <div className="mt-2 h-2 overflow-hidden rounded-full bg-slate-200">
                  <div
                    className="h-full rounded-full bg-indigo-600 transition-all duration-300"
                    style={{ width: `${Math.min(100, Math.max(5, scanProgress.percent))}%` }}
                  />
                </div>
              </div>
            )}

            {scanError && (
              <div className="mx-auto mt-4 max-w-lg rounded-xl bg-rose-50 px-4 py-2.5 text-xs font-medium text-rose-700 ring-1 ring-rose-200">
                {scanError}
              </div>
            )}
          </section>

          {/* Search Bar & Batch Export Toolbar */}
          <div className="mt-6 flex flex-col gap-3 md:flex-row md:items-center md:justify-between">
            <div className="relative flex-1">
              <Search className="pointer-events-none absolute left-3.5 top-1/2 h-4 w-4 -translate-y-1/2 text-slate-400" />
              <input
                type="search"
                value={searchQuery}
                onChange={(e) => setSearchQuery(e.target.value)}
                placeholder={t.searchPlaceholder}
                data-testid="search-input"
                className="w-full rounded-2xl border border-slate-200 bg-white py-2.5 pl-10 pr-4 text-sm text-slate-900 shadow-xs outline-none focus:border-indigo-500 focus:ring-2 focus:ring-indigo-500/15"
              />
            </div>

            {invoices.length > 0 && (
              <div className="flex flex-wrap items-center gap-2">
                <span className="text-xs font-medium text-slate-500">
                  {t.batchInvoicesCount(invoices.length)}
                </span>
                <button
                  onClick={handleBatchExportXlsx}
                  className="inline-flex items-center gap-1.5 rounded-xl bg-emerald-600 px-3.5 py-2 text-xs font-semibold text-white shadow-xs hover:bg-emerald-700"
                >
                  <FileSpreadsheet className="h-4 w-4" />
                  {t.exportXlsx}
                </button>
                <button
                  onClick={handleBatchExportCsv}
                  className="inline-flex items-center gap-1.5 rounded-xl bg-white px-3.5 py-2 text-xs font-semibold text-slate-700 shadow-xs ring-1 ring-slate-200 hover:bg-slate-50"
                >
                  <Download className="h-4 w-4" />
                  {t.exportCsv}
                </button>
              </div>
            )}
          </div>

          {/* Category Filter Chips */}
          <div className="mt-3 flex gap-2 overflow-x-auto pb-1">
            {CATEGORY_FILTERS.map((cat) => (
              <button
                key={cat}
                onClick={() => setCategoryFilter(cat)}
                className={`shrink-0 rounded-full px-3.5 py-1.5 text-xs font-medium transition ${
                  categoryFilter === cat
                    ? 'bg-slate-900 text-white'
                    : 'bg-white text-slate-600 ring-1 ring-slate-200 hover:bg-slate-100'
                }`}
              >
                {CATEGORY_LABELS[lang][cat]}
              </button>
            ))}
          </div>

          {/* Document List */}
          <section className="mt-5">
            {visibleDocs.length === 0 ? (
              <div className="rounded-3xl bg-white px-6 py-14 text-center shadow-xs ring-1 ring-slate-200">
                <div className="mx-auto flex h-12 w-12 items-center justify-center rounded-2xl bg-slate-100 text-slate-400">
                  <FileText className="h-6 w-6" />
                </div>
                <h3 className="mt-3 text-base font-semibold text-slate-800">
                  {docs.length === 0 ? t.docsEmptyTitle : t.noSearchResults}
                </h3>
                {docs.length === 0 && (
                  <p className="mx-auto mt-1 max-w-md text-xs text-slate-500">{t.docsEmptyDesc}</p>
                )}
              </div>
            ) : (
              <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
                {visibleDocs.map((doc) => (
                  <div
                    key={doc.id}
                    onClick={() => setSelectedDocId(doc.id)}
                    className="group flex cursor-pointer items-start gap-3 rounded-2xl bg-white p-3.5 shadow-xs ring-1 ring-slate-200 transition hover:shadow-md hover:ring-indigo-300"
                  >
                    <DocumentThumbnail thumbnailKey={doc.thumbnailKey} />
                    <div className="flex min-w-0 flex-1 flex-col">
                      <div className="flex items-start justify-between gap-2">
                        <span className="rounded-full bg-slate-100 px-2 py-0.5 text-[10px] font-semibold text-slate-700">
                          {CATEGORY_LABELS[lang][doc.category]}
                        </span>
                        <button
                          onClick={(e) => handleDelete(e, doc.id)}
                          className="rounded-lg p-1 text-slate-300 opacity-100 transition hover:bg-rose-50 hover:text-rose-600 sm:opacity-0 sm:group-hover:opacity-100"
                          aria-label="Delete"
                        >
                          <Trash2 className="h-3.5 w-3.5" />
                        </button>
                      </div>

                      <h3 className="mt-1.5 line-clamp-2 break-all text-xs font-semibold leading-snug text-slate-900">
                        {doc.filename}
                      </h3>

                      <div className="mt-auto flex flex-wrap items-center gap-1.5 pt-2 text-[11px] text-slate-500">
                        <span>{formatBytes(doc.fileSizeBytes)}</span>
                        {doc.invoiceTotal != null && (
                          <span className="rounded-md bg-indigo-50 px-1.5 py-0.5 font-semibold text-indigo-700">
                            {formatMoney(doc.invoiceTotal, doc.invoiceCurrency)}
                          </span>
                        )}
                        {doc.piiMatches.length > 0 && (
                          <span className="inline-flex items-center gap-0.5 rounded-md bg-rose-50 px-1.5 py-0.5 font-medium text-rose-700">
                            <ShieldAlert className="h-3 w-3" />
                            {doc.piiMatches.length}
                          </span>
                        )}
                        {doc.redactedCount > 0 && (
                          <span className="inline-flex items-center gap-0.5 rounded-md bg-emerald-50 px-1.5 py-0.5 font-medium text-emerald-700">
                            <ShieldCheck className="h-3 w-3" />
                            {doc.redactedCount}
                          </span>
                        )}
                      </div>
                    </div>
                  </div>
                ))}
              </div>
            )}
          </section>
        </main>
      )}

      <SettingsModal lang={lang} open={settingsOpen} onClose={() => setSettingsOpen(false)} />

      {pendingCropFiles && (
        <ScanCropperModal
          lang={lang}
          files={pendingCropFiles}
          onCancel={() => setPendingCropFiles(null)}
          onConfirm={handleConfirmCropPages}
        />
      )}
    </div>
  );
}

export default App;
