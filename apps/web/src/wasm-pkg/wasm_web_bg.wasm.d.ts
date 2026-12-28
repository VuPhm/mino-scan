/* tslint:disable */
/* eslint-disable */
export const memory: WebAssembly.Memory;
export const wasm_analyze_document: (a: any, b: number, c: number) => [number, number, number];
export const wasm_build_searchable_pdf: (a: any, b: any) => [number, number, number, number];
export const wasm_detect_document_quad: (a: number, b: number) => [number, number, number];
export const wasm_detect_pii: (a: any) => [number, number, number];
export const wasm_export_invoices_csv: (a: any) => [number, number, number, number];
export const wasm_export_invoices_xlsx: (a: any) => [number, number, number, number];
export const wasm_extract_pdf_page_blocks: (a: number, b: number, c: number) => [number, number, number];
export const wasm_extract_pdf_page_images: (a: number, b: number, c: number) => [number, number, number];
export const wasm_extract_pdf_page_text: (a: number, b: number, c: number) => [number, number, number, number];
export const wasm_extract_pdf_pages: (a: number, b: number, c: number, d: number) => [number, number, number, number];
export const wasm_fold_search_text: (a: number, b: number) => [number, number];
export const wasm_get_pdf_page_count: (a: number, b: number) => [number, number, number];
export const wasm_merge_pdfs: (a: any) => [number, number, number, number];
export const wasm_parse_invoice: (a: number, b: number) => [number, number, number];
export const wasm_redact_pdf: (a: number, b: number, c: any) => [number, number, number, number];
export const wasm_rotate_pdf_page: (a: number, b: number, c: number, d: number) => [number, number, number, number];
export const wasm_warp_and_filter_image: (a: number, b: number, c: any, d: number, e: number, f: number, g: number) => [number, number, number, number];
export const __wbindgen_malloc: (a: number, b: number) => number;
export const __wbindgen_realloc: (a: number, b: number, c: number, d: number) => number;
export const __wbindgen_free: (a: number, b: number, c: number) => void;
export const __wbindgen_exn_store: (a: number) => void;
export const __externref_table_alloc: () => number;
export const __wbindgen_externrefs: WebAssembly.Table;
export const __externref_table_dealloc: (a: number) => void;
export const __wbindgen_start: () => void;
