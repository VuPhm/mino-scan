# MinoScan — PWA Round 2 Orchestrator Brief: True Document Scanner & Mobile Camera Ready

> **Mục tiêu cốt lõi của Round 2:** Hoàn thiện trọn vẹn trải nghiệm **“Máy Scan Tài Liệu Thật Trên Điện Thoại”** — chụp qua camera hoặc tải ảnh lên → **tự bắt 4 góc & nắn phẳng tờ giấy chuẩn layout**, **tẩy sạch bóng đổ nền giấy nhưng giữ nguyên 100% độ nét chữ và màu con dấu đỏ / chữ ký xanh**, **chữ bôi đen copy được chính xác ngay trên mặt trang giấy lẫn trong file PDF xuất ra**, và sẵn sàng để người dùng cầm điện thoại thật test ngay qua mạng Wi-Fi / HTTPS.

---

## 1. Bối Cảnh Hiện Tại (Baseline Sau Round 1)

- **Đã hoàn thành & đang hoạt động tốt (`14/14` Rust tests pass, `pnpm build` pass):**
  - `crates/core-intel`, `crates/core-pdf`, `crates/wasm-web`: Phân loại tài liệu, tự đặt tên file, phát hiện PII (CCCD, STK, SĐT...), True Redaction (đốt pixel + xóa text ẩn), bóc hóa đơn EN/VI, xuất `.xlsx`/`.csv`.
  - `apps/web`: Vite + React 19 + TypeScript + Tailwind v4 + `vite-plugin-pwa`, Web Worker + RAM Guard (`ramGuard.ts`), `Tesseract.js` (`vie+eng`), lưu offline `OPFS + IndexedDB`, tìm kiếm tiếng Việt không dấu.
- **4 điểm bắt buộc nâng cấp ở Round 2 trước khi test trên điện thoại thật:**
  1. **Chưa có Bắt 4 góc tờ giấy & Nắn phẳng phối cảnh (Auto-Crop & Perspective Dewarp):** Ảnh chụp từ điện thoại đang bị đưa nguyên khung 4:3 (dính mặt bàn và méo hình thang) vào PDF.
  2. **Thuật toán làm sạch nền giấy (`enhance_document_image` trong `crates/core-pdf/src/image_proc.rs`) còn quá đơn giản (`luma > 205`):** Không khử được bóng đèn/bóng tay điện thoại (`luma ~120..190`), chưa làm nền trắng phau như máy scan trong khi vẫn giữ tươi màu con dấu mộc đỏ & chữ ký bút bi xanh.
  3. **Trải nghiệm “Chữ copy được” cần chuẩn xác hơn:**
     - Font ẩn trong `crates/core-pdf/src/builder.rs` cần thêm `/CIDToGIDMap /Identity` để trình đọc PDF gốc trên iOS/macOS chọn chữ chuẩn.
     - BBox OCR trong `ocrProvider.ts` cần chi tiết tới cụm từ/từ (tránh kéo giãn 1 dòng dài qua 2 cột bảng làm lệch vị trí bôi đen).
     - Màn hình xem tài liệu `DocumentDetail.tsx` cần phủ lớp chữ trong suốt cho phép **nhấn giữ / bôi đen copy trực tiếp ngay trên mặt trang giấy** + nút **Copy toàn bộ chữ 1 chạm**, đồng thời sửa lỗi xoay chồng CSS (`pageRotation`) khi bấm `Rotate 90°`.
  4. **Sửa lỗi tương thích khi mở từ Điện thoại thật qua LAN (`http://192.168.88.167` / `https://...`):**
     - Trong `apps/web/src/App.tsx` đang gọi trực tiếp `crypto.randomUUID()` — hàm này **sẽ throw lỗi `TypeError` trên Safari/Chrome mobile nếu mở qua HTTP LAN (`http://192.168.x.x`)** vì không phải Secure Context! Cần thay bằng helper `generateUUID()` an toàn trên mọi môi trường, đồng thời chuẩn bị script chạy server HTTPS/HTTP LAN tiện lợi.

---

## 2. Phân Chia Workstreams Cho Orchestrator

### Workstream 1: Nâng Cấp Lõi Computer Vision & PDF Trong Rust (`crates/core-pdf` + `crates/wasm-web`)

