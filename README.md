# MinoScan

**MinoScan** (*Minimal + Smart Document Agent*) — Ứng dụng quét và xử lý tài liệu PDF thế hệ mới theo triết lý **Local-First, Zero-Friction & Agent-Native**.

- **ASO Title (EN):** `MinoScan: Clean PDF Scan` — *Simple OCR, Receipt & Redact*
- **ASO Title (VI):** `MinoScan: Clean PDF Scan` — *Quét PDF Tối Giản, Sạch & Nhanh*
- **Bundle ID dự kiến:** `com.minoscan.app`

---

## Triết Lý Cốt Lõi

1. **Mở tức thì (< 0.3s), Không Quảng Cáo, Không Watermark:** Chụp xong tự làm sạch ảnh, tự nhúng lớp chữ Searchable PDF, tự đặt tên chuẩn `YYYY-MM-DD_Loai_Ten.pdf` và lưu ngầm ngay trên máy.
2. **Proactive Action Chips (1 chạm xong việc):**
   - 🛡️ **True Privacy Redaction:** Tự phát hiện CCCD 12 số, STK ngân hàng/VietQR, SĐT, SSN/IBAN để đốt cháy vùng pixel ảnh **và** cắt bỏ vĩnh viễn node chữ ẩn trong cấu trúc PDF trước khi chia sẻ qua Zalo/Email.
   - 📊 **Smart Receipt & Invoice Extraction:** Tự bóc tách Ngày, Nhà cung cấp, Tổng tiền, VAT (hỗ trợ chuẩn hóa đơn đỏ Việt Nam `1.250.000 đ` lẫn hóa đơn Quốc tế) và gom xuất thẳng ra `.xlsx` / `.csv`.
   - 🔍 **Offline Full-Text & Semantic Search:** Tìm tức thì từng dòng nội dung bên trong mọi trang PDF ngay trên máy qua SQLite FTS5.
3. **Hybrid On-Device + Stateless Cloud Escalation:**
   - Mặc định **100% xử lý trên thiết bị** (Apple VisionKit + Apple Vision + On-Device LLM + Shared Rust Core) → Chi phí server = `$0`.
   - Chỉ gọi qua **Stateless Edge Proxy** (xác thực `App Attest` + `StoreKit 2`, không Database, không lưu file) hoặc **BYOK / Ollama LAN** khi người dùng chủ động bấm xử lý bảng biểu siêu phức tạp.

---

## Cấu Trúc Monorepo

```text
mino-scan/
├── crates/                      # Shared Rust Workspace (UniFFI cho Mobile | Wasm cho Web)
│   ├── core-pdf/                # Tạo Searchable PDF siêu gọn, nén ảnh, gộp/tách trang, True Redaction
│   ├── core-intel/              # PII Detector (EN + VI), Invoice Parser, Auto-Namer & CSV/XLSX Exporter
│   ├── core-store/              # SQLite Local (FTS5 + vector index) & quản lý kho tài liệu cục bộ
│   ├── ffi-mobile/              # Cầu nối UniFFI sinh binding cho Swift (iOS) & Kotlin (Android)
│   └── wasm-web/                # Cầu nối wasm-bindgen cho bản PWA Universal (Phase 1)
├── apps/
│   ├── web/                     # (Phase 1 - PWA) Ứng dụng Web/PWA chạy Rust Wasm trên Mobile & Desktop
│   ├── ios/                     # (Phase 2) Ứng dụng iOS Native (SwiftUI + VisionKit + Apple Vision)
│   └── android/                 # (Phase 3) Ứng dụng Android Native (Kotlin/Compose + ML Kit)
├── edge/
│   └── ai-proxy/                # Stateless Worker (~100 dòng): Route sang Cloud VLM khi cần AI Boost
└── docs/
    ├── ARCHITECTURE.md          # Bản thiết kế kiến trúc sản phẩm & kỹ thuật chi tiết
    ├── COMPETITOR_ANALYSIS.md   # Báo cáo phân tích đối thủ Mobile & Web (2026)
    └── PWA_ORCHESTRATOR_BRIEF.md # Bản đặc tả thực thi chi tiết bản PWA MVP cho Orchestrator
```

---

## Lộ Trình Triển Khai (PWA-First)

- **Phase 1 (MVP hiện tại — PWA Universal, `$0` phí phát hành):** `Rust Core` (`core-intel`, `core-pdf`, `wasm-web`) + `PWA App` (`apps/web`: chạy offline trên iPhone Home Screen, Android & Desktop; OPFS + IndexedDB; Lazy On-Device OCR + BYOK AI Boost; xuất nhanh qua Web Share API / `.xlsx` / `.csv`). Xem chi tiết tại `docs/PWA_ORCHESTRATOR_BRIEF.md`.
- **Phase 2 (iOS App Store — khi mở Apple Developer `$99`):** Phát hành `apps/ios` (`SwiftUI` + `VisionKit` + `Apple Vision` + `ffi-mobile` đã dựng sẵn nền tảng).
- **Phase 3 (Android Native):** `Kotlin / Jetpack Compose` + Google ML Kit Document Scanner gắn vào `ffi-mobile`.
