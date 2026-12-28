/**
 * RAM Guard & Image Preprocessor
 * Downscales large camera photos (e.g. 12MP iPhone shots) before OCR and PDF encoding
 * to prevent memory spikes / tab crashes on iOS Safari.
 */

export const OCR_MAX_EDGE_PX = 1600;
export const PDF_MAX_EDGE_PX = 2200;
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
  if (longest <= maxEdge || maxEdge <= 0) {
    return { width, height };
  }
  const scale = maxEdge / longest;
  return {
    width: Math.max(1, Math.round(width * scale)),
    height: Math.max(1, Math.round(height * scale)),
  };
}

async function decodeBitmapUpright(rawBytes: ArrayBuffer | Uint8Array, mimeType: string): Promise<ImageBitmap> {
  const buf = rawBytes instanceof Uint8Array ? new Uint8Array(rawBytes) : rawBytes;
  const inputBlob = new Blob([buf], { type: mimeType || 'image/jpeg' });
  try {
    return await createImageBitmap(inputBlob, { imageOrientation: 'from-image' });
  } catch {
    return await createImageBitmap(inputBlob);
  }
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

/**
 * Decodes an image with EXIF orientation baked upright and downscales to `maxEdgePx`.
 */
export async function normalizeImageOrientation(
  rawBytes: ArrayBuffer,
  mimeType = 'image/jpeg',
  maxEdgePx = 2200,
  outMime = 'image/jpeg',
  quality = 0.88,
): Promise<{ bytes: Uint8Array; width: number; height: number }> {
  const bitmap = await decodeBitmapUpright(rawBytes, mimeType);
  try {
    const dims = fitWithinMaxEdge(bitmap.width, bitmap.height, maxEdgePx);
    const blob = await renderScaledBlob(bitmap, dims.width, dims.height, outMime, quality);
    const ab = await blob.arrayBuffer();
    return { bytes: new Uint8Array(ab), width: dims.width, height: dims.height };
  } finally {
    bitmap.close();
  }
}

/**
 * Builds an OCR-optimized PNG copy (`<= 1600px`) and a thumbnail JPEG (`<= 360px`)
 * from an already-warped and shadow-cleaned JPEG page image.
 */
export async function makeOcrAndThumbFromCleanJpeg(
  cleanJpegBytes: Uint8Array,
): Promise<{
  ocrBlob: Blob;
  ocrWidth: number;
  ocrHeight: number;
  thumbnailBytes: Uint8Array;
}> {
  const bitmap = await decodeBitmapUpright(cleanJpegBytes, 'image/jpeg');
  try {
    const ocrDims = fitWithinMaxEdge(bitmap.width, bitmap.height, OCR_MAX_EDGE_PX);
    const thumbDims = fitWithinMaxEdge(bitmap.width, bitmap.height, THUMB_MAX_EDGE_PX);

    // PNG for OCR copy avoids JPEG ringing artifacts around Vietnamese diacritics.
    const ocrBlob = await renderScaledBlob(bitmap, ocrDims.width, ocrDims.height, 'image/png');
    const thumbBlob = await renderScaledBlob(bitmap, thumbDims.width, thumbDims.height, 'image/jpeg', 0.72);
    const thumbBuf = await thumbBlob.arrayBuffer();

    return {
      ocrBlob,
      ocrWidth: ocrDims.width,
      ocrHeight: ocrDims.height,
      thumbnailBytes: new Uint8Array(thumbBuf),
    };
  } finally {
    bitmap.close();
  }
}

export async function preprocessImageForScan(
  rawBytes: ArrayBuffer,
  mimeType = 'image/jpeg',
): Promise<PreprocessedPage> {
  const bitmap = await decodeBitmapUpright(rawBytes, mimeType);

  try {
    const sourceWidth = bitmap.width;
    const sourceHeight = bitmap.height;

    const ocrDims = fitWithinMaxEdge(sourceWidth, sourceHeight, OCR_MAX_EDGE_PX);
    const pdfDims = fitWithinMaxEdge(sourceWidth, sourceHeight, PDF_MAX_EDGE_PX);
    const thumbDims = fitWithinMaxEdge(sourceWidth, sourceHeight, THUMB_MAX_EDGE_PX);

    const ocrBlob = await renderScaledBlob(bitmap, ocrDims.width, ocrDims.height, 'image/png');
    const pdfBlob = await renderScaledBlob(bitmap, pdfDims.width, pdfDims.height, 'image/jpeg', 0.84);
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
