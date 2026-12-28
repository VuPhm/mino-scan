import type {
  Currency,
  DocCategory,
  DocumentAnalysis,
  DocumentQuad,
  OcrBlock,
  PageRedaction,
  ParsedInvoice,
  PdfBuildOptions,
  PiiMatch,
  ProcessedScanResult,
  QuadPoint,
  ScanFilterMode,
  ScanPageInputConfig,
  ScanProgress,
} from './types';
import {
  makeOcrAndThumbFromCleanJpeg,
  normalizeImageOrientation,
  preprocessImageForScan,
} from './ramGuard';
import { TesseractOcrProvider } from './ocrProvider';

type WasmModule = typeof import('../wasm-pkg/wasm_web');

let wasmPromise: Promise<WasmModule> | null = null;
const ocrProvider = new TesseractOcrProvider();

async function getWasm(): Promise<WasmModule> {
  if (!wasmPromise) {
    wasmPromise = (async () => {
      const mod = await import('../wasm-pkg/wasm_web');
      await mod.default();
      return mod;
    })();
  }
  return wasmPromise;
}

function todayIso(): string {
  const now = new Date();
  const y = now.getFullYear();
  const m = String(now.getMonth() + 1).padStart(2, '0');
  const d = String(now.getDate()).padStart(2, '0');
  return `${y}-${m}-${d}`;
}

export interface WorkerRequest {
  id: number;
  type:
    | 'detectQuad'
    | 'previewWarpFilter'
    | 'scanPages'
    | 'scanImage'
    | 'scanAppendPage'
    | 'redactPdf'
    | 'extractPageText'
    | 'extractPageBlocks'
    | 'extractPageImages'
    | 'getPageCount'
    | 'mergePdfs'
    | 'rotatePage'
    | 'detectPii'
    | 'parseInvoice'
    | 'foldSearchText'
    | 'exportCsv'
    | 'exportXlsx';
  payload: Record<string, unknown>;
}

export interface WorkerResponse {
  id: number;
  ok: boolean;
  result?: unknown;
  error?: string;
  progress?: ScanProgress;
}

function emitProgress(id: number, progress: ScanProgress) {
  self.postMessage({ id, ok: true, progress } satisfies WorkerResponse);
}

const FULL_FRAME_CORNERS: [QuadPoint, QuadPoint, QuadPoint, QuadPoint] = [
  { x: 0, y: 0 },
  { x: 1, y: 0 },
  { x: 1, y: 1 },
  { x: 0, y: 1 },
];

