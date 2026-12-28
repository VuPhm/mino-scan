import type { Currency } from './engine/types';

export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

export function formatMoney(amount: number | null | undefined, currency: Currency | null | undefined): string {
  if (amount == null || !Number.isFinite(amount)) return '—';
  switch (currency) {
    case 'Vnd':
      return `${new Intl.NumberFormat('vi-VN').format(Math.round(amount))} đ`;
    case 'Usd':
      return `$${new Intl.NumberFormat('en-US', { minimumFractionDigits: 2, maximumFractionDigits: 2 }).format(amount)}`;
    case 'Eur':
      return `€${new Intl.NumberFormat('en-US', { minimumFractionDigits: 2, maximumFractionDigits: 2 }).format(amount)}`;
    case 'Gbp':
      return `£${new Intl.NumberFormat('en-US', { minimumFractionDigits: 2, maximumFractionDigits: 2 }).format(amount)}`;
    case 'Jpy':
      return `¥${new Intl.NumberFormat('en-US', { maximumFractionDigits: 0 }).format(Math.round(amount))}`;
    default:
      return new Intl.NumberFormat('vi-VN').format(amount);
  }
}

export function downloadBlob(blob: Blob, filename: string): void {
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = filename;
  document.body.appendChild(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 5000);
}

export function downloadBytes(bytes: Uint8Array, filename: string, mimeType: string): void {
  downloadBlob(new Blob([new Uint8Array(bytes)], { type: mimeType }), filename);
}

/**
 * Shares a PDF via Web Share API (Zalo / AirDrop / Messages on iOS & Android).
 * Falls back cleanly to a direct file download on Desktop browsers.
 */
export async function shareOrDownloadPdf(bytes: Uint8Array, filename: string): Promise<'shared' | 'downloaded'> {
  const safeName = filename.endsWith('.pdf') ? filename : `${filename}.pdf`;
  const file = new File([new Uint8Array(bytes)], safeName, { type: 'application/pdf' });

  if (typeof navigator !== 'undefined' && navigator.share && navigator.canShare) {
    try {
      if (navigator.canShare({ files: [file] })) {
        await navigator.share({
          files: [file],
          title: safeName,
        });
        return 'shared';
      }
    } catch (err) {
      // User cancelled share dialog — don't force download
      if (err instanceof Error && err.name === 'AbortError') {
        return 'shared';
      }
    }
  }

  downloadBytes(bytes, safeName, 'application/pdf');
  return 'downloaded';
}

export function isIosSafariNotStandalone(): boolean {
  if (typeof window === 'undefined' || typeof navigator === 'undefined') return false;
  const ua = navigator.userAgent;
  const isIos = /iPad|iPhone|iPod/.test(ua);
  const isSafari = /Safari/.test(ua) && !/CriOS|FxiOS|EdgiOS/.test(ua);
  const isStandalone =
    window.matchMedia('(display-mode: standalone)').matches ||
    (navigator as Navigator & { standalone?: boolean }).standalone === true;
  return isIos && isSafari && !isStandalone;
}
