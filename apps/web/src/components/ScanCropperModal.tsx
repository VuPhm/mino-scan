import React, { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import {
  Check,
  ChevronLeft,
  ChevronRight,
  Crop,
  Eye,
  Loader2,
  Maximize2,
  Plus,
  RotateCw,
  ScanLine,
  Sparkles,
  Trash2,
  X,
} from 'lucide-react';
import type { AppLang, QuadPoint, ScanFilterMode, ScanPageInputConfig } from '../engine/types';
import { scanWorkerClient } from '../engine/workerClient';
import { TEXT } from '../i18n';

interface CropperPageState {
  id: string;
  buffer: ArrayBuffer;
  mimeType: string;
  previewUrl: string;
  width: number;
  height: number;
  corners: [QuadPoint, QuadPoint, QuadPoint, QuadPoint];
  confidence: number;
  detecting: boolean;
  filterMode: ScanFilterMode;
}

const FULL_FRAME: [QuadPoint, QuadPoint, QuadPoint, QuadPoint] = [
  { x: 0, y: 0 },
  { x: 1, y: 0 },
  { x: 1, y: 1 },
  { x: 0, y: 1 },
];

const LOUPE_SIZE = 112;
const MAX_PREP_EDGE = 2200;

function orderCorners(pts: [QuadPoint, QuadPoint, QuadPoint, QuadPoint]): [QuadPoint, QuadPoint, QuadPoint, QuadPoint] {
  let minSum = 0;
  let maxSum = 0;
  for (let i = 1; i < 4; i++) {
    if (pts[i].x + pts[i].y < pts[minSum].x + pts[minSum].y) minSum = i;
    if (pts[i].x + pts[i].y > pts[maxSum].x + pts[maxSum].y) maxSum = i;
  }
  const rest = pts.filter((_, i) => i !== minSum && i !== maxSum);
  if (rest.length !== 2) return pts;
  const [tr, bl] = rest[0].y - rest[0].x <= rest[1].y - rest[1].x ? [rest[0], rest[1]] : [rest[1], rest[0]];
  return [pts[minSum], tr, pts[maxSum], bl];
}

async function decodeFileUpright(file: File): Promise<{
  buffer: ArrayBuffer;
  previewUrl: string;
  width: number;
  height: number;
}> {
  let bitmap: ImageBitmap;
  try {
    bitmap = await createImageBitmap(file, { imageOrientation: 'from-image' });
  } catch {
    bitmap = await createImageBitmap(file);
  }
  try {
    const longest = Math.max(bitmap.width, bitmap.height);
    const scale = longest > MAX_PREP_EDGE ? MAX_PREP_EDGE / longest : 1;
    const w = Math.max(1, Math.round(bitmap.width * scale));
    const h = Math.max(1, Math.round(bitmap.height * scale));
    const canvas = document.createElement('canvas');
    canvas.width = w;
    canvas.height = h;
    const ctx = canvas.getContext('2d');
    if (!ctx) throw new Error('Canvas 2D context unavailable');
    ctx.fillStyle = '#ffffff';
    ctx.fillRect(0, 0, w, h);
    ctx.drawImage(bitmap, 0, 0, w, h);

    const blob = await new Promise<Blob>((resolve, reject) => {
      canvas.toBlob(
        (b) => (b ? resolve(b) : reject(new Error('Failed to encode upright image'))),
        'image/jpeg',
        0.9,
      );
    });
    const buffer = await blob.arrayBuffer();
    const previewUrl = URL.createObjectURL(blob);
    return { buffer, previewUrl, width: w, height: h };
  } finally {
    bitmap.close();
  }
}

async function rotateBufferCw90(buffer: ArrayBuffer): Promise<{
  buffer: ArrayBuffer;
  previewUrl: string;
  width: number;
  height: number;
}> {
  const blob = new Blob([buffer], { type: 'image/jpeg' });
  const bitmap = await createImageBitmap(blob);
  try {
    const w = bitmap.height;
    const h = bitmap.width;
    const canvas = document.createElement('canvas');
    canvas.width = w;
    canvas.height = h;
    const ctx = canvas.getContext('2d');
    if (!ctx) throw new Error('Canvas 2D context unavailable');
    ctx.translate(w, 0);
    ctx.rotate(Math.PI / 2);
    ctx.drawImage(bitmap, 0, 0);

    const outBlob = await new Promise<Blob>((resolve, reject) => {
      canvas.toBlob(
        (b) => (b ? resolve(b) : reject(new Error('Failed to rotate image'))),
        'image/jpeg',
        0.9,
      );
    });
    return {
      buffer: await outBlob.arrayBuffer(),
      previewUrl: URL.createObjectURL(outBlob),
      width: w,
      height: h,
    };
  } finally {
    bitmap.close();
  }
}

interface ScanCropperModalProps {
  lang: AppLang;
  files: File[];
  onCancel: () => void;
  onConfirm: (pages: ScanPageInputConfig[]) => void;
}

export const ScanCropperModal: React.FC<ScanCropperModalProps> = ({
  lang,
  files,
  onCancel,
  onConfirm,
}) => {
  const t = TEXT[lang];
  const [pages, setPages] = useState<CropperPageState[]>([]);
  const [activeIndex, setActiveIndex] = useState(0);
  const [activeTab, setActiveTab] = useState<'crop' | 'preview'>('crop');
  const [preparing, setPreparing] = useState(true);
  const [rotating, setRotating] = useState(false);

  const [previewUrl, setPreviewUrl] = useState<string | null>(null);
  const [previewLoading, setPreviewLoading] = useState(false);
  const [previewError, setPreviewError] = useState<string | null>(null);

  // Dragging & Magnifier Loupe state
  const [draggingCorner, setDraggingCorner] = useState<number | null>(null);
  const [loupeScreenPos, setLoupeScreenPos] = useState<{ x: number; y: number } | null>(null);

  const stageRef = useRef<HTMLDivElement | null>(null);
  const imgRef = useRef<HTMLImageElement | null>(null);
  const loupeCanvasRef = useRef<HTMLCanvasElement | null>(null);
  const addMoreRef = useRef<HTMLInputElement | null>(null);
  const pagesRef = useRef<CropperPageState[]>([]);
  pagesRef.current = pages;

  const activePage = pages[activeIndex] ?? null;

  const detectAndUpdateQuad = useCallback(async (pageId: string, buffer: ArrayBuffer) => {
    try {
      const quad = await scanWorkerClient.detectQuad(buffer, 'image/jpeg');
      setPages((prev) =>
        prev.map((p) =>
          p.id === pageId
            ? {
                ...p,
                corners: [
                  quad.top_left,
                  quad.top_right,
                  quad.bottom_right,
                  quad.bottom_left,
                ],
                confidence: quad.confidence,
                detecting: false,
              }
            : p,
        ),
      );
    } catch {
      setPages((prev) =>
        prev.map((p) =>
          p.id === pageId
            ? { ...p, corners: FULL_FRAME.map((c) => ({ ...c })) as CropperPageState['corners'], confidence: 0, detecting: false }
            : p,
        ),
      );
    }
  }, []);

  const ingestFiles = useCallback(
    async (newFiles: File[], append: boolean) => {
      if (!append) setPreparing(true);
      const created: CropperPageState[] = [];
      for (let i = 0; i < newFiles.length; i++) {
        const file = newFiles[i];
        try {
          const upright = await decodeFileUpright(file);
          created.push({
            id: `${Date.now()}-${i}-${Math.random().toString(36).slice(2, 8)}`,
            buffer: upright.buffer,
            mimeType: 'image/jpeg',
            previewUrl: upright.previewUrl,
            width: upright.width,
            height: upright.height,
            corners: FULL_FRAME.map((c) => ({ ...c })) as CropperPageState['corners'],
            confidence: 0,
            detecting: true,
            filterMode: 'magic_color',
          });
        } catch {
          // Skip unreadable image
        }
      }
      if (created.length > 0) {
        setPages((prev) => (append ? [...prev, ...created] : created));
        if (!append) setActiveIndex(0);
        created.forEach((p) => {
          void detectAndUpdateQuad(p.id, p.buffer);
        });
      }
      setPreparing(false);
    },
    [detectAndUpdateQuad],
  );

  useEffect(() => {
    void ingestFiles(files, false);
    return () => {
      for (const p of pagesRef.current) {
        URL.revokeObjectURL(p.previewUrl);
      }
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Load warped & filtered preview when switching to Preview tab or changing filter/page
  useEffect(() => {
    if (activeTab !== 'preview' || !activePage) return;
    let cancelled = false;
    let localUrl: string | null = null;
    setPreviewLoading(true);
    setPreviewError(null);

    scanWorkerClient
      .previewWarpFilter(
        activePage.buffer,
        activePage.mimeType,
        activePage.corners,
        activePage.filterMode,
        1100,
      )
      .then((jpegBytes) => {
        if (cancelled) return;
        localUrl = URL.createObjectURL(new Blob([new Uint8Array(jpegBytes)], { type: 'image/jpeg' }));
        setPreviewUrl((prev) => {
          if (prev) URL.revokeObjectURL(prev);
          return localUrl;
        });
      })
      .catch((err) => {
        if (!cancelled) {
          setPreviewError(err instanceof Error ? err.message : String(err));
        }
      })
      .finally(() => {
        if (!cancelled) setPreviewLoading(false);
      });

    return () => {
      cancelled = true;
    };
  }, [
    activeTab,
    activePage?.id,
    activePage?.buffer,
    activePage?.filterMode,
    activePage?.corners,
  ]);

  useEffect(() => {
    return () => {
      if (previewUrl) URL.revokeObjectURL(previewUrl);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Draw Magnifier Loupe when dragging a corner
  useLayoutEffect(() => {
    if (draggingCorner === null || !activePage || !imgRef.current || !loupeCanvasRef.current) {
      return;
    }
    const img = imgRef.current;
    const canvas = loupeCanvasRef.current;
    const ctx = canvas.getContext('2d');
    if (!ctx || !img.complete || img.naturalWidth === 0) return;

    const pt = activePage.corners[draggingCorner];
    const size = LOUPE_SIZE;
    const scale = canvas.width / size;
    ctx.setTransform(scale, 0, 0, scale, 0, 0);
    const zoom = 2.5;
    const natW = img.naturalWidth;
    const natH = img.naturalHeight;
    const renderedW = img.clientWidth || natW;
    const renderedH = img.clientHeight || natH;

    // Source region size in natural pixels corresponding to `size / zoom` CSS px
    const srcW = (size / zoom) * (natW / renderedW);
    const srcH = (size / zoom) * (natH / renderedH);
    const cx = pt.x * natW;
    const cy = pt.y * natH;

    ctx.fillStyle = '#0f172a';
    ctx.fillRect(0, 0, size, size);
    ctx.drawImage(
      img,
      cx - srcW / 2,
      cy - srcH / 2,
      srcW,
      srcH,
      0,
      0,
      size,
      size,
    );

    // Crosshair reticle
    ctx.strokeStyle = '#6366f1';
    ctx.lineWidth = 2;
    ctx.beginPath();
    ctx.moveTo(size / 2 - 14, size / 2);
    ctx.lineTo(size / 2 + 14, size / 2);
    ctx.moveTo(size / 2, size / 2 - 14);
    ctx.lineTo(size / 2, size / 2 + 14);
    ctx.stroke();

    ctx.beginPath();
    ctx.arc(size / 2, size / 2, 4, 0, Math.PI * 2);
    ctx.strokeStyle = '#ffffff';
    ctx.lineWidth = 1.5;
    ctx.stroke();
  }, [draggingCorner, activePage]);

  const updateCornerFromPointer = (cornerIdx: number, clientX: number, clientY: number) => {
    const stage = stageRef.current;
    if (!stage || !activePage) return;
    const rect = stage.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return;

    const nx = Math.max(0, Math.min(1, (clientX - rect.left) / rect.width));
    const ny = Math.max(0, Math.min(1, (clientY - rect.top) / rect.height));

    setPages((prev) =>
      prev.map((p, idx) => {
        if (idx !== activeIndex) return p;
        const nextCorners = [...p.corners] as CropperPageState['corners'];
        nextCorners[cornerIdx] = { x: nx, y: ny };
        return { ...p, corners: nextCorners };
      }),
    );

    const offset = 96;
    const fitsAbove = clientY - offset >= LOUPE_SIZE / 2 + 8;
    setLoupeScreenPos({ x: clientX, y: clientY + (fitsAbove ? -offset : offset) });
  };

  const handleCornerPointerDown = (e: React.PointerEvent<HTMLDivElement>, cornerIdx: number) => {
    e.stopPropagation();
    e.preventDefault();
    e.currentTarget.setPointerCapture(e.pointerId);
    setDraggingCorner(cornerIdx);
    updateCornerFromPointer(cornerIdx, e.clientX, e.clientY);
  };

  const handleCornerPointerMove = (e: React.PointerEvent<HTMLDivElement>, cornerIdx: number) => {
    if (draggingCorner !== cornerIdx) return;
    e.stopPropagation();
    e.preventDefault();
    updateCornerFromPointer(cornerIdx, e.clientX, e.clientY);
  };

  const handleCornerPointerUp = (e: React.PointerEvent<HTMLDivElement>) => {
    e.stopPropagation();
    setDraggingCorner(null);
    setLoupeScreenPos(null);
  };

  const handleFullFrame = () => {
    if (!activePage) return;
    setPages((prev) =>
      prev.map((p, idx) =>
        idx === activeIndex
          ? { ...p, corners: FULL_FRAME.map((c) => ({ ...c })) as CropperPageState['corners'] }
          : p,
      ),
    );
  };

  const handleAutoDetect = () => {
    if (!activePage) return;
    setPages((prev) =>
      prev.map((p, idx) => (idx === activeIndex ? { ...p, detecting: true } : p)),
    );
    void detectAndUpdateQuad(activePage.id, activePage.buffer);
  };

  const handleRotateActive = async () => {
    if (!activePage || rotating) return;
    setRotating(true);
    try {
      const rotated = await rotateBufferCw90(activePage.buffer);
      const oldUrl = activePage.previewUrl;
      const rotatedCorners = orderCorners(
        activePage.corners.map((c) => ({ x: 1 - c.y, y: c.x })) as CropperPageState['corners'],
      );
      setPages((prev) =>
        prev.map((p, idx) =>
          idx === activeIndex
            ? {
                ...p,
                buffer: rotated.buffer,
                previewUrl: rotated.previewUrl,
                width: rotated.width,
                height: rotated.height,
                corners: rotatedCorners,
              }
            : p,
        ),
      );
      URL.revokeObjectURL(oldUrl);
    } finally {
      setRotating(false);
    }
  };

  const handleSetFilter = (mode: ScanFilterMode) => {
    setPages((prev) =>
      prev.map((p, idx) => (idx === activeIndex ? { ...p, filterMode: mode } : p)),
    );
  };

  const handleRemovePage = (idx: number) => {
    const target = pages[idx];
    if (target) URL.revokeObjectURL(target.previewUrl);
    const next = pages.filter((_, i) => i !== idx);
    if (next.length === 0) {
      onCancel();
      return;
    }
    setPages(next);
    setActiveIndex(Math.min(activeIndex, next.length - 1));
  };

  const handleConfirm = () => {
    if (pages.length === 0) return;
    const payload: ScanPageInputConfig[] = pages.map((p) => ({
      buffer: p.buffer.slice(0),
      mimeType: p.mimeType,
      corners: orderCorners(p.corners),
      filterMode: p.filterMode,
    }));
    onConfirm(payload);
  };

  const corners = activePage?.corners ?? FULL_FRAME;
  const polyPointsAttr = corners.map((c) => `${c.x * 100},${c.y * 100}`).join(' ');
  const anyDetecting = pages.some((p) => p.detecting);

  return (
    <div
      className="fixed inset-0 z-50 flex h-[100dvh] flex-col overflow-hidden bg-slate-950 text-white pt-safe pb-safe"
      data-testid="scan-cropper-modal"
    >
      {/* Top Bar */}
      <div className="flex shrink-0 items-center justify-between gap-2 border-b border-white/10 px-4 py-3">
        <button
          onClick={onCancel}
          className="inline-flex h-9 w-9 items-center justify-center rounded-xl bg-white/10 text-slate-200 hover:bg-white/20"
          aria-label="Cancel"
        >
          <X className="h-5 w-5" />
        </button>

        <div className="text-center">
          <div className="text-sm font-semibold">{t.cropTitle}</div>
          {pages.length > 1 && (
            <div className="text-[11px] text-slate-400">
              {t.pagesLabel(activeIndex + 1, pages.length)}
            </div>
          )}
        </div>

        <button
          onClick={() => addMoreRef.current?.click()}
          className="inline-flex h-9 items-center gap-1 rounded-xl bg-white/10 px-2.5 text-xs font-medium text-slate-200 hover:bg-white/20"
          title={t.addMorePhotos}
        >
          <Plus className="h-4 w-4" />
          <span className="hidden sm:inline">{t.addMorePhotos}</span>
        </button>
        <input
          ref={addMoreRef}
          type="file"
          accept="image/*"
          multiple
          className="hidden"
          onChange={(e) => {
            if (e.target.files?.length) {
              void ingestFiles(Array.from(e.target.files), true);
            }
            e.target.value = '';
          }}
        />
      </div>

      {/* Mode Tabs */}
      <div className="flex shrink-0 items-center justify-center gap-2 border-b border-white/10 px-4 py-2.5">
        <button
          onClick={() => setActiveTab('crop')}
          data-testid="cropper-tab-crop"
          className={`inline-flex items-center gap-1.5 rounded-xl px-3.5 py-2 text-xs font-semibold transition ${
            activeTab === 'crop'
              ? 'bg-indigo-600 text-white shadow-sm'
              : 'bg-white/10 text-slate-300 hover:bg-white/15'
          }`}
        >
          <Crop className="h-3.5 w-3.5" />
          {t.cropTab}
        </button>
        <button
          onClick={() => setActiveTab('preview')}
          data-testid="cropper-tab-preview"
          className={`inline-flex items-center gap-1.5 rounded-xl px-3.5 py-2 text-xs font-semibold transition ${
            activeTab === 'preview'
              ? 'bg-indigo-600 text-white shadow-sm'
              : 'bg-white/10 text-slate-300 hover:bg-white/15'
          }`}
        >
          <Eye className="h-3.5 w-3.5" />
          {t.previewTab}
        </button>
      </div>

      {/* Multi-page Queue Strip */}
      {pages.length > 1 && (
        <div className="flex shrink-0 items-center gap-2 overflow-x-auto border-b border-white/10 bg-slate-900/60 px-4 py-2">
          <button
            onClick={() => setActiveIndex((i) => Math.max(0, i - 1))}
            disabled={activeIndex === 0}
            className="rounded-lg bg-white/10 p-1.5 text-slate-200 disabled:opacity-30"
          >
            <ChevronLeft className="h-4 w-4" />
          </button>
          {pages.map((p, idx) => (
            <div key={p.id} className="relative flex shrink-0 items-center">
              <button
                onClick={() => setActiveIndex(idx)}
                className={`rounded-lg px-2.5 py-1 text-xs font-medium ${
                  idx === activeIndex
                    ? 'bg-indigo-600 text-white'
                    : 'bg-white/10 text-slate-300 hover:bg-white/20'
                }`}
              >
                {idx + 1}
              </button>
              <button
                onClick={() => handleRemovePage(idx)}
                className="ml-0.5 rounded p-0.5 text-slate-400 hover:text-rose-400"
                aria-label="Remove page"
              >
                <Trash2 className="h-3 w-3" />
              </button>
            </div>
          ))}
          <button
            onClick={() => setActiveIndex((i) => Math.min(pages.length - 1, i + 1))}
            disabled={activeIndex === pages.length - 1}
            className="rounded-lg bg-white/10 p-1.5 text-slate-200 disabled:opacity-30"
          >
            <ChevronRight className="h-4 w-4" />
          </button>
          <button
            onClick={handleConfirm}
            disabled={anyDetecting}
            className="ml-auto shrink-0 rounded-lg bg-emerald-600 px-3 py-1 text-xs font-semibold text-white hover:bg-emerald-500 disabled:opacity-40"
          >
            {t.autoCropAll}
          </button>
        </div>
      )}

      {/* Main Canvas Stage */}
      <div className="relative flex min-h-0 flex-1 items-center justify-center overflow-hidden px-6 pt-2 pb-6">
        {preparing || !activePage ? (
          <div className="flex flex-col items-center gap-3 text-slate-400">
            <Loader2 className="h-8 w-8 animate-spin text-indigo-400" />
            <span className="text-xs">{t.processing}</span>
          </div>
        ) : activeTab === 'crop' ? (
          <div className="flex h-full min-h-0 w-full flex-col items-center justify-center gap-6">
            {/* Status pill */}
            <div className="text-center text-[11px] text-slate-300">
              {activePage.detecting ? (
                <span className="inline-flex items-center gap-1.5">
                  <Loader2 className="h-3 w-3 animate-spin text-indigo-400" />
                  {t.autoDetectCorners}...
                </span>
              ) : activePage.confidence >= 0.4 ? (
                <span className="inline-flex items-center gap-1 rounded-full bg-emerald-500/20 px-2.5 py-0.5 text-emerald-300 ring-1 ring-emerald-500/40">
                  <ScanLine className="h-3 w-3" />
                  {t.cropDetectedHint(Math.round(activePage.confidence * 100))}
                </span>
              ) : (
                <span className="rounded-full bg-white/10 px-2.5 py-0.5 text-slate-300">
                  {t.cropFallbackHint}
                </span>
              )}
            </div>

            {/* Interactive Image + Quad Overlay */}
            <div className="flex min-h-0 w-full flex-1 items-center justify-center [container-type:size]">
              <div
                ref={stageRef}
                className="relative touch-none select-none"
                style={{
                  width: `min(100%, calc(100cqh * ${activePage.width / activePage.height}))`,
                  aspectRatio: `${activePage.width} / ${activePage.height}`,
                }}
              >
                <img
                  ref={imgRef}
                  src={activePage.previewUrl}
                  alt=""
                  draggable={false}
                  className="block h-full w-full rounded-lg shadow-2xl"
                />

                {/* Dark exterior mask + crisp quad outline */}
                <svg
                  viewBox="0 0 100 100"
                  preserveAspectRatio="none"
                  className="pointer-events-none absolute inset-0 h-full w-full rounded-lg"
                >
                  <defs>
                    <mask id="minoscan-crop-mask">
                      <rect x="0" y="0" width="100" height="100" fill="white" />
                      <polygon points={polyPointsAttr} fill="black" />
                    </mask>
                  </defs>
                  <rect
                    x="0"
                    y="0"
                    width="100"
                    height="100"
                    fill="rgba(2, 6, 23, 0.58)"
                    mask="url(#minoscan-crop-mask)"
                  />
                  <polygon
                    points={polyPointsAttr}
                    fill="none"
                    stroke="#6366f1"
                    strokeWidth="0.7"
                    vectorEffect="non-scaling-stroke"
                  />
                  <polygon
                    points={polyPointsAttr}
                    fill="none"
                    stroke="#ffffff"
                    strokeWidth="0.35"
                    strokeDasharray="2 1.5"
                    vectorEffect="non-scaling-stroke"
                  />
                </svg>

                {/* 4 draggable corner handles (44x44px touch target) */}
                {corners.map((pt, idx) => (
                  <div
                    key={idx}
                    data-testid={`crop-handle-${idx}`}
                    onPointerDown={(e) => handleCornerPointerDown(e, idx)}
                    onPointerMove={(e) => handleCornerPointerMove(e, idx)}
                    onPointerUp={handleCornerPointerUp}
                    onPointerCancel={handleCornerPointerUp}
                    style={{
                      left: `${pt.x * 100}%`,
                      top: `${pt.y * 100}%`,
                      transform: 'translate(-50%, -50%)',
                      touchAction: 'none',
                    }}
                    className="absolute flex h-11 w-11 cursor-grab items-center justify-center active:cursor-grabbing"
                  >
                    <span
                      className={`block h-6 w-6 rounded-full border-2 border-white shadow-lg transition ${
                        draggingCorner === idx
                          ? 'scale-125 bg-indigo-500 ring-4 ring-indigo-500/40'
                          : 'bg-indigo-600'
                      }`}
                    />
                  </div>
                ))}
              </div>
            </div>
          </div>
        ) : (
          <div className="flex h-full min-h-0 w-full flex-col items-center justify-center gap-2">
            {previewLoading ? (
              <div className="flex flex-col items-center gap-2 text-slate-300">
                <Loader2 className="h-8 w-8 animate-spin text-indigo-400" />
                <span className="text-xs">{t.cropRenderingPreview}</span>
              </div>
            ) : previewError ? (
              <div className="rounded-xl bg-rose-500/20 px-4 py-3 text-xs text-rose-200 ring-1 ring-rose-500/40">
                {previewError}
              </div>
            ) : previewUrl ? (
              <img
                src={previewUrl}
                alt="Preview"
                data-testid="cropper-preview-image"
                className="block min-h-0 max-h-full w-auto max-w-full rounded-lg bg-white object-contain shadow-2xl"
              />
            ) : null}
          </div>
        )}

        {/* Magnifier Loupe */}
        {draggingCorner !== null && loupeScreenPos && (
          <div
            style={{
              left: `clamp(64px, ${loupeScreenPos.x}px, 100% - 64px)`,
              top: `clamp(64px, ${loupeScreenPos.y}px, 100dvh - 64px)`,
              transform: 'translate(-50%, -50%)',
            }}
            className="pointer-events-none fixed z-[60] h-28 w-28 overflow-hidden rounded-full border-2 border-white shadow-2xl ring-2 ring-indigo-500"
          >
            <canvas ref={loupeCanvasRef} width={LOUPE_SIZE * 2} height={LOUPE_SIZE * 2} className="h-full w-full" />
          </div>
        )}
      </div>

      {/* Controls & Filter Toolbar */}
      <div className="shrink-0 border-t border-white/10 bg-slate-900/95 px-4 pt-3 pb-4">
        {activeTab === 'crop' ? (
          <div className="mx-auto mb-3 flex max-w-xl flex-wrap items-center justify-center gap-2">
            <button
              onClick={handleAutoDetect}
              disabled={!activePage || activePage.detecting}
              className="inline-flex items-center gap-1.5 rounded-xl bg-white/10 px-3 py-2 text-xs font-medium text-slate-200 hover:bg-white/20 disabled:opacity-40"
            >
              <ScanLine className="h-3.5 w-3.5 text-indigo-400" />
              {t.autoDetectCorners}
            </button>
            <button
              onClick={handleFullFrame}
              disabled={!activePage}
              className="inline-flex items-center gap-1.5 rounded-xl bg-white/10 px-3 py-2 text-xs font-medium text-slate-200 hover:bg-white/20 disabled:opacity-40"
            >
              <Maximize2 className="h-3.5 w-3.5" />
              {t.selectFullFrame}
            </button>
            <button
              onClick={handleRotateActive}
              disabled={!activePage || rotating}
              className="inline-flex items-center gap-1.5 rounded-xl bg-white/10 px-3 py-2 text-xs font-medium text-slate-200 hover:bg-white/20 disabled:opacity-40"
            >
              {rotating ? <Loader2 className="h-3.5 w-3.5 animate-spin" /> : <RotateCw className="h-3.5 w-3.5" />}
              {t.rotate90}
            </button>
          </div>
        ) : (
          <div className="mx-auto mb-3 flex max-w-xl flex-wrap items-center justify-center gap-2">
            {(
              [
                { id: 'magic_color', label: `✨ ${t.filterMagicColor}` },
                { id: 'original', label: t.filterOriginal },
                { id: 'bw', label: t.filterBw },
              ] as Array<{ id: ScanFilterMode; label: string }>
            ).map((opt) => (
              <button
                key={opt.id}
                onClick={() => handleSetFilter(opt.id)}
                data-testid={`filter-btn-${opt.id}`}
                className={`rounded-xl px-3 py-2 text-xs font-semibold transition ${
                  activePage?.filterMode === opt.id
                    ? 'bg-white text-slate-900 shadow-sm'
                    : 'bg-white/10 text-slate-200 hover:bg-white/20'
                }`}
              >
                {opt.label}
              </button>
            ))}
            <button
              onClick={handleRotateActive}
              disabled={!activePage || rotating}
              className="inline-flex items-center gap-1 rounded-xl bg-white/10 px-3 py-2 text-xs font-medium text-slate-200 hover:bg-white/20 disabled:opacity-40"
            >
              <RotateCw className="h-3.5 w-3.5" />
              {t.rotate90}
            </button>
          </div>
        )}

        <div className="mx-auto flex max-w-xl items-center gap-2">
          <button
            onClick={handleConfirm}
            disabled={preparing || pages.length === 0}
            data-testid="cropper-confirm-btn"
            className="flex flex-1 items-center justify-center gap-2 rounded-2xl bg-indigo-600 px-5 py-3.5 text-sm font-semibold text-white shadow-lg shadow-indigo-900/40 hover:bg-indigo-500 disabled:opacity-45"
          >
            {activeTab === 'crop' ? <Sparkles className="h-4 w-4" /> : <Check className="h-4 w-4" />}
            {t.createCleanPdf}
          </button>
        </div>
      </div>
    </div>
  );
};