async function processMultiplePages(
  id: number,
  pages: ScanPageInputConfig[],
  fallbackDate?: string,
  pdfOptions?: Partial<PdfBuildOptions>,
): Promise<ProcessedScanResult> {
  if (pages.length === 0) {
    throw new Error('At least one page is required');
  }

  const wasm = await getWasm();
  const total = pages.length;
  const pdfPages: Array<{ image_bytes: Uint8Array; ocr_blocks: OcrBlock[] }> = [];
  const allLineBlocks: OcrBlock[] = [];
  const allPhraseBlocks: OcrBlock[] = [];
  const allTexts: string[] = [];
  let thumbnailBytes: Uint8Array | null = null;

  for (let i = 0; i < total; i++) {
    const page = pages[i];
    const basePct = Math.round((i / total) * 80);
    const spanPct = Math.max(10, Math.round(80 / total));

    emitProgress(id, {
      stage: 'warping',
      percent: basePct + Math.round(spanPct * 0.15),
      message: 'Dewarping & cleaning shadow...',
      fileIndex: i + 1,
      fileCount: total,
    });

    const cleanJpeg = wasm.wasm_warp_and_filter_image(
      new Uint8Array(page.buffer),
      page.corners,
      page.filterMode,
      2200,
      84,
    );

    const prepared = await makeOcrAndThumbFromCleanJpeg(cleanJpeg);
    if (!thumbnailBytes) {
      thumbnailBytes = prepared.thumbnailBytes;
    }

    emitProgress(id, {
      stage: 'ocr-loading',
      percent: basePct + Math.round(spanPct * 0.30),
      message: 'Initializing on-device OCR (vie+eng)...',
      fileIndex: i + 1,
      fileCount: total,
    });

    const ocrResult = await ocrProvider.recognize(
      prepared.ocrBlob,
      prepared.ocrWidth,
      prepared.ocrHeight,
      (evt) => {
        if (
          evt.status.includes('loading') ||
          evt.status.includes('initializing') ||
          evt.status.includes('downloading')
        ) {
          emitProgress(id, {
            stage: 'ocr-loading',
            percent: basePct + Math.round(spanPct * (0.30 + evt.progress * 0.25)),
            message: evt.isFirstLoad
              ? `first-load:${Math.round(evt.progress * 100)}`
              : `loading:${Math.round(evt.progress * 100)}`,
            fileIndex: i + 1,
            fileCount: total,
          });
        } else if (evt.status.includes('recognizing')) {
          emitProgress(id, {
            stage: 'ocr-recognizing',
            percent: basePct + Math.round(spanPct * (0.55 + evt.progress * 0.40)),
            message: `recognizing:${Math.round(evt.progress * 100)}`,
            fileIndex: i + 1,
            fileCount: total,
          });
        }
      },
    );

    pdfPages.push({
      image_bytes: cleanJpeg,
      ocr_blocks: ocrResult.blocks.filter((b) => Boolean(b.bbox)),
    });
    if (i === 0) {
      allPhraseBlocks.push(...ocrResult.blocks);
    }
    allLineBlocks.push(...ocrResult.lineBlocks);
    if (ocrResult.fullText.trim()) {
      allTexts.push(ocrResult.fullText.trim());
    }
  }

  emitProgress(id, {
    stage: 'analyzing',
    percent: 84,
    message: 'Analyzing document, PII & invoice fields...',
    fileIndex: total,
    fileCount: total,
  });

  const analysis = wasm.wasm_analyze_document(
    allLineBlocks,
    fallbackDate || todayIso(),
  ) as DocumentAnalysis;

  emitProgress(id, {
    stage: 'building-pdf',
    percent: 93,
    message: 'Building Searchable PDF...',
    fileIndex: total,
    fileCount: total,
  });

  const options: PdfBuildOptions = {
    jpeg_quality: pdfOptions?.jpeg_quality ?? 80,
    enhance_paper: false,
    filter_mode: 'original',
    max_edge_px: pdfOptions?.max_edge_px ?? 2200,
  };

  const pdfBytes = wasm.wasm_build_searchable_pdf(pdfPages, options);
  const fullText = allTexts.join('\n').trim();

  const invoiceSearchParts = analysis.invoice
    ? [
        analysis.invoice.vendor_name ?? '',
        analysis.invoice.tax_id ?? '',
        analysis.invoice.invoice_number ?? '',
        analysis.invoice.total_amount != null ? String(analysis.invoice.total_amount) : '',
      ].join(' ')
    : '';

  const searchFolded = wasm.wasm_fold_search_text(
    [analysis.suggested_filename, analysis.category, fullText, invoiceSearchParts].join(' '),
  );

  const pageCount = wasm.wasm_get_pdf_page_count(pdfBytes);

  return {
    pdfBytes,
    thumbnailBytes: thumbnailBytes ?? new Uint8Array(0),
    ocrBlocks: allPhraseBlocks,
    ocrText: fullText,
    analysis,
    searchFolded,
    pageCount,
  };
}

