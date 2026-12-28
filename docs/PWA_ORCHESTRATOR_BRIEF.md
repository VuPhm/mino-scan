# MinoScan — PWA-First Orchestrator Execution Brief

> **Mục tiêu cho Orchestrator:** Xây dựng hoàn chỉnh bản **MinoScan PWA MVP (`crates/wasm-web` + `apps/web`)** theo triết lý **Local-First, Zero-Friction & Agent-Native**, tái sử dụng tối đa lõi Rust đã hoàn thiện (`crates/core-intel`, `crates/core-pdf`) để chạy 100% trên trình duyệt (iPhone Safari Home Screen, Android Chrome, và Desktop Mac/Windows) với chi phí hạ tầng **\$0**.

---

## 1. Bối Cảnh & Lý Do Chuyển Hướng PWA-First

1. **Rào cản ngắn hạn:** Chưa mua tài khoản Apple Developer (\$99/năm), nên tạm hoãn phát hành `apps/ios` (giữ nguyên toàn bộ code `apps/ios` và `crates/ffi-mobile` cho Giai đoạn 2, **tuyệt đối không xóa hay làm hỏng**).
2. **Lợi thế kiến trúc có sẵn:** Hai crate cốt lõi đã viết xong và pass đầy đủ unit tests:
   - `crates/core-intel`: Phân loại tài liệu (`Invoice`, `Receipt`, `IdCard`, `Contract`, `Note`, `Document`), tự đặt tên chuẩn `YYYY-MM-DD_Loai_Ten.pdf`, phát hiện PII song ngữ EN/VI (CCCD 12 số, CMND 9 số, SĐT, STK ngân hàng, Email, Thẻ tín dụng, SSN, IBAN kèm `redaction_bbox` nội suy), bóc tách hóa đơn VAT Việt Nam (`1.250.000 đ`, MST không bị nhận nhầm là PII) & hóa đơn quốc tế, xuất `.csv` (UTF-8 BOM) và `.xlsx`.
   - `crates/core-pdf`: Nén & tăng tương phản nền giấy, đóng gói **Searchable PDF** có lớp text Unicode ẩn khớp tọa độ, **True Redaction** (đốt đen vùng pixel trên ảnh gốc **và** cắt bỏ hoàn toàn node chữ UTF-16BE ẩn khỏi PDF stream), gộp PDF, tách trang, xoay trang.
3. **Lợi thế sản phẩm của PWA:**
   - Mở link là dùng ngay (Zero-Install) trên cả **Mobile** (chụp ảnh / chọn ảnh → che CCCD → bấm `navigator.share` gửi thẳng qua Zalo/AirDrop) lẫn **Desktop** (kéo thả 10–50 ảnh hóa đơn từ Zalo PC / Email → xuất 1 file `.xlsx` kế toán).

---

## 2. Hiện Trạng Môi Trường Máy (Đã Kiểm Tra)

- **Workspace:** `/Users/vup/Documents/agy/mino-scan`
- **Rust:** `rustc 1.101.0` (`x86_64-apple-darwin`).
  - *Lưu ý cần cài ở bước đầu:* Target `wasm32-unknown-unknown` và `wasm-bindgen-cli` (hoặc `wasm-pack`) chưa được cài. Chạy:
    ```bash
    rustup target add wasm32-unknown-unknown
    cargo install wasm-bindgen-cli # hoặc wasm-pack
    ```
- **Node.js:** `v26.0.0`, có sẵn `npm` và `pnpm` (`/usr/local/bin/pnpm`). Ưu tiên dùng `pnpm` cho `apps/web`.
- **Lưu ý tương thích Wasm của dependencies trong `crates/Cargo.toml`:**
  - `core-intel` và `core-pdf` dùng pure Rust (`serde`, `regex`, `image`, `lopdf`, `rust_xlsxwriter`).
  - Kiểm tra sớm `cargo check --target wasm32-unknown-unknown -p core-intel -p core-pdf`. Nếu `rust_xlsxwriter` báo lỗi thời gian/JS trên `wasm32`, bật feature `wasm` cho `rust_xlsxwriter`.
  - **Không** kéo `core-store` (`rusqlite` C-binding) vào `crates/wasm-web`. Trên trình duyệt, tầng lưu trữ dùng **OPFS + IndexedDB** và tận dụng hàm `core_intel::fold_vietnamese` qua Wasm để tìm kiếm tiếng Việt không dấu/có dấu tức thì.

