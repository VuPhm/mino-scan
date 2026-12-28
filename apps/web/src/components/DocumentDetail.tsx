import React, { useCallback, useEffect, useRef, useState } from 'react';
import {
  ArrowLeft,
  Check,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  ChevronUp,
  Copy,
  Download,
  FilePlus2,
  FileSpreadsheet,
  FileText,
  Loader2,
  PenTool,
  RotateCw,
  Share2,
  ShieldAlert,
  ShieldCheck,
  Sparkles,
  Trash2,
} from 'lucide-react';
import type {
  AppLang,
  BBox,
  Currency,
  OcrBlock,
  ParsedInvoice,
  StoredDocument,
} from '../engine/types';
import { scanWorkerClient } from '../engine/workerClient';
import { extractInvoiceWithGeminiByok, getSavedGeminiApiKey } from '../engine/aiBoost';
import { getBinaryBlob, putBinaryBlob } from '../storage/opfsStore';
import { getInvoice, upsertDocumentRecord, upsertInvoiceRecord } from '../storage/db';
import { CATEGORY_LABELS, PII_LABELS, TEXT } from '../i18n';
import { copyTextToClipboard, downloadBytes, formatBytes, formatMoney, shareOrDownloadPdf } from '../utils';

interface DocumentDetailProps {
  lang: AppLang;
  doc: StoredDocument;
  onBack: () => void;
  onUpdated: (doc: StoredDocument) => void;
  onOpenSettings: () => void;
}