async function processSingleImage(
  id: number,
  bytes: ArrayBuffer,
  mimeType: string,
  fallbackDate?: string,
  pdfOptions?: Partial<PdfBuildOptions>,
): Promise<ProcessedScanResult> {
  emitProgress(id, {
    stage: 'ram-guard',
    percent: 10,
    message: 'Optimizing image dimensions (RAM Guard)...',
  });

  const preprocessed = await preprocessImageForScan(bytes, mimeType);
  const wasm = await getWasm();

  // Apply MagicColor filter before OCR so shadows are cleaned prior to recognition.
  const filterMode: ScanFilterMode =
    pdfOptions?.filter_mode ?? (pdfOptions?.enhance_paper === false ? 'original' : 'magic_color');
  const cleanJpeg = wasm.wasm_warp_and_filter_image(
    preprocessed.pdfImageBytes,
    FULL_FRAME_CORNERS,
    filterMode,
    2200,
    84,
  );
  const cleanPrepared = await makeOcrAndThumbFromCleanJpeg(cleanJpeg);

  emitProgress(id, {
    stage: 'ocr-loading',
    percent: 20,
    message: 'Initializing on-device OCR (vie+eng)...',
  });

  const ocrResult = await ocrProvider.recognize(
    cleanPrepared.ocrBlob,
    cleanPrepared.ocrWidth,
    cleanPrepared.ocrHeight,
    (evt) => {
      if (
        evt.status.includes('loading') ||
        evt.status.includes('initializing') ||
        evt.status.includes('downloading')
      ) {
        emitProgress(id, {
          stage: 'ocr-loading',
          percent: 20 + Math.round(evt.progress * 30),
          message: evt.isFirstLoad
            ? `first-load:${Math.round(evt.progress * 100)}`
            : `loading:${Math.round(evt.progress * 100)}`,
        });
      } else if (evt.status.includes('recognizing')) {
        emitProgress(id, {
          stage: 'ocr-recognizing',
          percent: 50 + Math.round(evt.progress * 28),
          message: `recognizing:${Math.round(evt.progress * 100)}`,
        });
      }
    },
  );

  emitProgress(id, {
    stage: 'analyzing',
    percent: 82,
    message: 'Analyzing document, PII & invoice fields...',
  });

  const analysis = wasm.wasm_analyze_document(
    ocrResult.lineBlocks,
    fallbackDate || todayIso(),
  ) as DocumentAnalysis;

  emitProgress(id, {
    stage: 'building-pdf',
    percent: 92,
    message: 'Building Searchable PDF...',
  });

  const options: PdfBuildOptions = {
    jpeg_quality: pdfOptions?.jpeg_quality ?? 80,
    enhance_paper: false,
    filter_mode: 'original',
    max_edge_px: pdfOptions?.max_edge_px ?? 2200,
  };

  const pdfBytes = wasm.wasm_build_searchable_pdf(
    [
      {
        image_bytes: cleanJpeg,
        ocr_blocks: ocrResult.blocks.filter((b) => Boolean(b.bbox)),
      },
    ],
    options,
  );

  const invoiceSearchParts = analysis.invoice
    ? [
        analysis.invoice.vendor_name ?? '',
        analysis.invoice.tax_id ?? '',
        analysis.invoice.invoice_number ?? '',
        analysis.invoice.total_amount != null ? String(analysis.invoice.total_amount) : '',
      ].join(' ')
    : '';

  const searchFolded = wasm.wasm_fold_search_text(
    [analysis.suggested_filename, analysis.category, ocrResult.fullText, invoiceSearchParts].join(
      ' ',
    ),
  );

  const pageCount = wasm.wasm_get_pdf_page_count(pdfBytes);

  return {
    pdfBytes,
    thumbnailBytes: cleanPrepared.thumbnailBytes,
    ocrBlocks: ocrResult.blocks,
    ocrText: ocrResult.fullText,
    analysis,
    searchFolded,
    pageCount,
  };
}