1. **Tự động dò 4 góc tờ giấy (`detect_document_quad` trong module mới `crates/core-pdf/src/scanner_cv.rs`):**
   - Thuật toán pure Rust chạy nhanh (< 50ms trên Wasm):
     - Resize bản phân tích về cạnh dài `~480px`, chuyển grayscale + làm mượt Gaussian.
     - Tách vùng tờ giấy khỏi nền bàn bằng kết hợp biên Sobel/Canny + ngưỡng sáng thích nghi (Otsu / Adaptive threshold + đóng mở hình thái học nhẹ để liền cạnh giấy).
     - Tìm tứ giác lồi 4 đỉnh `[top_left, top_right, bottom_right, bottom_left]` chuẩn hóa `0.0..=1.0` có diện tích lớn và hợp lệ (`area >= 0.18`).
     - Fallback an toàn: Nếu ảnh đã là tài liệu chụp sát viền không có mặt bàn, trả về 4 góc toàn khung `[(0,0), (1,0), (1,1), (0,1)]` (hoặc biên an toàn không cắt lẹm chữ) kèm điểm `confidence: f32`.
   - Viết unit test kiểm chứng với ảnh tờ giấy trắng nghiêng đặt trên nền bàn tối/màu gỗ: dò trúng 4 góc với sai số `< 0.04`.

2. **Nắn thẳng phối cảnh 4 điểm (`warp_perspective` trong `scanner_cv.rs`):**
   - Nhận ảnh gốc + 4 góc chuẩn hóa `[tl, tr, br, bl]` (`0.0..=1.0`).
   - Tự tính kích thước trang phẳng `(out_w, out_h)` dựa trên độ dài cạnh thực tế; nếu tỷ lệ khung nằm gần khổ chuẩn A4 (`1 : 1.4142`, sai lệch trong `±12%`) thì chuẩn hóa tỷ lệ về chuẩn A4 để trang PDF ra **đúng chuẩn layout văn bản hành chính**.
   - Tính ma trận **3×3 Projective Homography** ánh xạ ngược và nội suy **Bilinear Interpolation** để chữ và con dấu mượt, không răng cưa.

3. **Bộ lọc máy scan giữ màu con dấu (`ScanFilterMode` trong `crates/core-pdf/src/image_proc.rs`):**
   - Hỗ trợ 3 chế độ lọc rõ ràng (`ScanFilterMode::MagicColor`, `ScanFilterMode::Original`, `ScanFilterMode::BlackAndWhite`):
     - **`MagicColor` (Mặc định — Khử bóng cục bộ + Giữ màu con dấu đỏ & chữ ký xanh):**
       1. *Ước lượng nền sáng cục bộ (Local Illumination Map):* Downscale ảnh xuống lưới nhỏ (VD `~36×48`), dùng bộ lọc cực đại cục bộ (Max-pooling / Morphological Dilation bán kính 2–3 ô để loại bỏ nét chữ đen và nét con dấu) rồi làm mượt Box/Gaussian blur, sau đó nội suy bilinear lên kích thước ảnh gốc để thu được màu nền giấy cục bộ `(bg_r, bg_g, bg_b)` tại từng điểm ảnh.
       2. *Chia khử bóng (Background Division):* `norm_c = clamp((c / max(bg_c, 45.0)) * 255.0)` cho từng kênh R, G, B → vùng giấy bị bóng tay/bóng đèn che tối lập tức trở về trắng đều ~245–255!
       3. *Phân tách Nền giấy / Chữ đen / Con dấu màu & Chữ ký:*
          - Tính độ bão hòa màu `chroma = max(norm_r, norm_g, norm_b) - min(norm_r, norm_g, norm_b)` và độ sáng `norm_luma`.
          - Nếu `norm_luma > 215` và `chroma < 26`: gán trắng tinh `(255, 255, 255)` để nền giấy sạch bong không nhiễu hạt.
          - Nếu `chroma >= 26` (con dấu mộc đỏ, dấu giáp lai, chữ ký bút bi xanh, logo màu): **bảo toàn tỷ lệ màu RGB**, tăng nhẹ độ tương phản & độ tươi để con dấu đỏ nổi bật, sắc nét, tuyệt đối không bị ngả xám hay mất nét chữ nằm dưới con dấu!
          - Nếu `chroma < 26` và `norm_luma <= 215` (chữ in đen): kéo tương phản S-curve + làm nét nhẹ (unsharp mask 3×3 mức vừa phải) để chữ đen sắc cạnh như bản in.
     - **`Original`:** Chỉ cắt & nắn phẳng phối cảnh, giữ nguyên màu ảnh chụp gốc 100%.
     - **`BlackAndWhite`:** Khử bóng cục bộ + chuyển grayscale tương phản cao sắc nét cho tài liệu thuần chữ đen trắng.
   - Viết unit test kiểm chứng `MagicColor`: vùng giấy bị bóng đổ (`RGB(145, 145, 140)`) trở thành trắng (`>= 245`), nét chữ tối trở thành đen đậm (`<= 50`), và pixel con dấu đỏ (`RGB(190, 35, 35)` đặt trên nền bóng đổ) sau khi lọc vẫn giữ sắc đỏ rõ rệt (`R > G + 80` và `R > B + 80`)!

