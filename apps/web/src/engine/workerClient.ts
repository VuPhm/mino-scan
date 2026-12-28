import type {
  DocCategory,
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
import type { WorkerRequest, WorkerResponse } from './scanWorker';

interface PendingCall {
  resolve: (value: unknown) => void;
  reject: (reason?: unknown) => void;
  onProgress?: (progress: ScanProgress) => void;
}

class ScanWorkerClient {
  private worker: Worker | null = null;
  private nextId = 1;
  private pending = new Map<number, PendingCall>();

  private ensureWorker(): Worker {
    if (!this.worker) {
      this.worker = new Worker(new URL('./scanWorker.ts', import.meta.url), {
        type: 'module',
      });
      this.worker.onmessage = (event: MessageEvent<WorkerResponse>) => {
        const msg = event.data;
        const call = this.pending.get(msg.id);
        if (!call) return;
        if (msg.progress) {
          call.onProgress?.(msg.progress);
          return;
        }
        this.pending.delete(msg.id);
        if (msg.ok) {
          call.resolve(msg.result);
        } else {
          call.reject(new Error(msg.error || 'Worker error'));
        }
      };
      this.worker.onerror = (err) => {
        const error = new Error(err.message || 'Web Worker crashed');
        for (const call of this.pending.values()) {
          call.reject(error);
        }
        this.pending.clear();
        this.worker?.terminate();
        this.worker = null;
      };
    }
    return this.worker;
  }

  private call<T>(
    type: WorkerRequest['type'],
    payload: Record<string, unknown>,
    transfer: Transferable[] = [],
    onProgress?: (progress: ScanProgress) => void,
  ): Promise<T> {
    const worker = this.ensureWorker();
    const id = this.nextId++;
    return new Promise<T>((resolve, reject) => {
      this.pending.set(id, {
        resolve: resolve as (v: unknown) => void,
        reject,
        onProgress,
      });
      worker.postMessage({ id, type, payload } satisfies WorkerRequest, transfer);
    });
  }

  detectQuad(imageBuffer: ArrayBuffer, mimeType: string): Promise<DocumentQuad> {
    const copy = imageBuffer.slice(0);
    return this.call<DocumentQuad>(
      'detectQuad',
      { imageBuffer: copy, mimeType },
      [copy],
    );
  }

  previewWarpFilter(
    imageBuffer: ArrayBuffer,
    mimeType: string,
    corners: [QuadPoint, QuadPoint, QuadPoint, QuadPoint],
    filterMode: ScanFilterMode,
    maxEdgePx = 1100,
  ): Promise<Uint8Array> {
    const copy = imageBuffer.slice(0);
    return this.call<Uint8Array>(
      'previewWarpFilter',
      { imageBuffer: copy, mimeType, corners, filterMode, maxEdgePx },
      [copy],
    );
  }

  scanPages(
    pages: ScanPageInputConfig[],
    onProgress?: (progress: ScanProgress) => void,
    fallbackDate?: string,
    pdfOptions?: Partial<PdfBuildOptions>,
  ): Promise<ProcessedScanResult> {
    const clonedPages: ScanPageInputConfig[] = pages.map((p) => ({
      ...p,
      buffer: p.buffer.slice(0),
      corners: p.corners.map((c) => ({ x: c.x, y: c.y })) as [
        QuadPoint,
        QuadPoint,
        QuadPoint,
        QuadPoint,
      ],
    }));
    return this.call<ProcessedScanResult>(
      'scanPages',
      { pages: clonedPages, fallbackDate, pdfOptions },
      clonedPages.map((p) => p.buffer),
      onProgress,
    );
  }

  scanImage(
    imageBuffer: ArrayBuffer,
    mimeType: string,
    onProgress?: (progress: ScanProgress) => void,
    fallbackDate?: string,
    pdfOptions?: Partial<PdfBuildOptions>,
  ): Promise<ProcessedScanResult> {
    const copy = imageBuffer.slice(0);
    return this.call<ProcessedScanResult>(
      'scanImage',
      { imageBuffer: copy, mimeType, fallbackDate, pdfOptions },
      [copy],
      onProgress,
    );
  }

  scanAppendPage(
    existingPdf: Uint8Array,
    imageBuffer: ArrayBuffer,
    mimeType: string,
    onProgress?: (progress: ScanProgress) => void,
  ): Promise<{ pdfBytes: Uint8Array; pageCount: number; appendedOcrText: string }> {
    const pdfCopy = existingPdf.slice().buffer;
    const imgCopy = imageBuffer.slice(0);
    return this.call(
      'scanAppendPage',
      { existingPdf: pdfCopy, imageBuffer: imgCopy, mimeType },
      [pdfCopy, imgCopy],
      onProgress,
    );
  }

  redactPdf(
    pdfBytes: Uint8Array,
    redactions: PageRedaction[],
    filename: string,
    category: DocCategory,
  ): Promise<{
    pdfBytes: Uint8Array;
    ocrText: string;
    searchFolded: string;
    remainingPii: PiiMatch[];
    pageCount: number;
  }> {
    const pdfCopy = pdfBytes.slice().buffer;
    return this.call(
      'redactPdf',
      { pdfBuffer: pdfCopy, redactions, filename, category },
      [pdfCopy],
    );
  }

  extractPageText(pdfBytes: Uint8Array, pageNumber: number): Promise<string> {
    const pdfCopy = pdfBytes.slice().buffer;
    return this.call('extractPageText', { pdfBuffer: pdfCopy, pageNumber }, [pdfCopy]);
  }

  extractPageBlocks(pdfBytes: Uint8Array, pageNumber: number): Promise<OcrBlock[]> {
    const pdfCopy = pdfBytes.slice().buffer;
    return this.call('extractPageBlocks', { pdfBuffer: pdfCopy, pageNumber }, [pdfCopy]);
  }

  extractPageImages(pdfBytes: Uint8Array, pageNumber: number): Promise<Uint8Array[]> {
    const pdfCopy = pdfBytes.slice().buffer;
    return this.call('extractPageImages', { pdfBuffer: pdfCopy, pageNumber }, [pdfCopy]);
  }

  getPageCount(pdfBytes: Uint8Array): Promise<number> {
    const pdfCopy = pdfBytes.slice().buffer;
    return this.call('getPageCount', { pdfBuffer: pdfCopy }, [pdfCopy]);
  }

  rotatePage(pdfBytes: Uint8Array, pageNumber: number, deltaDegrees: number): Promise<Uint8Array> {
    const pdfCopy = pdfBytes.slice().buffer;
    return this.call('rotatePage', { pdfBuffer: pdfCopy, pageNumber, deltaDegrees }, [pdfCopy]);
  }

  detectPii(blocks: OcrBlock[]): Promise<PiiMatch[]> {
    return this.call('detectPii', { blocks });
  }

  parseInvoice(ocrText: string): Promise<ParsedInvoice> {
    return this.call('parseInvoice', { ocrText });
  }

  foldSearchText(text: string): Promise<string> {
    return this.call('foldSearchText', { text });
  }

  exportCsv(invoices: ParsedInvoice[]): Promise<Uint8Array> {
    return this.call('exportCsv', { invoices });
  }

  exportXlsx(invoices: ParsedInvoice[]): Promise<Uint8Array> {
    return this.call('exportXlsx', { invoices });
  }
}

export const scanWorkerClient = new ScanWorkerClient();
