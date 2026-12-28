/* tslint:disable */
/* eslint-disable */

export function wasm_analyze_document(blocks_js: any, fallback_date: string): any;

export function wasm_build_searchable_pdf(pages_js: any, options_js: any): Uint8Array;

export function wasm_detect_document_quad(image_bytes: Uint8Array | number[]): any;

export function wasm_detect_pii(blocks_js: any): any;

export function wasm_export_invoices_csv(invoices_js: any): Uint8Array;

export function wasm_export_invoices_xlsx(invoices_js: any): Uint8Array;

export function wasm_extract_pdf_page_blocks(pdf_bytes: Uint8Array | number[], page_number: number): any;

export function wasm_extract_pdf_page_images(pdf_bytes: Uint8Array | number[], page_number: number): Array<any>;

export function wasm_extract_pdf_page_text(pdf_bytes: Uint8Array | number[], page_number: number): string;

export function wasm_extract_pdf_pages(pdf_bytes: Uint8Array | number[], page_numbers: Uint32Array | number[]): Uint8Array;

export function wasm_fold_search_text(text: string): string;

export function wasm_get_pdf_page_count(pdf_bytes: Uint8Array | number[]): number;

export function wasm_merge_pdfs(pdf_list: Array<any>): Uint8Array;

export function wasm_parse_invoice(ocr_text: string): any;

export function wasm_redact_pdf(pdf_bytes: Uint8Array | number[], redactions_js: any): Uint8Array;

export function wasm_rotate_pdf_page(pdf_bytes: Uint8Array | number[], page_number: number, delta_degrees: number): Uint8Array;

export function wasm_warp_and_filter_image(image_bytes: Uint8Array | number[], corners_js: any, filter_mode: string, max_edge_px: number | null | undefined, jpeg_quality: number): Uint8Array;

export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

export interface InitOutput {
    readonly memory: WebAssembly.Memory;
    readonly wasm_analyze_document: (a: any, b: number, c: number) => [number, number, number];
    readonly wasm_build_searchable_pdf: (a: any, b: any) => [number, number, number, number];
    readonly wasm_detect_document_quad: (a: number, b: number) => [number, number, number];
    readonly wasm_detect_pii: (a: any) => [number, number, number];
    readonly wasm_export_invoices_csv: (a: any) => [number, number, number, number];
    readonly wasm_export_invoices_xlsx: (a: any) => [number, number, number, number];
    readonly wasm_extract_pdf_page_blocks: (a: number, b: number, c: number) => [number, number, number];
    readonly wasm_extract_pdf_page_images: (a: number, b: number, c: number) => [number, number, number];
    readonly wasm_extract_pdf_page_text: (a: number, b: number, c: number) => [number, number, number, number];
    readonly wasm_extract_pdf_pages: (a: number, b: number, c: number, d: number) => [number, number, number, number];
    readonly wasm_fold_search_text: (a: number, b: number) => [number, number];
    readonly wasm_get_pdf_page_count: (a: number, b: number) => [number, number, number];
    readonly wasm_merge_pdfs: (a: any) => [number, number, number, number];
    readonly wasm_parse_invoice: (a: number, b: number) => [number, number, number];
    readonly wasm_redact_pdf: (a: number, b: number, c: any) => [number, number, number, number];
    readonly wasm_rotate_pdf_page: (a: number, b: number, c: number, d: number) => [number, number, number, number];
    readonly wasm_warp_and_filter_image: (a: number, b: number, c: any, d: number, e: number, f: number, g: number) => [number, number, number, number];
    readonly __wbindgen_malloc: (a: number, b: number) => number;
    readonly __wbindgen_realloc: (a: number, b: number, c: number, d: number) => number;
    readonly __wbindgen_free: (a: number, b: number, c: number) => void;
    readonly __wbindgen_exn_store: (a: number) => void;
    readonly __externref_table_alloc: () => number;
    readonly __wbindgen_externrefs: WebAssembly.Table;
    readonly __externref_table_dealloc: (a: number) => void;
    readonly __wbindgen_start: () => void;
}

export type SyncInitInput = BufferSource | WebAssembly.Module;

/**
 * Instantiates the given `module`, which can either be bytes or
 * a precompiled `WebAssembly.Module`.
 *
 * @param {{ module: SyncInitInput }} module - Passing `SyncInitInput` directly is deprecated.
 *
 * @returns {InitOutput}
 */
export function initSync(module: { module: SyncInitInput } | SyncInitInput): InitOutput;

/**
 * If `module_or_path` is {RequestInfo} or {URL}, makes a request and
 * for everything else, calls `WebAssembly.instantiate` directly.
 *
 * @param {{ module_or_path: InitInput | Promise<InitInput> }} module_or_path - Passing `InitInput` directly is deprecated.
 *
 * @returns {Promise<InitOutput>}
 */
export default function __wbg_init (module_or_path?: { module_or_path: InitInput | Promise<InitInput> } | InitInput | Promise<InitInput>): Promise<InitOutput>;