self.onmessage = async (event: MessageEvent<WorkerRequest>) => {
  const { id, type, payload } = event.data;
  try {
    switch (type) {
      case 'detectQuad': {
        const wasm = await getWasm();
        const normalized = await normalizeImageOrientation(
          payload.imageBuffer as ArrayBuffer,
          (payload.mimeType as string) || 'image/jpeg',
          960,
          'image/jpeg',
          0.85,
        );
        const quad = wasm.wasm_detect_document_quad(normalized.bytes) as DocumentQuad;
        self.postMessage({ id, ok: true, result: quad } satisfies WorkerResponse);
        return;
      }

      case 'previewWarpFilter': {
        const wasm = await getWasm();
        const bytes = new Uint8Array(payload.imageBuffer as ArrayBuffer);
        const corners = payload.corners as [QuadPoint, QuadPoint, QuadPoint, QuadPoint];
        const filterMode = (payload.filterMode as ScanFilterMode) || 'magic_color';
        const maxEdgePx = (payload.maxEdgePx as number | undefined) ?? 1100;
        const previewBytes = wasm.wasm_warp_and_filter_image(
          bytes,
          corners,
          filterMode,
          maxEdgePx,
          82,
        );
        self.postMessage(
          { id, ok: true, result: previewBytes } satisfies WorkerResponse,
          { transfer: [previewBytes.buffer] },
        );
        return;
      }

      case 'scanPages': {
        const pages = payload.pages as ScanPageInputConfig[];
        const result = await processMultiplePages(
          id,
          pages,
          payload.fallbackDate as string | undefined,
          payload.pdfOptions as Partial<PdfBuildOptions> | undefined,
        );
        self.postMessage(
          { id, ok: true, result } satisfies WorkerResponse,
          {
            transfer: [result.pdfBytes.buffer, result.thumbnailBytes.buffer],
          },
        );
        return;
      }

      case 'scanImage': {
        const result = await processSingleImage(
          id,
          payload.imageBuffer as ArrayBuffer,
          (payload.mimeType as string) || 'image/jpeg',
          payload.fallbackDate as string | undefined,
          payload.pdfOptions as Partial<PdfBuildOptions> | undefined,
        );
        self.postMessage(
          { id, ok: true, result } satisfies WorkerResponse,
          {
            transfer: [result.pdfBytes.buffer, result.thumbnailBytes.buffer],
          },
        );
        return;
      }

      case 'scanAppendPage': {
        const existingPdf = new Uint8Array(payload.existingPdf as ArrayBuffer);
        const newScan = await processSingleImage(
          id,
          payload.imageBuffer as ArrayBuffer,
          (payload.mimeType as string) || 'image/jpeg',
        );
        const wasm = await getWasm();
        const mergedPdf = wasm.wasm_merge_pdfs([existingPdf, newScan.pdfBytes]);
        const pageCount = wasm.wasm_get_pdf_page_count(mergedPdf);
        self.postMessage(
          {
            id,
            ok: true,
            result: {
              pdfBytes: mergedPdf,
              pageCount,
              appendedOcrText: newScan.ocrText,
            },
          } satisfies WorkerResponse,
          { transfer: [mergedPdf.buffer] },
        );
        return;
      }

      case 'redactPdf': {
        const wasm = await getWasm();
        const pdfBytes = new Uint8Array(payload.pdfBuffer as ArrayBuffer);
        const redactions = payload.redactions as PageRedaction[];
        const redactedPdf = wasm.wasm_redact_pdf(pdfBytes, redactions);
        const pageCount = wasm.wasm_get_pdf_page_count(redactedPdf);
        const pageTexts: string[] = [];
        for (let p = 1; p <= pageCount; p++) {
          pageTexts.push(wasm.wasm_extract_pdf_page_text(redactedPdf, p));
        }
        const fullText = pageTexts.join('\n').trim();
        const searchFolded = wasm.wasm_fold_search_text(
          `${(payload.filename as string) ?? ''} ${(payload.category as DocCategory) ?? ''} ${fullText}`,
        );
        const remainingPii: PiiMatch[] = [];
        for (let p = 1; p <= pageCount; p++) {
          const blocks = wasm.wasm_extract_pdf_page_blocks(redactedPdf, p) as OcrBlock[];
          const matches = wasm.wasm_detect_pii(blocks) as PiiMatch[];
          for (const m of matches) remainingPii.push(m);
        }
        self.postMessage(
          {
            id,
            ok: true,
            result: {
              pdfBytes: redactedPdf,
              ocrText: fullText,
              searchFolded,
              remainingPii,
              pageCount,
            },
          } satisfies WorkerResponse,
          { transfer: [redactedPdf.buffer] },
        );
        return;
      }

      case 'extractPageText': {
        const wasm = await getWasm();
        const pdfBytes = new Uint8Array(payload.pdfBuffer as ArrayBuffer);
        const text = wasm.wasm_extract_pdf_page_text(pdfBytes, payload.pageNumber as number);
        self.postMessage({ id, ok: true, result: text } satisfies WorkerResponse);
        return;
      }

      case 'extractPageBlocks': {
        const wasm = await getWasm();
        const pdfBytes = new Uint8Array(payload.pdfBuffer as ArrayBuffer);
        const blocks = wasm.wasm_extract_pdf_page_blocks(
          pdfBytes,
          payload.pageNumber as number,
        ) as OcrBlock[];
        self.postMessage({ id, ok: true, result: blocks } satisfies WorkerResponse);
        return;
      }

      case 'extractPageImages': {
        const wasm = await getWasm();
        const pdfBytes = new Uint8Array(payload.pdfBuffer as ArrayBuffer);
        const imgs = wasm.wasm_extract_pdf_page_images(
          pdfBytes,
          payload.pageNumber as number,
        ) as Uint8Array[];
        const copied = imgs.map((u) => new Uint8Array(u));
        self.postMessage(
          { id, ok: true, result: copied } satisfies WorkerResponse,
          { transfer: copied.map((c) => c.buffer) },
        );
        return;
      }

      case 'getPageCount': {
        const wasm = await getWasm();
        const pdfBytes = new Uint8Array(payload.pdfBuffer as ArrayBuffer);
        const count = wasm.wasm_get_pdf_page_count(pdfBytes);
        self.postMessage({ id, ok: true, result: count } satisfies WorkerResponse);
        return;
      }

      case 'mergePdfs': {
        const wasm = await getWasm();
        const list = (payload.pdfBuffers as ArrayBuffer[]).map((b) => new Uint8Array(b));
        const merged = wasm.wasm_merge_pdfs(list);
        self.postMessage(
          { id, ok: true, result: merged } satisfies WorkerResponse,
          { transfer: [merged.buffer] },
        );
        return;
      }

      case 'rotatePage': {
        const wasm = await getWasm();
        const pdfBytes = new Uint8Array(payload.pdfBuffer as ArrayBuffer);
        const rotated = wasm.wasm_rotate_pdf_page(
          pdfBytes,
          payload.pageNumber as number,
          payload.deltaDegrees as number,
        );
        self.postMessage(
          { id, ok: true, result: rotated } satisfies WorkerResponse,
          { transfer: [rotated.buffer] },
        );
        return;
      }

      case 'detectPii': {
        const wasm = await getWasm();
        const matches = wasm.wasm_detect_pii(payload.blocks as OcrBlock[]) as PiiMatch[];
        self.postMessage({ id, ok: true, result: matches } satisfies WorkerResponse);
        return;
      }

      case 'parseInvoice': {
        const wasm = await getWasm();
        const invoice = wasm.wasm_parse_invoice(payload.ocrText as string) as ParsedInvoice;
        self.postMessage({ id, ok: true, result: invoice } satisfies WorkerResponse);
        return;
      }

      case 'foldSearchText': {
        const wasm = await getWasm();
        const folded = wasm.wasm_fold_search_text(payload.text as string);
        self.postMessage({ id, ok: true, result: folded } satisfies WorkerResponse);
        return;
      }

      case 'exportCsv': {
        const wasm = await getWasm();
        const invoices = (payload.invoices as ParsedInvoice[]).map((inv) => ({
          ...inv,
          currency: (inv.currency ?? 'Unknown') as Currency,
        }));
        const csvBytes = wasm.wasm_export_invoices_csv(invoices);
        self.postMessage(
          { id, ok: true, result: csvBytes } satisfies WorkerResponse,
          { transfer: [csvBytes.buffer] },
        );
        return;
      }

      case 'exportXlsx': {
        const wasm = await getWasm();
        const invoices = (payload.invoices as ParsedInvoice[]).map((inv) => ({
          ...inv,
          currency: (inv.currency ?? 'Unknown') as Currency,
        }));
        const xlsxBytes = wasm.wasm_export_invoices_xlsx(invoices);
        self.postMessage(
          { id, ok: true, result: xlsxBytes } satisfies WorkerResponse,
          { transfer: [xlsxBytes.buffer] },
        );
        return;
      }

      default:
        throw new Error(`Unknown worker action: ${type}`);
    }
  } catch (err) {
    const message = err instanceof Error ? err.message : String(err);
    self.postMessage({ id, ok: false, error: message } satisfies WorkerResponse);
  }
};
