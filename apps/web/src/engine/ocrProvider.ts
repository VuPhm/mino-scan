import type { OcrBlock } from './types';

export interface OcrProgressEvent {
  status: string;
  progress: number;
  isFirstLoad: boolean;
}

export interface OcrResult {
  blocks: OcrBlock[];
  fullText: string;
}

/**
 * Clean provider interface so Tesseract.js can be swapped or complemented with
 * ONNX/PaddleOCR or BYOK VLM without touching UI or Rust Wasm code.
 */
export interface OcrProvider {
  readonly id: string;
  recognize(
    imageBlob: Blob,
    imageWidth: number,
    imageHeight: number,
    onProgress?: (event: OcrProgressEvent) => void,
  ): Promise<OcrResult>;
  dispose(): Promise<void>;
}

interface TessBBox {
  x0: number;
  y0: number;
  x1: number;
  y1: number;
}

interface TessLine {
  text: string;
  bbox?: TessBBox;
}

interface TessParagraph {
  lines?: TessLine[];
}

interface TessBlock {
  paragraphs?: TessParagraph[];
}

interface TessRecognizeData {
  text?: string;
  lines?: TessLine[];
  blocks?: TessBlock[];
}

interface TessWorkerLike {
  recognize(
    image: Blob,
    options?: Record<string, unknown>,
    output?: Record<string, boolean>,
  ): Promise<{ data: TessRecognizeData }>;
  terminate(): Promise<unknown>;
}

function normalizeBBox(bbox: TessBBox | undefined, width: number, height: number) {
  if (!bbox || width <= 0 || height <= 0) {
    return null;
  }
  const x = Math.max(0, Math.min(1, bbox.x0 / width));
  const y = Math.max(0, Math.min(1, bbox.y0 / height));
  const w = Math.max(0, Math.min(1 - x, (bbox.x1 - bbox.x0) / width));
  const h = Math.max(0, Math.min(1 - y, (bbox.y1 - bbox.y0) / height));
  if (w <= 0 || h <= 0) {
    return null;
  }
  return { x, y, width: w, height: h };
}

function extractLinesFromData(data: TessRecognizeData): TessLine[] {
  const fromBlocks: TessLine[] = [];
  if (Array.isArray(data.blocks)) {
    for (const block of data.blocks) {
      if (!Array.isArray(block.paragraphs)) continue;
      for (const paragraph of block.paragraphs) {
        if (!Array.isArray(paragraph.lines)) continue;
        for (const line of paragraph.lines) {
          if (line && typeof line.text === 'string' && line.text.trim().length > 0) {
            fromBlocks.push(line);
          }
        }
      }
    }
  }
  if (fromBlocks.length > 0) {
    return fromBlocks;
  }
  if (Array.isArray(data.lines)) {
    return data.lines.filter((l) => l && typeof l.text === 'string' && l.text.trim().length > 0);
  }
  return [];
}

/**
 * Lazy-loaded Tesseract.js provider for Vietnamese + English (`vie+eng`).
 * Only downloads the OCR engine & traineddata when the user scans the first document.
 */
export class TesseractOcrProvider implements OcrProvider {
  readonly id = 'tesseract-vie-eng';
  private workerPromise: Promise<TessWorkerLike> | null = null;
  private isInitialized = false;
  private activeProgressCb: ((event: OcrProgressEvent) => void) | null = null;

  private async ensureWorker(): Promise<TessWorkerLike> {
    if (this.workerPromise) {
      return this.workerPromise;
    }

    const firstLoad = !this.isInitialized;
    this.workerPromise = (async () => {
      const { createWorker } = await import('tesseract.js');
      const worker = await createWorker('vie+eng', 1, {
        logger: (m: { status?: string; progress?: number }) => {
          if (this.activeProgressCb) {
            this.activeProgressCb({
              status: m.status ?? 'loading',
              progress: typeof m.progress === 'number' ? m.progress : 0,
              isFirstLoad: !this.isInitialized,
            });
          }
        },
      });
      this.isInitialized = true;
      if (firstLoad && this.activeProgressCb) {
        this.activeProgressCb({ status: 'ready', progress: 1, isFirstLoad: false });
      }
      return worker as unknown as TessWorkerLike;
    })();

    try {
      return await this.workerPromise;
    } catch (err) {
      this.workerPromise = null;
      throw err;
    }
  }

  async recognize(
    imageBlob: Blob,
    imageWidth: number,
    imageHeight: number,
    onProgress?: (event: OcrProgressEvent) => void,
  ): Promise<OcrResult> {
    this.activeProgressCb = onProgress ?? null;
    try {
      const worker = await this.ensureWorker();
      const result = await worker.recognize(
        imageBlob,
        {},
        { blocks: true, text: true },
      );

      const data = result.data ?? {};
      const lines = extractLinesFromData(data);
      const blocks: OcrBlock[] = lines
        .map((line) => {
          const text = line.text.replace(/\s+/g, ' ').trim();
          return {
            text,
            bbox: normalizeBBox(line.bbox, imageWidth, imageHeight),
          };
        })
        .filter((b) => b.text.length > 0);

      const fallbackText = (data.text ?? '').trim();
      const fullText = blocks.length > 0 ? blocks.map((b) => b.text).join('\n') : fallbackText;

      return { blocks, fullText };
    } finally {
      this.activeProgressCb = null;
    }
  }

  async dispose(): Promise<void> {
    if (this.workerPromise) {
      const worker = await this.workerPromise;
      await worker.terminate();
      this.workerPromise = null;
      this.isInitialized = false;
    }
  }
}