---

## 3. Kiến Trúc Kỹ Thuật MinoScan PWA

```mermaid
flowchart TB
    subgraph UI ["apps/web (Vite + TypeScript + Tailwind + vite-plugin-pwa)"]
        CAP["Capture & Import: Camera Mobile / Chọn ảnh / Kéo thả Batch Desktop"]
        CHIPS["Proactive Action Chips: 🛡️ True Redaction | 📊 Rút bảng Excel | ✨ AI Boost"]
        SEARCH["Thanh tìm kiếm tức thì (Có dấu & Không dấu tiếng Việt)"]
        SHARE["Xuất file: Web Share API (Zalo/AirDrop iOS) & Download PDF/XLSX/CSV"]
    end

    subgraph Worker ["Web Worker (Không làm đơ Main Thread)"]
        GUARD["RAM Guard: Downscale ảnh <= 1500px cạnh dài trước khi OCR (chống tràn RAM iOS Safari)"]
        OCR["Lazy-loaded On-Device OCR (vie + eng) -> Trả về Text + Normalized Top-Left BBox (0..1)"]
        WASM["crates/wasm-web (Rust Wasm): core-intel + core-pdf"]
    end

    subgraph Storage ["100% Local Browser Storage"]
        OPFS["OPFS (Origin Private File System): Lưu blob PDF gốc & PDF đã Redact"]
        IDB["IndexedDB: Metadata tài liệu, Hoá đơn đã bóc, Chỉ mục tìm kiếm đã fold_vietnamese"]
    end

    subgraph OptionalAI ["Tầng AI Tăng Cường Tùy Chọn (Chỉ gọi khi User bấm AI Boost)"]
        BYOK["BYOK Client-side: Gọi trực tiếp Gemini Flash API bằng key cá nhân (Lưu local)"]
        EDGE["(Tùy chọn) edge/ai-proxy: Stateless Cloudflare Worker"]
    end

    CAP --> Worker
    GUARD --> OCR --> WASM
    WASM <--> Storage
    Worker --> CHIPS
    SEARCH <--> IDB
    CHIPS --> SHARE
    UI -.->|"Chỉ gửi 1 trang khi bấm AI Boost"| BYOK
    UI -.-> EDGE
```

### Quy ước Tọa độ Chuẩn (Quan trọng!)
- Toàn bộ `core-intel` (`BoundingBox`) và `core-pdf` (`PdfBBox`) sử dụng **hệ tọa độ chuẩn hóa góc trên-trái (Top-Left Normalized `0.0..=1.0`)**:
  - `x = left / img_width`, `y = top / img_height`, `width = box_w / img_width`, `height = box_h / img_height`.
- Tầng OCR trên trình duyệt trả về pixel bbox `(x0, y0, x1, y1)` tính từ góc trên-trái của ảnh đã resize → chỉ cần chia cho `(ocrImgWidth, ocrImgHeight)` là khớp 100% với `core-intel` và `core-pdf` (không cần lật trục `y` như Apple Vision).

---

## 4. Phân Chia Workstreams Cho Orchestrator

