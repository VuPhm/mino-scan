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

/**
 * Generates a UUID v4 safely on both Secure Contexts (HTTPS/localhost) and HTTP LAN origins.
 */
export function generateId(): string {
  const c = typeof globalThis !== 'undefined' ? globalThis.crypto : undefined;
  if (c && typeof c.randomUUID === 'function') {
    try {
      return c.randomUUID();
    } catch {
      // Fall through if blocked
    }
  }
  if (c && typeof c.getRandomValues === 'function') {
    const bytes = new Uint8Array(16);
    c.getRandomValues(bytes);
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    const hex = Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join('');
    return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`;
  }
  return 'xxxxxxxx-xxxx-4xxx-yxxx-xxxxxxxxxxxx'.replace(/[xy]/g, (ch) => {
    const r = (Math.random() * 16) | 0;
    const v = ch === 'x' ? r : (r & 0x3) | 0x8;
    return v.toString(16);
  });
}

/**
 * Copies text to clipboard on both HTTPS Secure Contexts and HTTP LAN mobile browsers.
 */
export async function copyTextToClipboard(text: string): Promise<boolean> {
  if (!text) return false;
  if (typeof navigator !== 'undefined' && navigator.clipboard && typeof navigator.clipboard.writeText === 'function') {
    try {
      await navigator.clipboard.writeText(text);
      return true;
    } catch {
      // Fall back to execCommand below (common on HTTP LAN / iOS Safari)
    }
  }
  if (typeof document === 'undefined') return false;
  try {
    const textarea = document.createElement('textarea');
    textarea.value = text;
    textarea.setAttribute('readonly', '');
    textarea.style.position = 'fixed';
    textarea.style.top = '-9999px';
    textarea.style.left = '-9999px';
    textarea.style.opacity = '0';
    document.body.appendChild(textarea);
    textarea.focus();
    textarea.select();
    textarea.setSelectionRange(0, text.length);
    const ok = document.execCommand('copy');
    textarea.remove();
    return ok;
  } catch {
    return false;
  }
}