export const DocumentDetail: React.FC<DocumentDetailProps> = ({
  lang,
  doc,
  onBack,
  onUpdated,
  onOpenSettings,
}) => {
  const t = TEXT[lang];
  const [pdfBytes, setPdfBytes] = useState<Uint8Array | null>(null);
  const [currentPage, setCurrentPage] = useState(1);
  const [pageCount, setPageCount] = useState(doc.pageCount || 1);
  const [pageImageUrl, setPageImageUrl] = useState<string | null>(null);
  const [pageJpegBytes, setPageJpegBytes] = useState<Uint8Array | null>(null);
  const [pageBlocks, setPageBlocks] = useState<OcrBlock[]>([]);
  const [pageText, setPageText] = useState('');
  const [copiedText, setCopiedText] = useState(false);
  const [imgStageHeight, setImgStageHeight] = useState(0);
  const [showTextLayer, setShowTextLayer] = useState(false);

  const [activeChip, setActiveChip] = useState<'redact' | 'invoice'>(
    doc.piiMatches.length > 0 && !doc.hasInvoice ? 'redact' : doc.hasInvoice ? 'invoice' : 'redact',
  );

  // Redaction state
  const [selectedPiiIdx, setSelectedPiiIdx] = useState<Set<number>>(
    () => new Set(doc.piiMatches.map((_, idx) => idx)),
  );
  const [drawMode, setDrawMode] = useState(false);
  const [manualBoxes, setManualBoxes] = useState<BBox[]>([]);
  const [drawingStart, setDrawingStart] = useState<{ x: number; y: number } | null>(null);
  const [draftBox, setDraftBox] = useState<BBox | null>(null);
  const [redacting, setRedacting] = useState(false);
  const [statusBanner, setStatusBanner] = useState<{ kind: 'success' | 'error' | 'info'; text: string } | null>(null);

  // Invoice state
  const [invoiceForm, setInvoiceForm] = useState<ParsedInvoice>({
    vendor_name: null,
    tax_id: null,
    invoice_number: null,
    issue_date: doc.documentDate ?? null,
    subtotal: null,
    vat_rate: null,
    vat_amount: null,
    total_amount: doc.invoiceTotal ?? null,
    currency: doc.invoiceCurrency ?? 'Vnd',
  });
  const [invoiceLoaded, setInvoiceLoaded] = useState(false);
  const [aiBoosting, setAiBoosting] = useState(false);
  const [busyPageOp, setBusyPageOp] = useState(false);

  const imgContainerRef = useRef<HTMLDivElement | null>(null);
  const addPageInputRef = useRef<HTMLInputElement | null>(null);

  // Sync PII selection when doc changes
  useEffect(() => {
    setSelectedPiiIdx(new Set(doc.piiMatches.map((_, idx) => idx)));
  }, [doc.id, doc.piiMatches.length]);

  // Load PDF binary from OPFS / IndexedDB
  useEffect(() => {
    let cancelled = false;
    (async () => {
      const bytes = await getBinaryBlob(doc.pdfKey);
      if (!cancelled && bytes) {
        setPdfBytes(bytes);
        setPageCount(doc.pageCount || 1);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [doc.id, doc.pdfKey, doc.pageCount]);

  // Load invoice record
  useEffect(() => {
    let cancelled = false;
    (async () => {
      const invRec = await getInvoice(doc.id);
      if (cancelled) return;
      if (invRec) {
        setInvoiceForm(invRec.invoice);
      } else if (doc.ocrText) {
        const parsed = await scanWorkerClient.parseInvoice(doc.ocrText);
        if (!cancelled) setInvoiceForm(parsed);
      }
      setInvoiceLoaded(true);
    })();
    return () => {
      cancelled = true;
    };
  }, [doc.id, doc.ocrText]);

  // Render preview image, OCR phrase blocks & text layer for active page
  const loadPageAssets = useCallback(async (bytes: Uint8Array, pageNum: number) => {
    const [images, text, blocks] = await Promise.all([
      scanWorkerClient.extractPageImages(bytes, pageNum),
      scanWorkerClient.extractPageText(bytes, pageNum),
      scanWorkerClient.extractPageBlocks(bytes, pageNum),
    ]);
    setPageText(text);
    setPageBlocks(blocks);
    if (images.length > 0) {
      const first = images[0];
      setPageJpegBytes(first);
      const url = URL.createObjectURL(new Blob([new Uint8Array(first)], { type: 'image/jpeg' }));
      setPageImageUrl((prev) => {
        if (prev) URL.revokeObjectURL(prev);
        return url;
      });
    } else {
      setPageJpegBytes(null);
      setPageImageUrl(null);
    }
    return blocks;
  }, []);

  // Track rendered container height so the transparent text layer scales cleanly
  useEffect(() => {
    const el = imgContainerRef.current;
    if (!el || typeof ResizeObserver === 'undefined') return;
    const ro = new ResizeObserver((entries) => {
      for (const entry of entries) {
        if (entry.contentRect.height > 0) {
          setImgStageHeight(entry.contentRect.height);
        }
      }
    });
    ro.observe(el);
    return () => ro.disconnect();
  }, [pageImageUrl]);

  useEffect(() => {
    if (!pdfBytes) return;
    loadPageAssets(pdfBytes, currentPage).catch((err) => {
      setStatusBanner({ kind: 'error', text: err instanceof Error ? err.message : String(err) });
    });
  }, [pdfBytes, currentPage, loadPageAssets]);

  useEffect(() => {
    return () => {
      if (pageImageUrl) URL.revokeObjectURL(pageImageUrl);
    };
  }, [pageImageUrl]);

  const togglePiiIndex = (idx: number) => {
    setSelectedPiiIdx((prev) => {
      const next = new Set(prev);
      if (next.has(idx)) next.delete(idx);
      else next.add(idx);
      return next;
    });
  };

  const getNormalizedPointer = (e: React.PointerEvent<HTMLDivElement>) => {
    const rect = imgContainerRef.current?.getBoundingClientRect();
    if (!rect || rect.width <= 0 || rect.height <= 0) return null;
    const x = Math.max(0, Math.min(1, (e.clientX - rect.left) / rect.width));
    const y = Math.max(0, Math.min(1, (e.clientY - rect.top) / rect.height));
    return { x, y };
  };

  const handlePointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!drawMode) return;
    const pt = getNormalizedPointer(e);
    if (!pt) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    setDrawingStart(pt);
    setDraftBox({ x: pt.x, y: pt.y, width: 0, height: 0 });
  };

  const handlePointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!drawMode || !drawingStart) return;
    const pt = getNormalizedPointer(e);
    if (!pt) return;
    setDraftBox({
      x: Math.min(drawingStart.x, pt.x),
      y: Math.min(drawingStart.y, pt.y),
      width: Math.abs(pt.x - drawingStart.x),
      height: Math.abs(pt.y - drawingStart.y),
    });
  };

  const handlePointerUp = () => {
    if (!drawMode || !drawingStart) return;
    if (draftBox && draftBox.width > 0.015 && draftBox.height > 0.012) {
      setManualBoxes((prev) => [...prev, draftBox]);
    }
    setDrawingStart(null);
    setDraftBox(null);
  };

  const boxesToRedact: BBox[] = [
    ...doc.piiMatches
      .filter((_, idx) => selectedPiiIdx.has(idx))
      .map((m) => m.redaction_bbox ?? m.span_bbox)
      .filter((b): b is BBox => Boolean(b)),
    ...manualBoxes,
  ];

  const handleApplyRedaction = async () => {
    if (!pdfBytes || boxesToRedact.length === 0) return;
    setRedacting(true);
    setStatusBanner(null);
    try {
      const result = await scanWorkerClient.redactPdf(
        pdfBytes,
        [{ page_number: currentPage, boxes: boxesToRedact }],
        doc.filename,
        doc.category,
      );
      await putBinaryBlob(doc.pdfKey, result.pdfBytes);
      const updatedDoc: StoredDocument = {
        ...doc,
        fileSizeBytes: result.pdfBytes.byteLength,
        ocrText: result.ocrText,
        searchFolded: result.searchFolded,
        piiMatches: result.remainingPii,
        redactedCount: doc.redactedCount + boxesToRedact.length,
        updatedAt: new Date().toISOString(),
      };
      await upsertDocumentRecord(updatedDoc);
      setPdfBytes(result.pdfBytes);
      setManualBoxes([]);
      setDrawMode(false);
      setSelectedPiiIdx(new Set(result.remainingPii.map((_, idx) => idx)));
      setShowTextLayer(true);
      await loadPageAssets(result.pdfBytes, currentPage);
      onUpdated(updatedDoc);
      setStatusBanner({ kind: 'success', text: t.redactionSuccess });
    } catch (err) {
      setStatusBanner({ kind: 'error', text: err instanceof Error ? err.message : String(err) });
    } finally {
      setRedacting(false);
    }
  };

  const handleRotate = async () => {
    if (!pdfBytes) return;
    setBusyPageOp(true);
    try {
      const rotated = await scanWorkerClient.rotatePage(pdfBytes, currentPage, 90);
      await putBinaryBlob(doc.pdfKey, rotated);
      const blocks = await loadPageAssets(rotated, currentPage);
      const remainingPii = await scanWorkerClient.detectPii(blocks);
      const updatedDoc: StoredDocument = {
        ...doc,
        fileSizeBytes: rotated.byteLength,
        piiMatches: remainingPii,
        updatedAt: new Date().toISOString(),
      };
      await upsertDocumentRecord(updatedDoc);
      setPdfBytes(rotated);
      setSelectedPiiIdx(new Set(remainingPii.map((_, idx) => idx)));
      onUpdated(updatedDoc);
    } catch (err) {
      setStatusBanner({ kind: 'error', text: err instanceof Error ? err.message : String(err) });
    } finally {
      setBusyPageOp(false);
    }
  };

  const handleCopyText = async () => {
    const textToCopy = (pageText || doc.ocrText || '').trim();
    if (!textToCopy) return;
    const ok = await copyTextToClipboard(textToCopy);
    if (ok) {
      setCopiedText(true);
      setTimeout(() => setCopiedText(false), 2000);
    }
  };

  const handleAddPage = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    e.target.value = '';
    if (!file || !pdfBytes) return;
    setBusyPageOp(true);
    setStatusBanner(null);
    try {
      const buf = await file.arrayBuffer();
      const merged = await scanWorkerClient.scanAppendPage(pdfBytes, buf, file.type || 'image/jpeg');
      await putBinaryBlob(doc.pdfKey, merged.pdfBytes);
      const combinedOcr = `${doc.ocrText}\n${merged.appendedOcrText}`.trim();
      const folded = await scanWorkerClient.foldSearchText(`${doc.filename} ${doc.category} ${combinedOcr}`);
      const updatedDoc: StoredDocument = {
        ...doc,
        pageCount: merged.pageCount,
        fileSizeBytes: merged.pdfBytes.byteLength,
        ocrText: combinedOcr,
        searchFolded: folded,
        updatedAt: new Date().toISOString(),
      };
      await upsertDocumentRecord(updatedDoc);
      setPdfBytes(merged.pdfBytes);
      setPageCount(merged.pageCount);
      setCurrentPage(merged.pageCount);
      onUpdated(updatedDoc);
    } catch (err) {
      setStatusBanner({ kind: 'error', text: err instanceof Error ? err.message : String(err) });
    } finally {
      setBusyPageOp(false);
    }
  };

  const handleSaveInvoice = async () => {
    await upsertInvoiceRecord(doc.id, doc.filename, invoiceForm);
    const updatedDoc: StoredDocument = {
      ...doc,
      hasInvoice: true,
      invoiceTotal: invoiceForm.total_amount ?? null,
      invoiceCurrency: invoiceForm.currency,
      updatedAt: new Date().toISOString(),
    };
    onUpdated(updatedDoc);
    setStatusBanner({ kind: 'success', text: t.invoiceSaved });
  };

  const handleAiBoost = async () => {
    const key = getSavedGeminiApiKey();
    if (!key) {
      setStatusBanner({ kind: 'info', text: t.aiBoostNeedKey });
      onOpenSettings();
      return;
    }
    if (!pageJpegBytes) return;
    setAiBoosting(true);
    setStatusBanner(null);
    try {
      const boosted = await extractInvoiceWithGeminiByok(pageJpegBytes, pageText || doc.ocrText, key);
      setInvoiceForm(boosted.invoice);
      await upsertInvoiceRecord(doc.id, doc.filename, boosted.invoice);
      const updatedOcrText = boosted.full_text ?? doc.ocrText;
      let updatedFolded = doc.searchFolded;
      if (boosted.full_text) {
        setPageText(boosted.full_text);
        updatedFolded = await scanWorkerClient.foldSearchText(
          `${doc.filename} ${doc.category} ${boosted.full_text}`,
        );
      }
      const updatedDoc: StoredDocument = {
        ...doc,
        ocrText: updatedOcrText,
        searchFolded: updatedFolded,
        hasInvoice: true,
        invoiceTotal: boosted.invoice.total_amount ?? null,
        invoiceCurrency: boosted.invoice.currency,
        updatedAt: new Date().toISOString(),
      };
      await upsertDocumentRecord(updatedDoc, boosted.invoice);
      onUpdated(updatedDoc);
      setStatusBanner({ kind: 'success', text: t.aiBoostDone });
    } catch (err) {
      setStatusBanner({ kind: 'error', text: err instanceof Error ? err.message : String(err) });
    } finally {
      setAiBoosting(false);
    }
  };

  const handleExportSingleCsv = async () => {
    try {
      const bytes = await scanWorkerClient.exportCsv([invoiceForm]);
      const base = doc.filename.replace(/\.pdf$/i, '');
      downloadBytes(bytes, `${base}.csv`, 'text/csv;charset=utf-8');
    } catch (err) {
      setStatusBanner({ kind: 'error', text: err instanceof Error ? err.message : String(err) });
    }
  };

  const handleExportSingleXlsx = async () => {
    try {
      const bytes = await scanWorkerClient.exportXlsx([invoiceForm]);
      const base = doc.filename.replace(/\.pdf$/i, '');
      downloadBytes(
        bytes,
        `${base}.xlsx`,
        'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet',
      );
    } catch (err) {
      setStatusBanner({ kind: 'error', text: err instanceof Error ? err.message : String(err) });
    }
  };

  const parseNumInput = (v: string): number | null => {
    const cleaned = v.trim();
    if (!cleaned) return null;
    const n = Number(cleaned);
    return Number.isFinite(n) ? n : null;
  };

  return (
    <div className="mx-auto max-w-6xl px-4 pb-16 pt-4">
      {/* Top Bar */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <button
          onClick={onBack}
          className="inline-flex items-center gap-1.5 rounded-xl bg-white px-3.5 py-2 text-sm font-medium text-slate-700 shadow-xs ring-1 ring-slate-200 hover:bg-slate-50"
        >
          <ArrowLeft className="h-4 w-4" />
          {t.backToLibrary}
        </button>

        <div className="flex flex-wrap items-center gap-2">
          <button
            onClick={() => pdfBytes && shareOrDownloadPdf(pdfBytes, doc.filename)}
            disabled={!pdfBytes}
            className="inline-flex items-center gap-1.5 rounded-xl bg-indigo-600 px-3.5 py-2 text-sm font-medium text-white shadow-xs hover:bg-indigo-700 disabled:opacity-50"
          >
            <Share2 className="h-4 w-4" />
            {t.sharePdf}
          </button>
          <button
            onClick={() => pdfBytes && downloadBytes(pdfBytes, doc.filename, 'application/pdf')}
            disabled={!pdfBytes}
            className="inline-flex items-center gap-1.5 rounded-xl bg-white px-3.5 py-2 text-sm font-medium text-slate-700 shadow-xs ring-1 ring-slate-200 hover:bg-slate-50 disabled:opacity-50"
          >
            <Download className="h-4 w-4" />
            {t.downloadPdf}
          </button>
        </div>
      </div>

      {/* Document Title & Auto-Name Banner */}
      <div className="mt-4 rounded-2xl bg-white p-4 shadow-xs ring-1 ring-slate-200">
        <div className="flex flex-wrap items-center gap-2 text-xs">
          <span className="rounded-full bg-slate-900 px-2.5 py-0.5 font-medium text-white">
            {CATEGORY_LABELS[lang][doc.category]}
          </span>
          {doc.documentDate && (
            <span className="rounded-full bg-slate-100 px-2.5 py-0.5 text-slate-600">
              {doc.documentDate}
            </span>
          )}
          <span className="rounded-full bg-slate-100 px-2.5 py-0.5 text-slate-600">
            {formatBytes(doc.fileSizeBytes)}
          </span>
          {doc.redactedCount > 0 && (
            <span className="inline-flex items-center gap-1 rounded-full bg-emerald-50 px-2.5 py-0.5 font-medium text-emerald-700 ring-1 ring-emerald-200">
              <ShieldCheck className="h-3.5 w-3.5" />
              {t.redactedBadge(doc.redactedCount)}
            </span>
          )}
        </div>
        <h1 className="mt-2 break-all text-base font-semibold text-slate-900 sm:text-lg">
          {doc.filename}
        </h1>
      </div>

      {statusBanner && (
        <div
          className={`mt-3 rounded-xl px-4 py-2.5 text-sm font-medium ring-1 ${
            statusBanner.kind === 'success'
              ? 'bg-emerald-50 text-emerald-800 ring-emerald-200'
              : statusBanner.kind === 'error'
                ? 'bg-rose-50 text-rose-800 ring-rose-200'
                : 'bg-indigo-50 text-indigo-800 ring-indigo-200'
          }`}
        >
          {statusBanner.text}
        </div>
      )}

      {/* Proactive Action Chips */}
      <div className="mt-4 flex flex-wrap gap-2">
        <button
          onClick={() => setActiveChip('redact')}
          className={`inline-flex items-center gap-2 rounded-full px-4 py-2 text-sm font-medium transition ${
            activeChip === 'redact'
              ? 'bg-rose-600 text-white shadow-sm'
              : 'bg-white text-slate-700 ring-1 ring-slate-200 hover:bg-rose-50 hover:text-rose-700'
          }`}
        >
          <ShieldAlert className="h-4 w-4" />
          {t.chipRedact}
          {doc.piiMatches.length > 0 && (
            <span
              className={`rounded-full px-1.5 py-0.5 text-xs ${
                activeChip === 'redact' ? 'bg-white/25 text-white' : 'bg-rose-100 text-rose-700'
              }`}
            >
              {doc.piiMatches.length}
            </span>
          )}
        </button>

        <button
          onClick={() => setActiveChip('invoice')}
          className={`inline-flex items-center gap-2 rounded-full px-4 py-2 text-sm font-medium transition ${
            activeChip === 'invoice'
              ? 'bg-indigo-600 text-white shadow-sm'
              : 'bg-white text-slate-700 ring-1 ring-slate-200 hover:bg-indigo-50 hover:text-indigo-700'
          }`}
        >
          <FileSpreadsheet className="h-4 w-4" />
          {t.chipInvoice}
          {invoiceForm.total_amount != null && (
            <span
              className={`rounded-full px-2 py-0.5 text-xs ${
                activeChip === 'invoice' ? 'bg-white/25 text-white' : 'bg-indigo-100 text-indigo-700'
              }`}
            >
              {formatMoney(invoiceForm.total_amount, invoiceForm.currency)}
            </span>
          )}
        </button>
      </div>

      {/* Main Split Workspace */}
      <div className="mt-4 grid gap-5 lg:grid-cols-12">
        {/* Left: Interactive Page Preview & Redaction Overlay */}
        <div className="lg:col-span-7">
          <div className="rounded-2xl bg-white p-3 shadow-xs ring-1 ring-slate-200">
            {/* Page Controls */}
            <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
              <div className="flex items-center gap-1.5">
                <button
                  onClick={() => setCurrentPage((p) => Math.max(1, p - 1))}
                  disabled={currentPage <= 1}
                  className="rounded-lg p-1.5 text-slate-600 hover:bg-slate-100 disabled:opacity-35"
                >
                  <ChevronLeft className="h-4 w-4" />
                </button>
                <span className="text-xs font-medium text-slate-700">
                  {t.pagesLabel(currentPage, pageCount)}
                </span>
                <button
                  onClick={() => setCurrentPage((p) => Math.min(pageCount, p + 1))}
                  disabled={currentPage >= pageCount}
                  className="rounded-lg p-1.5 text-slate-600 hover:bg-slate-100 disabled:opacity-35"
                >
                  <ChevronRight className="h-4 w-4" />
                </button>
              </div>

              <div className="grid w-full grid-cols-[auto_auto_auto] gap-1.5 sm:flex sm:w-auto sm:flex-wrap">
                <button
                  onClick={handleCopyText}
                  disabled={!(pageText || doc.ocrText).trim()}
                  data-testid="copy-text-btn"
                  className={`inline-flex min-h-10 items-center justify-center gap-1 rounded-lg px-1.5 py-1.5 sm:px-2.5 text-xs font-medium transition disabled:opacity-40 ${
                    copiedText
                      ? 'bg-emerald-100 text-emerald-800'
                      : 'bg-indigo-50 text-indigo-700 hover:bg-indigo-100'
                  }`}
                >
                  {copiedText ? <Check className="h-3.5 w-3.5 shrink-0" /> : <Copy className="h-3.5 w-3.5 shrink-0" />}
                  {copiedText ? t.copiedText : t.copyText}
                </button>
                <button
                  onClick={handleRotate}
                  disabled={busyPageOp || !pdfBytes}
                  className="inline-flex min-h-10 items-center justify-center gap-1 rounded-lg bg-slate-100 px-1.5 py-1.5 sm:px-2.5 text-xs font-medium text-slate-700 hover:bg-slate-200 disabled:opacity-50"
                >
                  <RotateCw className="h-3.5 w-3.5 shrink-0" />
                  {t.rotate90}
                </button>
                <button
                  onClick={() => addPageInputRef.current?.click()}
                  disabled={busyPageOp || !pdfBytes}
                  className="inline-flex min-h-10 items-center justify-center gap-1 rounded-lg bg-slate-100 px-1.5 py-1.5 sm:px-2.5 text-xs font-medium text-slate-700 hover:bg-slate-200 disabled:opacity-50"
                >
                  <FilePlus2 className="h-3.5 w-3.5 shrink-0" />
                  {t.addPage}
                </button>
                <input
                  ref={addPageInputRef}
                  type="file"
                  accept="image/*"
                  className="hidden"
                  onChange={handleAddPage}
                />
              </div>
            </div>

            {pageBlocks.length > 0 && !drawMode && (
              <p className="mb-3 text-xs leading-relaxed text-slate-500">{t.copyHint}</p>
            )}

            {/* Image + Normalized Bounding Box Overlay */}
            <div className="overflow-hidden rounded-xl bg-slate-100 p-2">
              {pageImageUrl ? (
                <div
                  ref={imgContainerRef}
                  onPointerDown={handlePointerDown}
                  onPointerMove={handlePointerMove}
                  onPointerUp={handlePointerUp}
                  className={`relative mx-auto w-fit max-w-full overflow-hidden rounded-lg shadow-sm ${
                    drawMode ? 'redaction-canvas-surface cursor-crosshair' : ''
                  }`}
                >
                  <img
                    src={pageImageUrl}
                    alt={doc.filename}
                    draggable={false}
                    onLoad={(e) => {
                      const rect = e.currentTarget.getBoundingClientRect();
                      if (rect.height > 0) setImgStageHeight(rect.height);
                    }}
                    className="block max-h-[68vh] w-auto select-none"
                  />

                  {/* Transparent Selectable Text Layer over rendered page */}
                  {pageBlocks.length > 0 && (
                    <div
                      data-testid="selectable-text-layer"
                      className={`absolute inset-0 overflow-hidden ${
                        drawMode ? 'pointer-events-none select-none' : 'pointer-events-auto select-text'
                      }`}
                    >
                      {pageBlocks.map((blk, idx) => {
                        const b = blk.bbox;
                        if (!b || !blk.text) return null;
                        const fontPx =
                          imgStageHeight > 0
                            ? Math.max(8, Math.round(b.height * imgStageHeight * 0.85))
                            : 12;
                        return (
                          <span
                            key={`txt-${idx}`}
                            className="absolute block overflow-hidden whitespace-nowrap text-transparent selection:bg-indigo-500/35 selection:text-transparent"
                            style={{
                              left: `${b.x * 100}%`,
                              top: `${b.y * 100}%`,
                              width: `${b.width * 100}%`,
                              height: `${b.height * 100}%`,
                              fontSize: `${fontPx}px`,
                              lineHeight: 1,
                              cursor: drawMode ? 'crosshair' : 'text',
                            }}
                          >
                            {blk.text}
                          </span>
                        );
                      })}
                    </div>
                  )}

                  {/* Auto-detected PII boxes */}
                  {activeChip === 'redact' &&
                    doc.piiMatches.map((m, idx) => {
                      const b = m.redaction_bbox ?? m.span_bbox;
                      if (!b || !selectedPiiIdx.has(idx)) return null;
                      return (
                        <div
                          key={`${m.kind}-${m.start}-${idx}`}
                          onClick={(e) => {
                            e.stopPropagation();
                            togglePiiIndex(idx);
                          }}
                          title={`${PII_LABELS[lang][m.kind]}: ${m.value}`}
                          className="absolute cursor-pointer rounded-xs border-2 border-rose-500 bg-rose-500/35 transition hover:bg-rose-600/50"
                          style={{
                            left: `${b.x * 100}%`,
                            top: `${b.y * 100}%`,
                            width: `${b.width * 100}%`,
                            height: `${b.height * 100}%`,
                          }}
                        />
                      );
                    })}

                  {/* Manual drawn boxes */}
                  {manualBoxes.map((b, idx) => (
                    <div
                      key={`manual-${idx}`}
                      onClick={(e) => {
                        e.stopPropagation();
                        setManualBoxes((prev) => prev.filter((_, i) => i !== idx));
                      }}
                      className="absolute cursor-pointer rounded-xs border-2 border-slate-900 bg-slate-900/55"
                      style={{
                        left: `${b.x * 100}%`,
                        top: `${b.y * 100}%`,
                        width: `${b.width * 100}%`,
                        height: `${b.height * 100}%`,
                      }}
                    />
                  ))}

                  {/* Live drag preview */}
                  {draftBox && (
                    <div
                      className="pointer-events-none absolute border-2 border-dashed border-slate-900 bg-slate-900/30"
                      style={{
                        left: `${draftBox.x * 100}%`,
                        top: `${draftBox.y * 100}%`,
                        width: `${draftBox.width * 100}%`,
                        height: `${draftBox.height * 100}%`,
                      }}
                    />
                  )}
                </div>
              ) : (
                <div className="flex h-64 items-center justify-center text-slate-400">
                  <Loader2 className="h-6 w-6 animate-spin" />
                </div>
              )}
            </div>

            {/* Collapsible Searchable PDF Text Layer Inspector */}
            <div className="mt-3 rounded-xl border border-slate-200 bg-slate-50">
              <button
                onClick={() => setShowTextLayer((v) => !v)}
                className="flex w-full items-center justify-between px-3.5 py-2.5 text-left text-xs font-medium text-slate-700"
              >
                <span className="inline-flex items-center gap-1.5">
                  <FileText className="h-3.5 w-3.5 text-indigo-600" />
                  {t.searchableTextTitle}
                </span>
                {showTextLayer ? <ChevronUp className="h-4 w-4" /> : <ChevronDown className="h-4 w-4" />}
              </button>
              {showTextLayer && (
                <pre
                  data-testid="pdf-text-layer"
                  className="max-h-52 overflow-auto border-t border-slate-200 px-3.5 py-3 font-mono text-xs whitespace-pre-wrap text-slate-700"
                >
                  {pageText || t.searchableTextEmpty}
                </pre>
              )}
            </div>
          </div>
        </div>

        {/* Right: Active Proactive Action Panel */}
        <div className="lg:col-span-5">
          {activeChip === 'redact' ? (
            <div className="rounded-2xl bg-white p-5 shadow-xs ring-1 ring-slate-200">
              <h2 className="flex items-center gap-2 text-base font-semibold text-slate-900">
                <ShieldAlert className="h-5 w-5 text-rose-600" />
                {t.chipRedact}
              </h2>
              <p className="mt-1 text-xs leading-relaxed text-slate-500">
                {t.applyRedactionDesc}
              </p>

              {/* Manual Draw Toggle */}
              <div className="mt-4 flex flex-wrap gap-2">
                <button
                  onClick={() => setDrawMode((v) => !v)}
                  className={`inline-flex items-center gap-1.5 rounded-xl px-3 py-2 text-xs font-medium transition ${
                    drawMode
                      ? 'bg-slate-900 text-white'
                      : 'bg-slate-100 text-slate-700 hover:bg-slate-200'
                  }`}
                >
                  <PenTool className="h-3.5 w-3.5" />
                  {drawMode ? t.manualDrawActive : t.manualDraw}
                </button>
                {manualBoxes.length > 0 && (
                  <button
                    onClick={() => setManualBoxes([])}
                    className="inline-flex items-center gap-1 rounded-xl bg-rose-50 px-3 py-2 text-xs font-medium text-rose-700 hover:bg-rose-100"
                  >
                    <Trash2 className="h-3.5 w-3.5" />
                    {t.clearManual} ({manualBoxes.length})
                  </button>
                )}
              </div>

              {/* Detected PII List */}
              <div className="mt-4 space-y-2">
                {doc.piiMatches.length === 0 ? (
                  <p className="rounded-xl bg-slate-50 p-3 text-xs text-slate-500 ring-1 ring-slate-200/70">
                    {t.noPiiFound}
                  </p>
                ) : (
                  doc.piiMatches.map((m, idx) => {
                    const checked = selectedPiiIdx.has(idx);
                    return (
                      <label
                        key={`${m.kind}-${m.start}-${idx}`}
                        className={`flex cursor-pointer items-center justify-between gap-3 rounded-xl border p-3 transition ${
                          checked
                            ? 'border-rose-300 bg-rose-50/70'
                            : 'border-slate-200 bg-white hover:bg-slate-50'
                        }`}
                      >
                        <div className="flex min-w-0 items-center gap-2.5">
                          <input
                            type="checkbox"
                            checked={checked}
                            onChange={() => togglePiiIndex(idx)}
                            className="h-4 w-4 rounded border-slate-300 text-rose-600 focus:ring-rose-500"
                          />
                          <div className="min-w-0">
                            <div className="text-xs font-semibold text-rose-700">
                              {PII_LABELS[lang][m.kind]}
                            </div>
                            <div className="truncate font-mono text-xs text-slate-800">
                              {m.value}
                            </div>
                          </div>
                        </div>
                        {!m.redaction_bbox && !m.span_bbox && (
                          <span className="text-[10px] text-amber-600">no bbox</span>
                        )}
                      </label>
                    );
                  })
                )}
              </div>

              {/* Apply True Redaction Button */}
              <button
                onClick={handleApplyRedaction}
                disabled={redacting || boxesToRedact.length === 0}
                className="mt-5 flex w-full items-center justify-center gap-2 rounded-xl bg-rose-600 px-4 py-3 text-sm font-semibold text-white shadow-sm hover:bg-rose-700 disabled:cursor-not-allowed disabled:opacity-45"
              >
                {redacting ? (
                  <>
                    <Loader2 className="h-4 w-4 animate-spin" />
                    {t.redacting}
                  </>
                ) : (
                  <>
                    <ShieldCheck className="h-4 w-4" />
                    {t.applyRedaction} ({boxesToRedact.length})
                  </>
                )}
              </button>
            </div>
          ) : (
            <div className="rounded-2xl bg-white p-5 shadow-xs ring-1 ring-slate-200">
              <div className="flex items-center justify-between gap-2">
                <h2 className="flex items-center gap-2 text-base font-semibold text-slate-900">
                  <FileSpreadsheet className="h-5 w-5 text-indigo-600" />
                  {t.invoiceSectionTitle}
                </h2>
                <button
                  onClick={handleAiBoost}
                  disabled={aiBoosting || !pageJpegBytes}
                  className="inline-flex items-center gap-1.5 rounded-xl bg-amber-50 px-3 py-1.5 text-xs font-semibold text-amber-700 ring-1 ring-amber-200 hover:bg-amber-100 disabled:opacity-50"
                >
                  {aiBoosting ? (
                    <Loader2 className="h-3.5 w-3.5 animate-spin" />
                  ) : (
                    <Sparkles className="h-3.5 w-3.5" />
                  )}
                  {aiBoosting ? t.aiBoosting : t.aiBoost}
                </button>
              </div>

              {!invoiceLoaded ? (
                <div className="flex h-40 items-center justify-center text-slate-400">
                  <Loader2 className="h-5 w-5 animate-spin" />
                </div>
              ) : (
                <div className="mt-4 space-y-3">
                  <div>
                    <label className="text-xs font-medium text-slate-600">{t.vendor}</label>
                    <input
                      type="text"
                      value={invoiceForm.vendor_name ?? ''}
                      onChange={(e) => setInvoiceForm({ ...invoiceForm, vendor_name: e.target.value || null })}
                      className="mt-1 w-full rounded-xl border border-slate-300 px-3 py-2 text-sm text-slate-900 outline-none focus:border-indigo-500"
                    />
                  </div>

                  <div className="grid grid-cols-2 gap-3">
                    <div>
                      <label className="text-xs font-medium text-slate-600">{t.taxId}</label>
                      <input
                        type="text"
                        value={invoiceForm.tax_id ?? ''}
                        onChange={(e) => setInvoiceForm({ ...invoiceForm, tax_id: e.target.value || null })}
                        className="mt-1 w-full rounded-xl border border-slate-300 px-3 py-2 font-mono text-sm text-slate-900 outline-none focus:border-indigo-500"
                      />
                    </div>
                    <div>
                      <label className="text-xs font-medium text-slate-600">{t.invoiceNumber}</label>
                      <input
                        type="text"
                        value={invoiceForm.invoice_number ?? ''}
                        onChange={(e) => setInvoiceForm({ ...invoiceForm, invoice_number: e.target.value || null })}
                        className="mt-1 w-full rounded-xl border border-slate-300 px-3 py-2 font-mono text-sm text-slate-900 outline-none focus:border-indigo-500"
                      />
                    </div>
                  </div>

                  <div className="grid grid-cols-2 gap-3">
                    <div>
                      <label className="text-xs font-medium text-slate-600">{t.issueDate}</label>
                      <input
                        type="date"
                        value={invoiceForm.issue_date ?? ''}
                        onChange={(e) => setInvoiceForm({ ...invoiceForm, issue_date: e.target.value || null })}
                        className="mt-1 w-full rounded-xl border border-slate-300 px-3 py-2 text-sm text-slate-900 outline-none focus:border-indigo-500"
                      />
                    </div>
                    <div>
                      <label className="text-xs font-medium text-slate-600">{t.currency}</label>
                      <select
                        value={invoiceForm.currency}
                        onChange={(e) => setInvoiceForm({ ...invoiceForm, currency: e.target.value as Currency })}
                        className="mt-1 w-full rounded-xl border border-slate-300 bg-white px-3 py-2 text-sm text-slate-900 outline-none focus:border-indigo-500"
                      >
                        <option value="Vnd">VND (đ)</option>
                        <option value="Usd">USD ($)</option>
                        <option value="Eur">EUR (€)</option>
                        <option value="Gbp">GBP (£)</option>
                        <option value="Jpy">JPY (¥)</option>
                        <option value="Unknown">—</option>
                      </select>
                    </div>
                  </div>

                  <div className="grid grid-cols-2 gap-3">
                    <div>
                      <label className="text-xs font-medium text-slate-600">{t.subtotal}</label>
                      <input
                        type="number"
                        step="any"
                        value={invoiceForm.subtotal ?? ''}
                        onChange={(e) => setInvoiceForm({ ...invoiceForm, subtotal: parseNumInput(e.target.value) })}
                        className="mt-1 w-full rounded-xl border border-slate-300 px-3 py-2 font-mono text-sm text-slate-900 outline-none focus:border-indigo-500"
                      />
                    </div>
                    <div>
                      <label className="text-xs font-medium text-slate-600">{t.vatRate}</label>
                      <input
                        type="number"
                        step="any"
                        value={invoiceForm.vat_rate ?? ''}
                        onChange={(e) => setInvoiceForm({ ...invoiceForm, vat_rate: parseNumInput(e.target.value) })}
                        className="mt-1 w-full rounded-xl border border-slate-300 px-3 py-2 font-mono text-sm text-slate-900 outline-none focus:border-indigo-500"
                      />
                    </div>
                  </div>

                  <div className="grid grid-cols-2 gap-3">
                    <div>
                      <label className="text-xs font-medium text-slate-600">{t.vatAmount}</label>
                      <input
                        type="number"
                        step="any"
                        value={invoiceForm.vat_amount ?? ''}
                        onChange={(e) => setInvoiceForm({ ...invoiceForm, vat_amount: parseNumInput(e.target.value) })}
                        className="mt-1 w-full rounded-xl border border-slate-300 px-3 py-2 font-mono text-sm text-slate-900 outline-none focus:border-indigo-500"
                      />
                    </div>
                    <div>
                      <label className="text-xs font-medium text-slate-600">{t.totalAmount}</label>
                      <input
                        type="number"
                        step="any"
                        value={invoiceForm.total_amount ?? ''}
                        onChange={(e) => setInvoiceForm({ ...invoiceForm, total_amount: parseNumInput(e.target.value) })}
                        className="mt-1 w-full rounded-xl border border-indigo-400 bg-indigo-50/40 px-3 py-2 font-mono text-sm font-semibold text-indigo-950 outline-none focus:border-indigo-600"
                      />
                    </div>
                  </div>

                  <button
                    onClick={handleSaveInvoice}
                    className="flex w-full items-center justify-center gap-2 rounded-xl bg-slate-900 px-4 py-2.5 text-sm font-medium text-white hover:bg-slate-800"
                  >
                    <Check className="h-4 w-4" />
                    {t.saveInvoice}
                  </button>

                  <div className="grid grid-cols-2 gap-2 pt-1">
                    <button
                      onClick={handleExportSingleXlsx}
                      className="inline-flex items-center justify-center gap-1.5 rounded-xl bg-emerald-600 px-3 py-2.5 text-xs font-semibold text-white hover:bg-emerald-700"
                    >
                      <FileSpreadsheet className="h-4 w-4" />
                      {t.exportXlsx}
                    </button>
                    <button
                      onClick={handleExportSingleCsv}
                      className="inline-flex items-center justify-center gap-1.5 rounded-xl bg-white px-3 py-2.5 text-xs font-semibold text-slate-700 ring-1 ring-slate-300 hover:bg-slate-50"
                    >
                      <Download className="h-4 w-4" />
                      {t.exportCsv}
                    </button>
                  </div>
                </div>
              )}
            </div>
          )}
        </div>
      </div>
    </div>
  );
};