### Workstream 1: Cầu nối Rust WebAssembly (`crates/wasm-web`)
- Thêm `"wasm-web"` vào `crates/Cargo.toml` workspace members (giữ nguyên `core-intel`, `core-pdf`, `core-store`, `ffi-mobile` vẫn pass `cargo test`).
- Dùng `wasm-bindgen` + `serde-wasm-bindgen` (hoặc JSON serialization gọn nhẹ) và `Uint8Array` cho binary PDF/image/XLSX/CSV.
- Các hàm cần export sang TypeScript:
  1. `wasm_analyze_document(blocks_js, fallback_date) -> DocumentAnalysis`
  2. `wasm_detect_pii(blocks_js) -> PiiMatch[]`
  3. `wasm_parse_invoice(ocr_text) -> ParsedInvoice`
  4. `wasm_fold_search_text(text) -> String` (bọc `core_intel::fold_lower` / `fold_vietnamese` để đánh chỉ mục tìm kiếm không dấu trên Web)
  5. `wasm_build_searchable_pdf(pages_js, options_js) -> Uint8Array`
  6. `wasm_redact_pdf(pdf_bytes, redactions_js) -> Uint8Array`
  7. `wasm_extract_pdf_page_text(pdf_bytes, page_number) -> String`
  8. `wasm_extract_pdf_page_blocks(pdf_bytes, page_number) -> OcrBlock[]`
  9. `wasm_merge_pdfs(pdf_list) -> Uint8Array`, `wasm_extract_pdf_pages(...)`, `wasm_rotate_pdf_page(...)`
  10. `wasm_export_invoices_csv(invoices_js) -> Uint8Array` & `wasm_export_invoices_xlsx(invoices_js) -> Uint8Array`
- Tạo script `scripts/build-wasm.sh` biên dịch ra `apps/web/src/wasm-pkg/` (target `web`).

### Workstream 2: Engine Xử Lý Ngầm & Lưu Trữ Cục Bộ (`apps/web/src/engine` & `storage`)
- **RAM Guard & Image Preprocessor:** Trước khi đưa ảnh chụp 12MP vào OCR, dùng `createImageBitmap` + `OffscreenCanvas` (hoặc Canvas fallback cho Safari cũ) hạ kích thước bản dùng cho OCR xuống cạnh dài tối đa `1500px`, đồng thời giữ bản chất lượng vừa đủ (`max_edge_px: 2000`, `jpeg_quality: 78`) truyền xuống `wasm_build_searchable_pdf` để file PDF vừa sắc nét vừa nhẹ (~150–250KB/trang).
- **Lazy-loaded On-Device OCR Worker (`vie+eng`):**
  - Không tải model OCR lúc mới mở trang. Chỉ tải khi user quét trang đầu tiên, có thanh tiến độ rõ ràng ("Đang tải bộ đọc tiếng Việt offline lần đầu ~15MB — các lần sau dùng ngay 0s") và cache offline qua Service Worker / IndexedDB.
  - Dùng `tesseract.js` (`vie+eng`, trả về word/line bbox chuẩn để gom thành `OcrBlock`) làm mặc định ổn định, thiết kế qua interface `OcrProvider` sạch để có thể cắm thêm `ONNX/PaddleOCR` hoặc `GeminiByokOcrProvider` mà không đổi code UI.
- **BYOK AI Boost (`Gemini Flash`):**
  - Cho phép user nhập Gemini API Key cá nhân trong Cài đặt (lưu `localStorage`, gọi thẳng từ trình duyệt lên Google Generative Language API, không qua server trung gian) để bóc tách chính xác 99% hóa đơn nhăn/dấu mộc đỏ khi bấm chip `✨ AI Boost`.
- **Local Storage (`OPFS` + `IndexedDB`):**
  - Lưu file `.pdf` và thumbnail vào **OPFS** (có fallback sang IndexedDB Blob nếu trình duyệt chế độ riêng tư hạn chế OPFS).
  - Lưu bảng `documents` và `invoices` trong **IndexedDB**, kèm trường `search_folded` (sinh từ `wasm_fold_search_text`) để tìm `"vien thong fpt"` ra ngay `"CÔNG TY CỔ PHẦN VIỄN THÔNG FPT"` trong < 5ms.

