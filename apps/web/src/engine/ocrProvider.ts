import type { OcrBlock } from './types';

export interface OcrProgressEvent {
  status: string;
  progress: number;
  isFirstLoad: boolean;
}

export interface OcrResult {
  /** Phrase / table-column level blocks for precise selectable text layers & PDF text positioning. */
  blocks: OcrBlock[];
  /** Line-level blocks for `core-intel` classification, invoice parsing & PII context detection. */
  lineBlocks: OcrBlock[];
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

interface TessWord {
  text: string;
  bbox?: TessBBox;
}

interface TessLine {
  text: string;
  bbox?: TessBBox;
  words?: TessWord[];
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
 * Splits a visual line into phrase/column-level OCR blocks when the horizontal gap
 * between two consecutive words exceeds `1.6 * lineHeight`.
 */
function splitLineIntoPhraseBlocks(
  line: TessLine,
  imageWidth: number,
  imageHeight: number,
): OcrBlock[] {
  const lineText = line.text.replace(/\s+/g, ' ').trim();
  if (!lineText) return [];

  const lineNormBBox = normalizeBBox(line.bbox, imageWidth, imageHeight);
  const words = Array.isArray(line.words)
    ? line.words.filter((w) => w && typeof w.text === 'string' && w.text.trim().length > 0)
    : [];

  if (words.length === 0 || words.some((w) => !w.bbox)) {
    return [{ text: lineText, bbox: lineNormBBox }];
  }

  const wordHeights = words
    .map((w) => Math.max(1, (w.bbox!.y1 - w.bbox!.y0)))
    .sort((a, b) => a - b);
  const medianWordH = wordHeights[Math.floor(wordHeights.length / 2)] ?? 12;
  const lineHeightPx = line.bbox ? Math.max(1, line.bbox.y1 - line.bbox.y0) : medianWordH;
  const gapThresholdPx = 1.6 * lineHeightPx;

  const phrases: OcrBlock[] = [];
  let curTexts: string[] = [];
  let curBox: TessBBox | null = null;
  let prevBox: TessBBox | null = null;

  const flush = () => {
    if (curTexts.length === 0) return;
    phrases.push({
      text: curTexts.join(' ').replace(/\s+/g, ' ').trim(),
      bbox: curBox ? normalizeBBox(curBox, imageWidth, imageHeight) : lineNormBBox,
    });
    curTexts = [];
    curBox = null;
  };

  for (const w of words) {
    const wb = w.bbox!;
    const wt = w.text.replace(/\s+/g, ' ').trim();
    if (!wt) continue;

    if (prevBox && wb.x0 - prevBox.x1 > gapThresholdPx) {
      flush();
    }
    curTexts.push(wt);
    curBox = curBox
      ? {
          x0: Math.min(curBox.x0, wb.x0),
          y0: Math.min(curBox.y0, wb.y0),
          x1: Math.max(curBox.x1, wb.x1),
          y1: Math.max(curBox.y1, wb.y1),
        }
      : { ...wb };
    prevBox = wb;
  }
  flush();

  return phrases.length > 0 ? phrases : [{ text: lineText, bbox: lineNormBBox }];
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

      const lineBlocks: OcrBlock[] = [];
      const phraseBlocks: OcrBlock[] = [];

      for (const line of lines) {
        const text = line.text.replace(/\s+/g, ' ').trim();
        if (!text) continue;
        lineBlocks.push({
          text,
          bbox: normalizeBBox(line.bbox, imageWidth, imageHeight),
        });
        for (const phrase of splitLineIntoPhraseBlocks(line, imageWidth, imageHeight)) {
          phraseBlocks.push(phrase);
        }
      }

      const fallbackText = (data.text ?? '').trim();
      const fullText =
        lineBlocks.length > 0 ? lineBlocks.map((b) => b.text).join('\n') : fallbackText;

      return { blocks: phraseBlocks, lineBlocks, fullText };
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
