/**
 * RAM Guard & Image Preprocessor
 * Downscales large camera photos (e.g. 12MP iPhone shots) before OCR and PDF encoding
 * to prevent memory spikes / tab crashes on iOS Safari.
 */

export const OCR_MAX_EDGE_PX = 1500;
export const PDF_MAX_EDGE_PX = 2000;
export const THUMB_MAX_EDGE_PX = 360;

export interface PreprocessedPage {
  ocrBlob: Blob;
  ocrWidth: number;
  ocrHeight: number;
  pdfImageBytes: Uint8Array;
  thumbnailBytes: Uint8Array;
  sourceWidth: number;
  sourceHeight: number;
}

function fitWithinMaxEdge(width: number, height: number, maxEdge: number): { width: number; height: number } {
  const longest = Math.max(width, height);
  if (longest <= maxEdge) {
    return { width, height };
  }
  const scale = maxEdge / longest;
  return {
    width: Math.max(1, Math.round(width * scale)),
    height: Math.max(1, Math.round(height * scale)),
  };
}

async function renderScaledBlob(
  bitmap: ImageBitmap,
  targetW: number,
  targetH: number,
  mimeType: string,
  quality?: number,
): Promise<Blob> {
  const canvas = new OffscreenCanvas(targetW, targetH);
  const ctx = canvas.getContext('2d');
  if (!ctx) {
    throw new Error('Could not acquire 2D context on OffscreenCanvas.');
  }
  // Fill pure white background so transparent PNGs never turn black in JPEG encoding.
  ctx.fillStyle = '#ffffff';
  ctx.fillRect(0, 0, targetW, targetH);
  ctx.drawImage(bitmap, 0, 0, targetW, targetH);
  return canvas.convertToBlob({ type: mimeType, quality });
}

export async function preprocessImageForScan(
  rawBytes: ArrayBuffer,
  mimeType = 'image/jpeg',
): Promise<PreprocessedPage> {
  const inputBlob = new Blob([rawBytes], { type: mimeType || 'image/jpeg' });
  let bitmap: ImageBitmap;
  try {
    bitmap = await createImageBitmap(inputBlob, { imageOrientation: 'from-image' });
  } catch {
    bitmap = await createImageBitmap(inputBlob);
  }

  try {
    const sourceWidth = bitmap.width;
    const sourceHeight = bitmap.height;

    const ocrDims = fitWithinMaxEdge(sourceWidth, sourceHeight, OCR_MAX_EDGE_PX);
    const pdfDims = fitWithinMaxEdge(sourceWidth, sourceHeight, PDF_MAX_EDGE_PX);
    const thumbDims = fitWithinMaxEdge(sourceWidth, sourceHeight, THUMB_MAX_EDGE_PX);

    // PNG for OCR copy avoids JPEG ringing artifacts around Vietnamese diacritics.
    const ocrBlob = await renderScaledBlob(bitmap, ocrDims.width, ocrDims.height, 'image/png');
    const pdfBlob = await renderScaledBlob(bitmap, pdfDims.width, pdfDims.height, 'image/jpeg', 0.82);
    const thumbBlob = await renderScaledBlob(bitmap, thumbDims.width, thumbDims.height, 'image/jpeg', 0.72);

    const [pdfBuf, thumbBuf] = await Promise.all([pdfBlob.arrayBuffer(), thumbBlob.arrayBuffer()]);

    return {
      ocrBlob,
      ocrWidth: ocrDims.width,
      ocrHeight: ocrDims.height,
      pdfImageBytes: new Uint8Array(pdfBuf),
      thumbnailBytes: new Uint8Array(thumbBuf),
      sourceWidth,
      sourceHeight,
    };
  } finally {
    bitmap.close();
  }
}