### Workstream 3: Giao Diện PWA Zero-Friction (`apps/web`)
- **Stack đề xuất:** Vite + React (hoặc Preact) + TypeScript + Tailwind CSS + `vite-plugin-pwa` (`pdfjs-dist` hoặc ảnh trang render sẵn để xem trước trang PDF & vẽ khung Redaction trực quan).
- **Trải nghiệm cốt lõi:**
  1. **Màn hình chính tối giản (< 0.5s):**
     - Nút lớn **Chụp / Quét ngay** (`capture="environment"` trên mobile) + **Chọn ảnh / Kéo thả hàng loạt** (trên desktop & thư viện ảnh).
     - Thanh tìm kiếm tức thì (tìm cả tên file, nội dung từng dòng bên trong PDF, số tiền, nhà cung cấp — hỗ trợ không dấu).
     - Bộ lọc nhanh theo loại (`Tất cả`, `Hóa đơn`, `Giấy tờ tùy thân`, `Hợp đồng`) + nút **Xuất Excel (.xlsx) / CSV hàng loạt** cho danh sách hóa đơn.
     - Banner nhỏ gọn hướng dẫn *Add to Home Screen* trên iOS Safari + nút *Sao lưu ZIP* để bảo vệ dữ liệu cục bộ.
  2. **Màn hình Chi tiết Tài liệu & Proactive Action Chips:**
     - Ngay khi quét xong, tự lưu ngầm với tên chuẩn (VD: `2026-12-15_Invoice_Cong_Ty_Co_Phan_Vien_Thong_FPT.pdf`).
     - **Chip `🛡️ Che thông tin nhạy cảm (N mục)`:** Khi phát hiện CCCD/STK/SĐT/Email..., hiển thị các khung đỏ trên bản xem trước trang + cho phép người dùng bật/tắt từng mục hoặc **kéo vẽ thêm vùng che thủ công** trên ảnh → bấm **Áp dụng True Redaction & Chia sẻ** → gọi `wasm_redact_pdf` đốt cháy pixel + xóa text PDF ẩn → mở ngay `navigator.share({ files: [pdfFile] })` (hoặc tải file nếu trên Desktop).
     - **Chip `📊 Rút bảng chi tiêu (Tổng: ...)`:** Hiển thị form gọn các trường `Nhà cung cấp`, `MST`, `Số HĐ`, `Ngày`, `Tiền trước thuế`, `VAT`, `Tổng thanh toán` (cho phép sửa nhanh hoặc bấm `✨ AI Boost` nếu hóa đơn khó) → Lưu & Xuất `.xlsx` / `.csv`.
     - Công cụ trang gọn nhẹ: Xoay 90°, Gộp thêm trang, Tải PDF Searchable.

### Workstream 4: Kiểm Thử & Nghiệm Thu End-to-End
- `cargo test` trong `crates/` tiếp tục pass 100% (bao gồm cả `core-intel`, `core-pdf`, `core-store`, `ffi-mobile`, và `wasm-web`).
- `pnpm build` trong `apps/web` sinh bundle sản xuất sạch kèm PWA Service Worker & `manifest.webmanifest`.
- Kiểm thử thực tế trên trình duyệt:
  1. Upload ảnh hóa đơn tiếng Việt / CCCD mẫu → tự nhận diện loại, tự đặt tên file chuẩn, tìm kiếm không dấu hoạt động.
  2. Bấm **True Redaction** → kiểm tra file PDF xuất ra không còn chuỗi số CCCD trong `wasm_extract_pdf_page_text` và vùng ảnh đã bị đốt đen thật sự.
  3. Bấm **Xuất `.xlsx` & `.csv`** → tải về file hợp lệ mở tốt tiếng Việt.

---

## 5. Ràng Buộc Quan Trọng Cần Tuân Thủ

1. **Không phá vỡ bản iOS:** Không xóa, đổi tên hay làm gãy `apps/ios`, `crates/ffi-mobile`, `crates/core-store`, `scripts/build-ios-ffi.sh`.
2. **100% Local-First mặc định:** Không tự ý gửi ảnh hay nội dung tài liệu của người dùng lên bất kỳ API bên ngoài nào trừ khi người dùng chủ động cấu hình và bấm nút `AI Boost (BYOK)`.
3. **Song ngữ VI / EN sạch đẹp:** Giao diện gọn, hiện đại, không rối mắt, ưu tiên trải nghiệm 1 chạm trên màn hình dọc iPhone lẫn kéo-thả rộng rãi trên Desktop.
