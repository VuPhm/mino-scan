import type { Currency, ParsedInvoice } from './types';

export const GEMINI_API_KEY_STORAGE = 'minoscan_gemini_api_key';

export interface AiBoostResult {
  invoice: ParsedInvoice;
  full_text: string | null;
}

export function getSavedGeminiApiKey(): string {
  try {
    return localStorage.getItem(GEMINI_API_KEY_STORAGE)?.trim() ?? '';
  } catch {
    return '';
  }
}

export function saveGeminiApiKey(key: string): void {
  try {
    const trimmed = key.trim();
    if (trimmed) {
      localStorage.setItem(GEMINI_API_KEY_STORAGE, trimmed);
    } else {
      localStorage.removeItem(GEMINI_API_KEY_STORAGE);
    }
  } catch {
    // Ignore storage errors in restricted contexts
  }
}

function uint8ToBase64(bytes: Uint8Array): string {
  const chunkSize = 0x8000;
  let binary = '';
  for (let i = 0; i < bytes.length; i += chunkSize) {
    const chunk = bytes.subarray(i, i + chunkSize);
    binary += String.fromCharCode(...chunk);
  }
  return btoa(binary);
}

function normalizeCurrency(raw: unknown): Currency {
  const s = typeof raw === 'string' ? raw.trim().toUpperCase() : '';
  if (s === 'VND' || s === 'VNĐ' || s === 'Đ') return 'Vnd';
  if (s === 'USD' || s === '$') return 'Usd';
  if (s === 'EUR' || s === '€') return 'Eur';
  if (s === 'GBP' || s === '£') return 'Gbp';
  if (s === 'JPY' || s === '¥') return 'Jpy';
  return 'Unknown';
}

function toNumberOrNull(v: unknown): number | null {
  if (typeof v === 'number' && Number.isFinite(v)) return v;
  if (typeof v === 'string') {
    const cleaned = v.replace(/[^\d.-]/g, '');
    const n = Number(cleaned);
    return Number.isFinite(n) && cleaned.length > 0 ? n : null;
  }
  return null;
}

/**
 * BYOK (Bring Your Own Key) Gemini Flash invoice & full-text extractor.
 * Called ONLY when the user explicitly clicks "AI Boost".
 * Requests go directly from the browser to Google Generative Language API.
 */
export async function extractInvoiceWithGeminiByok(
  pageJpegBytes: Uint8Array,
  ocrTextHint: string,
  apiKey: string,
): Promise<AiBoostResult> {
  const trimmedKey = apiKey.trim();
  if (!trimmedKey) {
    throw new Error('Missing Gemini API Key. Configure it in Settings first.');
  }

  const endpoint = `https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-flash:generateContent?key=${encodeURIComponent(trimmedKey)}`;
  const prompt = [
    'You are an accurate Vietnamese & English document OCR and invoice extraction engine.',
    '1. Transcribe ALL visible text on the page cleanly into `full_text` preserving line breaks and Vietnamese diacritics. Accurately recover characters that are partially covered by red rubber stamps, seals, or handwritten blue signatures.',
    '2. Extract structured invoice fields from the attached page image (and OCR hint text if helpful).',
    'Return ONLY valid JSON matching this schema (use null for missing fields):',
    '{"full_text": string|null, "vendor_name": string|null, "tax_id": string|null, "invoice_number": string|null, "issue_date": "YYYY-MM-DD"|null, "subtotal": number|null, "vat_rate": number|null, "vat_amount": number|null, "total_amount": number|null, "currency": "VND"|"USD"|"EUR"|"GBP"|"JPY"|""}',
    'For VND amounts like "1.250.000 đ", output 1250000 as a plain JSON number.',
    ocrTextHint ? `OCR hint:\n${ocrTextHint.slice(0, 3000)}` : '',
  ]
    .filter(Boolean)
    .join('\n\n');

  const response = await fetch(endpoint, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      contents: [
        {
          parts: [
            { text: prompt },
            {
              inline_data: {
                mime_type: 'image/jpeg',
                data: uint8ToBase64(pageJpegBytes),
              },
            },
          ],
        },
      ],
      generationConfig: {
        temperature: 0,
        responseMimeType: 'application/json',
      },
    }),
  });

  if (!response.ok) {
    const errText = await response.text().catch(() => '');
    throw new Error(`Gemini API error (${response.status}): ${errText.slice(0, 200)}`);
  }

  const json = await response.json();
  const rawText: string =
    json?.candidates?.[0]?.content?.parts?.[0]?.text ?? '{}';
  const cleaned = rawText
    .replace(/^```json\s*/i, '')
    .replace(/^```\s*/i, '')
    .replace(/\s*```$/i, '')
    .trim();

  const parsed = JSON.parse(cleaned) as Record<string, unknown>;
  const invoice: ParsedInvoice = {
    vendor_name:
      typeof parsed.vendor_name === 'string' && parsed.vendor_name.trim()
        ? parsed.vendor_name.trim()
        : null,
    tax_id:
      typeof parsed.tax_id === 'string' && parsed.tax_id.trim() ? parsed.tax_id.trim() : null,
    invoice_number:
      typeof parsed.invoice_number === 'string' && parsed.invoice_number.trim()
        ? parsed.invoice_number.trim()
        : null,
    issue_date:
      typeof parsed.issue_date === 'string' && /^\d{4}-\d{2}-\d{2}$/.test(parsed.issue_date.trim())
        ? parsed.issue_date.trim()
        : null,
    subtotal: toNumberOrNull(parsed.subtotal),
    vat_rate: toNumberOrNull(parsed.vat_rate),
    vat_amount: toNumberOrNull(parsed.vat_amount),
    total_amount: toNumberOrNull(parsed.total_amount),
    currency: normalizeCurrency(parsed.currency),
  };

  const fullText =
    typeof parsed.full_text === 'string' && parsed.full_text.trim().length > 0
      ? parsed.full_text.trim()
      : null;

  return { invoice, full_text: fullText };
}
