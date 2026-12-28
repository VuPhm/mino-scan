# MinoScan — Kiến Trúc Sản Phẩm & Kỹ Thuật (Architecture Blueprint)

## 1. Định Vị & Lộ Trình Thị Trường

- **Tên sản phẩm:** **MinoScan** (*Minimal + Smart Document Agent*)
- **Tệp khách hàng mở đường (Beachhead):** **Prosumer & Freelancer** → Mở rộng lên **SME / Hộ kinh doanh** (PLG).
- **Song ngữ Quốc tế (EN) + Đặc thù Tiếng Việt (VI) ngay từ v1:**
  - **EN (Global App Store):** Định vị *Clean, Private, Zero-Bloat AI PDF Scanner*.
  - **VI (Home-court Moat):** Nhận diện chuẩn CCCD 12 số, CMND 9 số, Mã số thuế, STK ngân hàng Việt Nam/VietQR, SĐT Việt Nam, hóa đơn GTGT có dấu mộc đỏ đè chữ và định dạng tiền tệ `1.250.000 đ`.
- **Thứ tự nền tảng (Cập nhật chiến lược PWA-First):**
  1. **Phase 1 — PWA Universal (`apps/web` + `crates/wasm-web`):** Chạy 100% Local-First bằng Rust WebAssembly trên cả iPhone (Safari Home Screen), Android và Desktop (kéo thả hàng loạt). Chi phí hạ tầng & phát hành = `$0`, không phụ thuộc phí `$99/năm` của Apple Developer.
  2. **Phase 2 — iOS Native (`apps/ios` SwiftUI + `crates/ffi-mobile` UniFFI):** Đã dựng sẵn nền tảng code; phát hành lên App Store ngay khi mở tài khoản Apple Developer để tận dụng `VisionKit` 60fps & `Apple Vision` Neural Engine.
  3. **Phase 3 — Android Native (`Kotlin / Jetpack Compose` + `crates/ffi-mobile`):** Gắn Google ML Kit Document Scanner vào cùng lõi Rust.

---

## 2. Phân Chia Ranh Giới Kỹ Thuật (OS Native vs Shared Rust Core)

### Tầng Trình Duyệt PWA (`apps/web` ở Phase 1) & Hệ Điều Hành (`apps/ios` ở Phase 2)
- **Trên PWA (Phase 1 — Mobile + Desktop):**
  - **Capture & Batch Drop:** Hỗ trợ camera di động (`capture="environment"`), chọn ảnh từ thư viện và kéo thả hàng loạt trên Desktop.
  - **RAM Guard & Lazy On-Device OCR:** Resize ảnh thông minh (`<= 1500px`) trong Web Worker để bảo vệ giới hạn RAM của iOS Safari; lazy-load model OCR (`vie+eng`) lần đầu và cache offline vĩnh viễn; trả về văn bản kèm `Normalized Top-Left Bounding Boxes`.
  - **Local Storage & Share:** Lưu file PDF trong **OPFS**, chỉ mục tìm kiếm tiếng Việt không dấu trong **IndexedDB** (qua `core_intel::fold_vietnamese`), chia sẻ thẳng ra Zalo/AirDrop trên iPhone qua **Web Share API (`navigator.share`)**.
- **Trên iOS Native (Phase 2 — `apps/ios` đã dựng sẵn):**
  - **Camera Capture:** `VisionKit` (`VNDocumentCameraViewController`) — bắt cạnh thời gian thực 60fps, tự chụp chống rung phần cứng ISP, khử méo phối cảnh.
  - **On-Device OCR:** `Apple Vision` (`VNRecognizeTextRequest`, mức `accurate`, hỗ trợ `vi-VN` + `en-US`) trên chip Neural Engine.
  - **UI/UX:** `SwiftUI` thuần (< 10MB binary), mở thẳng vào việc trong < 0.3s, luồng **Zero-Friction + Proactive Action Chips**.