4. **Chuẩn hóa lớp chữ PDF & Xoay trang đồng bộ (`builder.rs`, `ops.rs`, `wasm-web`):**
   - Trong `builder.rs`: Thêm `"CIDToGIDMap" => "Identity"` vào dictionary `CIDFontType2` để iOS Safari / Files / Preview copy chữ Unicode tiếng Việt mượt chuẩn PDF spec.
   - Đối với thao tác **Xoay trang 90°**: Thay vì chỉ gắn tag `/Rotate 90` ở dictionary (khiến ảnh trích xuất ra `extract_page_images` không xoay và lệch với tọa độ bbox), hãy cập nhật hoặc cung cấp hàm xoay thực tế cả ảnh trang + biến đổi tương ứng tọa độ `MinoOCR` bbox `(x, y, w, h)` theo góc 90° chiều kim đồng hồ và xây lại stream trang — đảm bảo ảnh xem trước, lớp chữ copy trong PDF, và khung Redaction luôn đồng bộ 100%!
   - Export qua `crates/wasm-web` (và chạy `scripts/build-wasm.sh` cập nhật `apps/web/src/wasm-pkg`):
     - `wasm_detect_document_quad(image_bytes: &[u8]) -> Result<JsValue, JsValue>`
     - `wasm_warp_and_filter_image(image_bytes: &[u8], corners_js: JsValue, filter_mode: &str, max_edge_px: Option<u32>, jpeg_quality: u8) -> Result<Vec<u8>, JsValue>`
     - Mở rộng `WasmPdfBuildOptions` nhận `filter_mode: Option<String>` (`"magic_color"` | `"original"` | `"bw"`).
   - Giữ toàn bộ `crates/ffi-mobile` và `apps/ios` tiếp tục build/test xanh không bị gãy API.

---

### Workstream 2: Tối Ưu OCR Cấp Cụm Từ & AI Text Boost (`apps/web/src/engine`)

1. **OCR BBox chi tiết cấp cụm từ (`ocrProvider.ts`):**
   - Yêu cầu Tesseract xuất cả `blocks` (có `paragraphs -> lines -> words`).
   - Trên mỗi dòng, gom các `words` liền kề thành **cụm từ sát nhau** (nếu khoảng trống ngang giữa 2 từ `> 1.6 * chiều_cao_dòng` — ví dụ khoảng cách giữa các cột trong bảng hóa đơn/hợp đồng — thì tách thành 2 `OcrBlock` riêng biệt!). Nhờ vậy:
     - Lớp chữ ẩn trong PDF khớp khít từng cột, bôi đen copy cột trái không bị nhảy dính cột phải.
     - Vẫn đảm bảo `core-intel` nhận diện PII (CCCD, SĐT, STK) và Hóa đơn chính xác 100%.
2. **Chạy OCR trên ảnh ĐÃ nắn phẳng & khử bóng (`scanWorker.ts`):**
   - Thứ tự pipeline chuẩn trong Worker:
     `Ảnh chụp gốc -> Warp 4 góc (nắn phẳng) -> Áp bộ lọc (MagicColor / Original / B&W) -> Bản PNG sạch <= 1600px đưa vào OCR + Bản JPEG sạch <= 2200px đưa vào Searchable PDF`.
   - Việc khử bóng & nắn phẳng trước khi OCR sẽ giúp độ chính xác tiếng Việt của Tesseract tăng lên rất mạnh!
3. **Mở rộng `AI Boost` cho cả Văn bản & Con dấu đè chữ (`aiBoost.ts`):**
   - Khi người dùng bấm `✨ AI Boost` (BYOK Gemini Flash), ngoài các trường hóa đơn, yêu cầu Gemini trích xuất thêm `full_text` chuẩn xác của trang tài liệu (đọc chuẩn cả chữ tiếng Việt bị dấu mộc đỏ đóng đè lên) để người dùng có thể bấm Copy văn bản chính xác 99% ngay lập tức.

---

### Workstream 3: Giao Diện Máy Scan Cảm Ứng Mobile & Bôi Đen Copy Trực Tiếp (`apps/web/src`)