### Tầng Lõi Dùng Chung (`crates/*` bằng Rust — Tái sử dụng 80%+ sang Web Wasm & Android)
1. **`core-pdf`:**
   - Nhận ảnh trang quét + danh sách `{ text, bbox }` từ tầng OCR.
   - Làm sạch nền giấy / tăng độ sắc nét chữ & nén JPEG/JBIG2-style tối ưu (10 trang chỉ ~1–2MB).
   - Sinh file **Searchable PDF** chuẩn (nhúng lớp text ẩn khớp tọa độ dưới lớp ảnh để copy/search được trên mọi trình đọc PDF).
   - **True Redaction:** Khi truyền danh sách vùng nhạy cảm cần che, đốt cháy trực tiếp vùng pixel trên ảnh gốc trước khi đóng gói lại PDF **và** loại bỏ hoàn toàn các token chữ tương ứng khỏi lớp text ẩn của PDF.
   - Các thao tác trang cơ bản: Gộp PDF, tách trang, đảo thứ tự, xoay trang.
2. **`core-intel`:**
   - **Auto-Namer & Classifier:** Phân loại tài liệu (`Invoice`, `Receipt`, `ID_Card`, `Contract`, `Note`, `Document`) và sinh tên file sạch `YYYY-MM-DD_Loai_TenChinh.pdf`.
   - **PII Detector (EN + VI):** Phát hiện tọa độ chữ chứa CCCD/CMND, SĐT, STK ngân hàng, Email, Thẻ tín dụng, SSN/IBAN để phục vụ nút *Smart Privacy Redaction 1 chạm*.
   - **Invoice & Expense Parser (EN + VI):** Rút trích `Ngày chứng từ`, `Đơn vị phát hành / Nhà cung cấp`, `Mã số thuế`, `Tiền trước thuế`, `VAT`, `Tổng thanh toán`, `Đơn vị tiền tệ`.
   - **Tabular Exporter:** Xuất danh sách hóa đơn đã trích xuất ra chuẩn `.csv` (UTF-8 BOM mở chuẩn tiếng Việt trên Excel) và `.xlsx`.
3. **`core-store`:**
   - Lưu trữ metadata tài liệu, đường dẫn file cục bộ, toàn văn OCR và dữ liệu hóa đơn trong **SQLite** nhúng.
   - Kích hoạt **SQLite FTS5** (hỗ trợ tìm kiếm không dấu / có dấu tiếng Việt & tiếng Anh cực nhanh trong < 5ms).

---

## 3. Tầng Cloud AI Tùy Chọn & Mô Hình Kinh Tế (Unit Economics)

- **Nguyên tắc:** Không dựng VPS hay Database người dùng ở giai đoạn đầu. Dữ liệu mặc định **không rời khỏi máy**.
- **Khi người dùng chủ động bấm xử lý ca siêu khó (hóa đơn nhăn nheo phức tạp):**
  - **Cổng 1 — BYOK / Local LAN AI (Miễn phí 100%):** Cho phép người dùng nâng cao nhập API Key cá nhân (Gemini / OpenAI) hoặc trỏ về địa chỉ `Ollama` trong mạng LAN nội bộ.
  - **Cổng 2 — Stateless Edge Proxy (`edge/ai-proxy`):** Cloudflare Worker mỏng (~100 dòng, `$0/tháng` cố định, 0 Database, 0 lưu file) xác thực trực tiếp chữ ký phần cứng `Apple App Attest` + biên lai `StoreKit 2 JWS`, gọi sang Cloud VLM (`Gemini Flash` / `Mistral OCR` với giá vốn chỉ `~$0.0003–$0.001/trang`) rồi trả kết quả JSON thẳng về máy.
- **Chiến lược Kiếm tiền 2 Pha:**
  - **Pha 1 (v1 Growth-First):** Miễn phí 100% toàn bộ tính năng On-Device (0 quảng cáo, 0 watermark) + Mở sẵn BYOK + Tặng kèm hạn mức nhỏ dùng thử Cloud AI theo máy.
  - **Pha 2 (v1.2+ Monetization):** Gói **Mua 1 lần (Local Pro Lifetime)** cho tính năng xử lý/xuất bảng hàng loạt + **Gói Credit Cloud AI không hết hạn** (biên lợi nhuận gộp > 80%, không rủi ro lỗ phí duy trì server).