1. **Component mới `ScanCropperModal.tsx` (Tối ưu cho ngón tay trên điện thoại):**
   - Khi người dùng chụp ảnh bằng Camera hoặc chọn ảnh tải lên:
     - Mở màn hình căn chỉnh trang quét toàn màn hình gọn đẹp, hiện ảnh vừa chụp cùng **khung tứ giác 4 góc tự động bắt theo mép tờ giấy** (`wasm_detect_document_quad`).
     - Hỗ trợ kéo từng góc bằng cảm ứng (`Pointer Events`, `touch-action: none`, vùng chạm rộng `44×44px`) kèm **Kính lúp phóng đại góc (Magnifier Loupe)** hiển thị lệch phía trên ngón tay để căn góc tờ giấy cực chuẩn mà không bị ngón tay che khuất.
     - Hỗ trợ hàng đợi nhiều trang (nếu chọn/chụp nhiều ảnh: chuyển qua lại Trang 1, 2... hoặc bấm **"Tự động căn & Quét tất cả"** cho nhanh).
     - Tab chuyển nhanh giữa **1. Cắt góc (Crop)** và **2. Xem trước bản Scan (Preview Filter)** với 3 nút chọn chế độ:
       - `✨ Màu chuẩn (Giữ dấu đỏ)` (*Mặc định*)
       - `🖼️ Bản gốc`
       - `✒️ Đen trắng`
       kèm nút `↻ Xoay 90°` và `Chọn toàn khung`.
     - Nút chính nổi bật dưới đáy màn hình: **`Tạo tài liệu chuẩn (PDF)`**.
2. **Bôi đen Copy chữ trực tiếp ngay trên mặt trang giấy (`DocumentDetail.tsx`):**
   - Phủ lớp **Selectable Text Layer** trong suốt khớp tọa độ `OcrBlock[]` ngay trên mặt ảnh trang tài liệu (tự động ẩn/tắt tương tác chuột khi người dùng bật nút `Vẽ che thủ công` của tab Redaction để không xung đột thao tác kéo).
   - Thêm nút nổi bật **`📋 Copy văn bản`** (sao chép toàn bộ chữ trang hiện tại hoặc toàn bộ tài liệu kèm thông báo *"Đã copy!"*) ngay trên thanh công cụ trang.
   - Bỏ hoàn toàn `style={{ transform: rotate(${pageRotation}deg) }}` gây lỗi xoay kép, dùng trực tiếp ảnh trang đã xoay thật từ Worker.
3. **Sửa lỗi Secure Context trên Mobile LAN (`utils.ts`, `App.tsx`, `opfsStore.ts`):**
   - Tạo hàm `generateId()` dùng `crypto.randomUUID?.()` với fallback sang `crypto.getRandomValues` hoặc Math fallback để **không bao giờ crash khi mở qua `http://192.168.x.x` trên điện thoại**.
   - Kiểm tra mọi chỗ gọi `navigator.clipboard.writeText` cũng có fallback `document.execCommand('copy')` trên `<textarea>` ẩn để nút **Copy văn bản** hoạt động 100% trên cả HTTP LAN lẫn HTTPS iOS Safari!

---

### Workstream 4: Công Cụ Mở Test Trên Điện Thoại & Kiểm Thử E2E (`scripts/dev-mobile.sh`)

1. **Tạo script `scripts/dev-mobile.sh`:**
   - Tự động kiểm tra/tạo chứng chỉ tự ký local trong `.certs/` bằng `/usr/bin/openssl` (có `subjectAltName` cho `localhost` và IP LAN hiện tại từ `ipconfig getifaddr en0`, hiện đang là `192.168.88.167`) khi truyền cờ `--https`, hoặc chạy mặc định nhanh gọn để in rõ ràng ra terminal URL mở trên điện thoại cùng Wi-Fi (`http://<LAN_IP>:5173` hoặc `https://<LAN_IP>:5173`).
   - Cấu hình `apps/web/vite.config.ts` với `server: { host: true, port: 5173 }` (và tự nhận HTTPS cert trong `.certs/` nếu biến môi trường `VITE_HTTPS=1` được bật).
2. **Kiểm thử nghiệm thu bắt buộc trước khi kết thúc:**
   - `cargo test` toàn workspace pass 100% (gồm cả unit tests mới cho `detect_document_quad`, `warp_perspective`, `MagicColor` giữ màu con dấu đỏ + khử bóng đổ, và xoay trang đồng bộ bbox).
   - `pnpm build` trong `apps/web` thành công 0 lỗi TypeScript/Vite.
   - Test thực tế trên trình duyệt với **ảnh mô phỏng tờ giấy chụp nghiêng trên nền bàn tối, có vệt bóng râm chéo qua trang, có dòng chữ tiếng Việt và con dấu tròn màu đỏ**:
     1. `ScanCropperModal` tự bắt 4 góc tờ giấy trên mặt bàn.
     2. Chế độ `MagicColor` nắn thẳng trang giấy về chuẩn layout, tẩy trắng vùng bóng râm, giữ nguyên con dấu tròn màu đỏ tươi và chữ sắc nét.
     3. Trang chi tiết cho phép chọn/copy chữ trực tiếp và tải file Searchable PDF có thể extract/copy đúng chữ tiếng Việt.
   - Khởi động sẵn dev server lắng nghe trên mạng LAN để người dùng có thể cầm điện thoại truy cập test ngay sau khi Orchestrator hoàn tất!
